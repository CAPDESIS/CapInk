// #155: the deploy step is run as it is written in the workflow, against a fake
// lftp that works on a local folder. After every single change to that folder
// the site a visitor would get is checked: whole files only, and no page that
// names an asset which is not there.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync,
  readFileSync, readdirSync, rmSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function deployStepScript() {
  const lines = readFileSync(path.join(ROOT, ".github/workflows/deploy-site.yml"), "utf8").split("\n");
  const step = lines.findIndex((line) => line.trim() === "- name: Deploy static site via FTPS");
  const run = lines.findIndex((line, index) => index > step && line.trim() === "run: |");
  assert.ok(step >= 0 && run > step, "deploy step not found");
  const body = [];
  for (const line of lines.slice(run + 1)) {
    if (line.trim() && !line.startsWith("          ")) break;
    body.push(line.slice(10));
  }
  return body.join("\n");
}

const page = (release) => `<link href="/_astro/index.${release}.css"><script src="/_astro/page.${release}.js"></script>`;

function release(name) {
  return {
    "index.html": page(name),
    "404.html": page(name),
    [`_astro/index.${name}.css`]: `css of ${name}`,
    // As in the real build: no page names main or chunk, a script imports them.
    [`_astro/page.${name}.js`]: `import{i}from"./main.${name}.js";`,
    [`_astro/main.${name}.js`]: `const c=()=>import("./chunk.${name}.js");`,
    [`_astro/chunk.${name}.js`]: `chunk of ${name}`,
    ".htaccess": `headers of ${name}`,
    "theme-init.js": `theme of ${name}`,
    "version.json": `{"sha":"${name}"}`,
  };
}

function write(dir, files) {
  for (const [name, content] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(dir, name)), { recursive: true });
    writeFileSync(path.join(dir, name), content);
  }
}

function read(dir, prefix = "") {
  if (!existsSync(dir)) return {};
  const files = {};
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const name = prefix + entry.name;
    if (entry.isDirectory()) Object.assign(files, read(path.join(dir, entry.name), `${name}/`));
    else files[name] = readFileSync(path.join(dir, entry.name), "utf8");
  }
  return files;
}

// Only the commands the deploy uses. It refuses anything else.
const FAKE_LFTP = `#!/usr/bin/env node
import fs from "node:fs";
import path from "node:path";

const remote = process.env.FAKE_REMOTE;
const releases = JSON.parse(fs.readFileSync(process.env.FAKE_RELEASES, "utf8"));
const at = (name) => path.join(remote, name);
let failExit = true;
let localDir = process.cwd();
let status = 0;

function check(after) {
  const problems = [];
  const names = new Set(releases.flatMap((files) => Object.keys(files)));
  for (const name of names) {
    if (!fs.existsSync(at(name))) {
      if (releases.every((files) => name in files)) problems.push(name + " is missing");
      continue;
    }
    const content = fs.readFileSync(at(name), "utf8");
    if (!releases.some((files) => files[name] === content)) problems.push(name + " is half written");
  }
  for (const name of ["index.html", "404.html"]) {
    if (!fs.existsSync(at(name))) continue;
    for (const [, asset] of fs.readFileSync(at(name), "utf8").matchAll(/"\\/(_astro\\/[^"]+)"/g)) {
      if (!fs.existsSync(at(asset))) problems.push(name + " names a missing " + asset);
    }
  }
  // A visitor who already holds the page that was online still needs its assets.
  for (const name of Object.keys(releases[0]).filter((n) => n.startsWith("_astro/"))) {
    if (!fs.existsSync(at(name))) problems.push("the previous " + name + " is gone");
  }
  for (const problem of problems) fs.appendFileSync(process.env.FAKE_PROBLEMS, after + ": " + problem + "\\n");
}

function walk(dir, prefix = "") {
  if (!fs.existsSync(dir)) return [];
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? walk(path.join(dir, entry.name), prefix + entry.name + "/") : [prefix + entry.name]);
}

function excluded(name, globs) {
  return globs.some((glob) =>
    glob.endsWith("/**") ? name.startsWith(glob.slice(0, -2))
      : glob.endsWith("/") ? name.startsWith(glob) : name === glob);
}

function mirror(args) {
  const globs = [];
  const flags = new Set();
  const paths = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--exclude-glob") globs.push(args[++i]);
    else if (args[i].startsWith("--")) flags.add(args[i].split("=")[0]);
    else paths.push(args[i]);
  }
  for (const flag of flags) {
    if (!["--reverse", "--delete", "--only-missing", "--verbose", "--parallel"].includes(flag)) {
      throw new Error("unsupported mirror flag " + flag);
    }
  }
  const [source, target] = [path.resolve(localDir, paths[0]), paths[1]];
  // Parallel uploads finish in any order; this one sends pages before assets.
  const files = walk(source).sort().reverse().filter((name) => !excluded(name, globs));
  for (const name of files) {
    const to = at(path.join(target, name));
    if (flags.has("--only-missing") && fs.existsSync(to)) continue;
    const content = fs.readFileSync(path.join(source, name), "utf8");
    fs.mkdirSync(path.dirname(to), { recursive: true });
    fs.writeFileSync(to, content.slice(0, content.length / 2));
    check("uploading " + path.join(target, name));
    fs.writeFileSync(to, content);
    check("uploaded " + path.join(target, name));
  }
  if (flags.has("--delete")) {
    for (const name of walk(at(target))) {
      // lftp does not list dot files here, so it neither sees nor deletes them.
      if (name.split("/").some((part) => part.startsWith(".")) || excluded(name, globs)) continue;
      if (fs.existsSync(path.join(source, name))) continue;
      fs.rmSync(at(path.join(target, name)));
      check("deleted " + name);
    }
  }
}

// mirror without --reverse: a whole folder from the server to this machine.
function download(args) {
  const [source, target] = args.filter((arg) => arg !== "--verbose");
  if (args.some((arg) => arg.startsWith("--") && arg !== "--verbose")) {
    throw new Error("unsupported download flag");
  }
  if (process.env.FAKE_REFUSE === source) throw new Error("550 listing refused: " + source);
  fs.cpSync(at(source), path.resolve(localDir, target), { recursive: true });
}

const script = process.argv[process.argv.indexOf("-e") + 1];
for (const command of script.split(/[;\\n]/).map((line) => line.trim()).filter(Boolean)) {
  // As lftp 4.9.2 did in the first real deploy: quotes are part of the name.
  const [verb, ...args] = command.split(/\\s+/);
  try {
    status = 0;
    if (verb === "set") {
      if (args[0] === "cmd:fail-exit") failExit = args[1] === "true";
    } else if (verb === "open") {
      continue;
    } else if (verb === "bye") {
      break;
    } else if (verb === "cls") {
      console.log(fs.readdirSync(remote).join("\\n"));
    } else if (verb === "lcd") {
      localDir = path.resolve(localDir, args[0]);
    } else if (verb === "get") {
      fs.copyFileSync(at(args[0]), path.join(localDir, path.basename(args[0])));
    } else if (verb === "rm") {
      fs.rmSync(at(args.at(-1)), { recursive: true });
      check(command);
    } else if (verb === "mkdir") {
      // An FTP server answers 550 when the folder is already there.
      fs.mkdirSync(at(args.at(-1)));
    } else if (verb === "mv") {
      if (process.env.FAKE_REFUSE === args[1]) throw new Error("550 rename refused: " + args[1]);
      fs.renameSync(at(args[0]), at(args[1]));
      check(command);
    } else if (verb === "mirror") {
      if (args.includes("--reverse")) mirror(args);
      else download(args);
    } else {
      throw new Error("unsupported command " + verb);
    }
  } catch (error) {
    console.error("fake lftp: " + command + ": " + error.message);
    status = 1;
    if (failExit) process.exit(1);
  }
}
process.exit(status);
`;

function deploy(t, { layout = ".", refuse = "" } = {}) {
  const work = mkdtempSync(path.join(tmpdir(), "capink-deploy-"));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  const remote = path.join(work, "remote");
  const site = path.join(remote, layout);
  const online = release("old");
  const next = release("new");
  write(site, {
    ...online,
    "_astro/index.ancient.css": "css of two releases ago",
    "_astro/page.ancient.js": 'import{i}from"./main.ancient.js";',
    "_astro/main.ancient.js": "js of two releases ago",
    "removed-page.txt": "no longer shipped",
    ".well-known/token": "host file",
    "cgi-bin/host.cgi": "host file",
    ".capink-staging/_astro/index.new.css": "left by a failed run",
  });
  write(path.join(work, "web/site/dist"), next);
  mkdirSync(path.join(work, "scripts"));
  if (existsSync(path.join(ROOT, "scripts/site-release-lftp.sh"))) {
    copyFileSync(path.join(ROOT, "scripts/site-release-lftp.sh"), path.join(work, "scripts/site-release-lftp.sh"));
  }
  const bin = path.join(work, "bin");
  write(bin, { "lftp": FAKE_LFTP, "package.json": '{"type":"module"}' });
  chmodSync(path.join(bin, "lftp"), 0o755);
  // The check reads releases relative to the site folder.
  writeFileSync(path.join(work, "releases.json"), JSON.stringify([online, next]));
  const problems = path.join(work, "problems.txt");
  writeFileSync(problems, "");
  const result = spawnSync("bash", ["-c", deployStepScript()], {
    cwd: work,
    encoding: "utf8",
    timeout: 60000,
    env: {
      PATH: `${bin}:${path.dirname(process.execPath)}:${process.env.PATH}`,
      TMPDIR: tmpdir(),
      FTP_SERVER: "ftp.example.test",
      FTP_USERNAME: "user",
      FTP_PASSWORD: "not-a-secret",
      FTP_PORT: "21",
      FAKE_REMOTE: site,
      FAKE_RELEASES: path.join(work, "releases.json"),
      FAKE_PROBLEMS: problems,
      FAKE_REFUSE: refuse,
    },
  });
  // cls lists the FTP root, which is above the site in the public_html layout.
  return { result, site, next, online, problems: readFileSync(problems, "utf8") };
}

for (const layout of [".", "public_html"]) {
  test(`a deploy never serves a mix of two releases (site in ${layout})`, (t) => {
    const { result, site, next, online, problems } = deploy(t, { layout });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(problems, "");
    assert.deepEqual(read(site), {
      ...next,
      "_astro/index.old.css": online["_astro/index.old.css"],
      "_astro/page.old.js": online["_astro/page.old.js"],
      "_astro/main.old.js": online["_astro/main.old.js"],
      "_astro/chunk.old.js": online["_astro/chunk.old.js"],
      ".well-known/token": "host file",
      "cgi-bin/host.cgi": "host file",
    });
  });
}

test("a server that refuses a rename fails the deploy and leaves the old pages working", (t) => {
  const { result, site, online, problems } = deploy(t, { refuse: "./theme-init.js" });
  assert.notEqual(result.status, 0);
  assert.equal(problems, "");
  const served = read(site);
  for (const name of ["index.html", "404.html", "theme-init.js", "version.json"]) {
    assert.equal(served[name], online[name], name);
  }
});

test("a deploy goes on, with a warning, when the online assets cannot be read", (t) => {
  const { result, site, next, online } = deploy(t, { refuse: "./_astro" });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /^::warning::could not read /m);
  const served = read(site);
  assert.equal(served["version.json"], next["version.json"]);
  // What the pages name is still known, so it stays.
  assert.equal(served["_astro/page.old.js"], online["_astro/page.old.js"]);
});
