// Verifies the mobile/coarse touch-target contract in real Chromium layout.
// Dependency-free: drives a locally installed Chrome/Chromium over the DevTools protocol
// against `dist/` (run `npm run build` first). Fails closed if no browser is available.
import assert from "node:assert/strict";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";

const siteDir = path.dirname(fileURLToPath(import.meta.url));
const distDir = path.join(siteDir, "dist");
assert.ok(fs.existsSync(path.join(distDir, "index.html")), "dist/index.html is missing; run `npm run build` first");

const MIN_TARGET = 44;
// Cold Chromium on CI can take well over 15 s to write DevToolsActivePort
// (stderr arrives near the end of that window). Allow an explicit, bounded
// 45 s for browser startup only; the publishing jobs allow 10-15 min, and
// the check still fails closed with captured stderr on timeout.
const BROWSER_LAUNCH_TIMEOUT_MS = 45_000;
const MIME = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".pdf": "application/pdf",
  ".xml": "application/xml",
  ".txt": "text/plain; charset=utf-8",
  ".json": "application/json",
};

function findBrowser() {
  const envPath = process.env.CHROME_BIN || process.env.CHROME_PATH || process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE;
  const candidates = [
    envPath,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
    "/snap/bin/chromium",
  ].filter(Boolean);
  for (const candidate of candidates) {
    try {
      fs.accessSync(candidate, fs.constants.X_OK);
      return candidate;
    } catch {
      // try next candidate
    }
  }
  for (const dir of (process.env.PATH ?? "").split(path.delimiter)) {
    for (const name of ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"]) {
      const candidate = path.join(dir, name);
      try {
        fs.accessSync(candidate, fs.constants.X_OK);
        return candidate;
      } catch {
        // try next candidate
      }
    }
  }
  throw new Error(
    "No Chrome/Chromium binary found for touch-target layout checks; set CHROME_BIN to an executable browser path",
  );
}

function startStaticServer() {
  const server = http.createServer((req, res) => {
    const pathname = decodeURIComponent(new URL(req.url, "http://127.0.0.1").pathname);
    const relative = pathname === "/" ? "index.html" : pathname.replace(/^\/+/, "");
    const file = path.resolve(distDir, relative);
    if (!file.startsWith(distDir + path.sep) || !fs.existsSync(file) || fs.statSync(file).isDirectory()) {
      res.writeHead(404);
      res.end("not found");
      return;
    }
    res.writeHead(200, { "Content-Type": MIME[path.extname(file)] ?? "application/octet-stream" });
    fs.createReadStream(file).pipe(res);
  });
  return new Promise((resolve) => {
    server.listen(0, "127.0.0.1", () => resolve({ server, baseUrl: `http://127.0.0.1:${server.address().port}/` }));
  });
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function launchBrowser(binary) {
  const userDataDir = fs.mkdtempSync(path.join(os.tmpdir(), "capink-touch-check-"));
  const child = spawn(
    binary,
    [
      "--headless=new",
      ...(process.getuid?.() === 0 ? ["--no-sandbox"] : []),
      "--remote-debugging-port=0",
      `--user-data-dir=${userDataDir}`,
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-gpu",
      "--disable-extensions",
      "--disable-background-networking",
      "--disable-sync",
      "--metrics-recording-only",
      "--mute-audio",
      "about:blank",
    ],
    { stdio: ["ignore", "ignore", "pipe"] },
  );
  let stderr = "";
  child.stderr.on("data", (chunk) => {
    stderr += chunk.toString();
    if (stderr.length > 4000) stderr = stderr.slice(-4000);
  });
  const exitPromise = new Promise((resolve) => child.once("exit", (code, signal) => resolve({ code, signal })));

  try {
    const portFile = path.join(userDataDir, "DevToolsActivePort");
    let port;
    const launchDeadline = Date.now() + BROWSER_LAUNCH_TIMEOUT_MS;
    while (port === undefined) {
      if (fs.existsSync(portFile)) {
        const [first] = fs.readFileSync(portFile, "utf8").split(/\r?\n/);
        if (/^\d+$/.test(first.trim())) {
          port = Number(first.trim());
          break;
        }
      }
      if (child.exitCode !== null) throw new Error(`browser exited before DevTools was ready: ${stderr}`);
      if (Date.now() >= launchDeadline) break;
      await sleep(100);
    }
    if (!port) throw new Error(`timed out waiting for browser DevTools port: ${stderr}`);

    let target;
    for (let attempt = 0; attempt < 50; attempt += 1) {
      try {
        const response = await fetch(`http://127.0.0.1:${port}/json/list`);
        const targets = await response.json();
        target = targets.find((item) => item.type === "page" && item.webSocketDebuggerUrl);
        if (target) break;
      } catch {
        // retry until DevTools endpoint accepts connections
      }
      await sleep(100);
    }
    if (!target) throw new Error("browser DevTools page target did not appear");

    const cdp = await connectCdp(target.webSocketDebuggerUrl);
    return {
      cdp,
      async close() {
        try {
          await Promise.race([cdp.send("Browser.close"), sleep(1000)]);
        } catch {
          // fall through to process termination
        }
        const exited = await Promise.race([exitPromise.then(() => true), sleep(3000).then(() => false)]);
        if (!exited) {
          child.kill("SIGKILL");
          await exitPromise;
        }
        fs.rmSync(userDataDir, { recursive: true, force: true });
      },
    };
  } catch (error) {
    child.kill("SIGKILL");
    await exitPromise.catch(() => {});
    fs.rmSync(userDataDir, { recursive: true, force: true });
    throw error;
  }
}

function connectCdp(webSocketUrl) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(webSocketUrl);
    const pending = new Map();
    const eventListeners = new Map();
    let nextId = 1;
    ws.addEventListener("error", () => reject(new Error("DevTools WebSocket connection failed")));
    ws.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      if (typeof message.id === "number") {
        const entry = pending.get(message.id);
        if (!entry) return;
        pending.delete(message.id);
        if (message.error) entry.reject(new Error(`${entry.method}: ${message.error.message}`));
        else entry.resolve(message.result);
        return;
      }
      const listeners = eventListeners.get(message.method);
      if (!listeners) return;
      eventListeners.delete(message.method);
      for (const listener of listeners) listener(message.params);
    });
    ws.addEventListener("open", () => {
      resolve({
        send(method, params = {}) {
          const id = nextId;
          nextId += 1;
          return new Promise((resolveCommand, rejectCommand) => {
            pending.set(id, { method, resolve: resolveCommand, reject: rejectCommand });
            ws.send(JSON.stringify({ id, method, params }));
          });
        },
        once(method) {
          return new Promise((resolveEvent) => {
            const listeners = eventListeners.get(method) ?? [];
            listeners.push(resolveEvent);
            eventListeners.set(method, listeners);
          });
        },
        close() {
          ws.close();
        },
      });
    });
  });
}

const scenarios = [
  { name: "mobile-360x640", width: 360, height: 640, mobile: true, touch: true, enforce: true },
  { name: "mobile-320x568", width: 320, height: 568, mobile: true, touch: true, enforce: true },
  { name: "coarse-1024x768", width: 1024, height: 768, mobile: false, touch: true, enforce: true },
  { name: "desktop-fine-1280x800", width: 1280, height: 800, mobile: false, touch: false, enforce: false },
];

export async function runTouchTargetScenarios(cdp, baseUrl) {
  const summary = [];

  for (const scenario of scenarios) {
    await cdp.send("Emulation.setDeviceMetricsOverride", {
      width: scenario.width,
      height: scenario.height,
      deviceScaleFactor: 1,
      mobile: scenario.mobile,
    });
    await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: scenario.touch });

    const loaded = cdp.once("Page.loadEventFired");
    await cdp.send("Page.navigate", { url: `${baseUrl}?scenario=${scenario.name}` });
    await loaded;
    await sleep(250);

    const evaluated = await cdp.send("Runtime.evaluate", {
      awaitPromise: true,
      returnByValue: true,
      expression: `(async () => {
        const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
        const keycast = document.getElementById("demo-keycast");
        if (keycast && keycast.getAttribute("aria-pressed") !== "true") {
          keycast.click();
          await sleep(100);
        }
        const menuToggle = document.getElementById("mobile-menu-toggle");
        if (menuToggle && getComputedStyle(menuToggle).display !== "none" && menuToggle.getAttribute("aria-expanded") !== "true") {
          menuToggle.click();
          await sleep(100);
        }
        if (document.fonts?.ready) await document.fonts.ready;
        const isVisible = (el) => {
          const rect = el.getBoundingClientRect();
          const style = getComputedStyle(el);
          return rect.width > 0 && rect.height > 0 && style.display !== "none" && style.visibility !== "hidden";
        };
        const measure = (el) => {
          const rect = el.getBoundingClientRect();
          return {
            tag: el.tagName.toLowerCase(),
            id: el.id || "",
            text: (el.textContent || "").trim().replace(/\\s+/g, " ").slice(0, 24),
            width: Number(rect.width.toFixed(2)),
            height: Number(rect.height.toFixed(2)),
            left: Number(rect.left.toFixed(1)),
            right: Number(rect.right.toFixed(1)),
          };
        };
        const collect = (selector) => [...document.querySelectorAll(selector)].filter(isVisible).map(measure);
        return {
          coarse: window.matchMedia("(pointer: coarse)").matches,
          narrow: window.matchMedia("(max-width: 639px)").matches,
          scrollWidth: document.documentElement.scrollWidth,
          bodyScrollWidth: document.body.scrollWidth,
          innerWidth: window.innerWidth,
          header: collect(".site-header a, .site-header button, .site-header select"),
          themeBtns: collect(".theme-btn"),
          langBtns: collect(".lang-btn"),
          menuToggle: collect("#mobile-menu-toggle"),
          demoFont: collect("#demo-font"),
          keycastButtons: collect("#demo-keycast-bar button"),
          keycastBar: collect("#demo-keycast-bar"),
          footerLinks: collect(".site-footer a"),
          demoControls: collect("#demo button, #demo select, #demo-width-range, #demo a"),
        };
      })()`,
    });
    if (evaluated.exceptionDetails) {
      throw new Error(`page evaluation failed in ${scenario.name}: ${JSON.stringify(evaluated.exceptionDetails.exception ?? evaluated.exceptionDetails)}`);
    }
    const data = evaluated.result.value;

    if (scenario.name === "coarse-1024x768") {
      assert.equal(data.coarse, true, `${scenario.name}: expected (pointer: coarse) to match under touch emulation`);
    }
    assert.equal(data.scrollWidth <= data.innerWidth, true, `${scenario.name}: horizontal overflow (${data.scrollWidth}px > ${data.innerWidth}px)`);
    assert.equal(data.bodyScrollWidth <= data.innerWidth, true, `${scenario.name}: body horizontal overflow (${data.bodyScrollWidth}px > ${data.innerWidth}px)`);
    assert.ok(data.themeBtns.length === 3, `${scenario.name}: expected 3 visible .theme-btn controls, got ${data.themeBtns.length}`);
    assert.ok(data.langBtns.length === 2, `${scenario.name}: expected 2 visible .lang-btn controls, got ${data.langBtns.length}`);
    if (scenario.width < 1280) {
      assert.ok(data.menuToggle.length === 1, `${scenario.name}: expected a visible #mobile-menu-toggle, got ${data.menuToggle.length}`);
    } else {
      assert.ok(data.menuToggle.length === 0, `${scenario.name}: #mobile-menu-toggle must stay hidden on xl desktop`);
    }
    assert.ok(data.demoFont.length === 1, `${scenario.name}: expected a visible #demo-font selector, got ${data.demoFont.length}`);
    assert.ok(data.keycastButtons.length === 8, `${scenario.name}: expected 8 visible #demo-keycast-bar buttons, got ${data.keycastButtons.length}`);
    assert.ok(data.keycastBar.length === 1, `${scenario.name}: #demo-keycast-bar must be visible after toggling KeyCast`);
    assert.ok(data.footerLinks.length >= 10, `${scenario.name}: expected at least 10 visible SiteFooter links, got ${data.footerLinks.length}`);

    if (scenario.enforce) {
      const groups = {
        header: data.header,
        demoFont: data.demoFont,
        keycast: data.keycastButtons,
        footer: data.footerLinks,
        demo: data.demoControls,
      };
      for (const [group, items] of Object.entries(groups)) {
        for (const item of items) {
          assert.ok(
            item.width >= MIN_TARGET && item.height >= MIN_TARGET,
            `${scenario.name}: ${group} target ${item.tag}#${item.id} "${item.text}" is ${item.width}x${item.height}px, below ${MIN_TARGET}x${MIN_TARGET}px`,
          );
        }
      }
      for (const item of [...data.header, ...data.demoFont, ...data.footerLinks, ...data.keycastBar]) {
        assert.ok(
          item.left >= -0.5 && item.right <= data.innerWidth + 0.5,
          `${scenario.name}: control ${item.tag}#${item.id} "${item.text}" spans ${item.left}..${item.right}px outside viewport ${data.innerWidth}px`,
        );
      }
    } else {
      assert.equal(data.coarse, false, `${scenario.name}: expected fine pointer on desktop`);
      assert.ok(data.themeBtns.every((item) => item.height < MIN_TARGET), `${scenario.name}: desktop .theme-btn must keep its compact height`);
      assert.ok(data.demoFont[0].height < MIN_TARGET, `${scenario.name}: desktop #demo-font must keep its compact height`);
      assert.ok(data.keycastButtons.every((item) => item.height < MIN_TARGET), `${scenario.name}: desktop #demo-keycast-bar buttons must keep their compact height`);
      assert.ok(data.footerLinks.every((item) => item.height < MIN_TARGET), `${scenario.name}: desktop SiteFooter links must keep their compact height`);
    }

    summary.push(
      `${scenario.name}: header=${data.header.length} demo=${data.demoControls.length} keycast=${data.keycastButtons.length} footer=${data.footerLinks.length} scrollWidth=${data.scrollWidth}/${data.innerWidth}`,
    );
  }
  return summary;
}

export async function withBrowserSession(task) {
  const browser = await launchBrowser(findBrowser());
  const { server, baseUrl } = await startStaticServer();
  try {
    await browser.cdp.send("Page.enable");
    await browser.cdp.send("Runtime.enable");
    return await task({ cdp: browser.cdp, baseUrl });
  } finally {
    await browser.close();
    await new Promise((resolve) => server.close(resolve));
  }
}

const isMainModule =
  process.argv[1] !== undefined && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href;
if (isMainModule) {
  const lines = await withBrowserSession(({ cdp, baseUrl }) => runTouchTargetScenarios(cdp, baseUrl));
  for (const line of lines) console.log(`  ${line}`);
  console.log("check-touch-targets: >=44x44 targets and zero 320px/360px overflow OK");
}
