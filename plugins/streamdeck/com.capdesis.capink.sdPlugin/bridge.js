/**
 * CapInk Stream Deck TCP JSON-RPC Bridge & SDK v2 Plugin Entrypoint
 *
 * Setup in CapInk `config.json`:
 *   - Windows: `%APPDATA%\CapInk\config.json`
 *   - macOS:   `~/Library/Application Support/CapInk/config.json`
 *   - Linux:   `~/.config/capink/config.json`
 *
 * By default (`NetworkControlConfig::default()`), CapInk listens on `127.0.0.1:9002`
 * with `tcp_enabled = false` and `require_auth = true`. Enable the local bridge in
 * `config.json` under `"network"`:
 *   {
 *     "network": {
 *       "tcp_enabled": true,
 *       "tcp_bind_addr": "127.0.0.1",
 *       "tcp_port": 9002,
 *       "require_auth": true,
 *       "auth_token": "your-local-secret-token"
 *     }
 *   }
 *
 * Pass `authToken` in `options` (or set `CAPINK_AUTH_TOKEN`) when `require_auth` is true.
 */

const net = require("net");

const DEFAULT_HOST = "127.0.0.1";
const DEFAULT_PORT = 9002;
const DEFAULT_TIMEOUT_MS = 2000;
const MAX_RESPONSE_BYTES = 8192;
const LOOPBACK_HOSTS = new Set(["127.0.0.1", "::1", "localhost"]);

const ACTION_COMMANDS = Object.freeze({
  pen: { SetTool: "Pen" },
  "com.capdesis.capink.pen": { SetTool: "Pen" },
  highlighter: { SetTool: "Highlighter" },
  "com.capdesis.capink.highlighter": { SetTool: "Highlighter" },
  eraser: { SetTool: "EraserStroke" },
  "com.capdesis.capink.eraser": { SetTool: "EraserStroke" },
  arrow: { SetTool: "Arrow" },
  "com.capdesis.capink.arrow": { SetTool: "Arrow" },
  laser: { SetTool: "Laser" },
  "com.capdesis.capink.laser": { SetTool: "Laser" },
  spotlight: { SetTool: "Spotlight" },
  "com.capdesis.capink.spotlight": { SetTool: "Spotlight" },
  clear: "ClearBoard",
  "com.capdesis.capink.clear": "ClearBoard",
  undo: "Undo",
  "com.capdesis.capink.undo": "Undo",
  redo: "Redo",
  "com.capdesis.capink.redo": "Redo",
  whiteboard: "ToggleWhiteboard",
  "com.capdesis.capink.whiteboard": "ToggleWhiteboard",
  blackboard: "ToggleBlackboard",
  "com.capdesis.capink.blackboard": "ToggleBlackboard",
  freeze: "ToggleFreezeZoom",
  "com.capdesis.capink.freeze": "ToggleFreezeZoom",
  stealth: "ToggleToolbarCapture",
  "com.capdesis.capink.stealth": "ToggleToolbarCapture",
  clickthrough: "ToggleClickThrough",
  "com.capdesis.capink.clickthrough": "ToggleClickThrough",
  togglefill: "ToggleShapeFilled",
  "com.capdesis.capink.togglefill": "ToggleShapeFilled",
  strokestyle: "CycleStrokeStyle",
  "com.capdesis.capink.strokestyle": "CycleStrokeStyle",
  savepng: "SaveSnapshotPng",
  "com.capdesis.capink.savepng": "SaveSnapshotPng",
  redact: { SetTool: "Redact" },
  "com.capdesis.capink.redact": { SetTool: "Redact" },
  timer: "ToggleTimer",
  "com.capdesis.capink.timer": "ToggleTimer",
  loupe: "ToggleLoupe",
  "com.capdesis.capink.loupe": "ToggleLoupe",
  rainbow: "ToggleRainbowInk",
  "com.capdesis.capink.rainbow": "ToggleRainbowInk",
  widthdown: "DecreaseWidth",
  "com.capdesis.capink.widthdown": "DecreaseWidth",
  widthup: "IncreaseWidth",
  "com.capdesis.capink.widthup": "IncreaseWidth",
});

function isValidPort(port) {
  return Number.isInteger(port) && port >= 1 && port <= 65535;
}

function isLoopbackHost(host) {
  if (typeof host !== "string") {
    return false;
  }
  const normalized = host.trim().toLowerCase().replace(/^\[(.*)\]$/, "$1");
  return LOOPBACK_HOSTS.has(normalized);
}

function parsePortString(value) {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  if (!/^\d+$/.test(trimmed)) {
    return null;
  }
  const parsed = Number.parseInt(trimmed, 10);
  return isValidPort(parsed) ? parsed : null;
}

function resolveActionCommand(actionOrCommand) {
  if (typeof actionOrCommand === "string") {
    const key = actionOrCommand.trim();
    if (Object.prototype.hasOwnProperty.call(ACTION_COMMANDS, key)) {
      return ACTION_COMMANDS[key];
    }
    const lower = key.toLowerCase();
    if (Object.prototype.hasOwnProperty.call(ACTION_COMMANDS, lower)) {
      return ACTION_COMMANDS[lower];
    }
  }
  return actionOrCommand;
}

function sendCommand(command, options = {}) {
  const opts = options && typeof options === "object" ? options : {};
  const host = opts.host || process.env.CAPINK_TCP_HOST || DEFAULT_HOST;
  const allowRemote =
    opts.allowRemote === true || process.env.CAPINK_ALLOW_REMOTE === "1";
  const authToken =
    typeof opts.authToken === "string"
      ? opts.authToken
      : process.env.CAPINK_AUTH_TOKEN;
  const timeoutMs =
    Number.isInteger(opts.timeoutMs) && opts.timeoutMs > 0
      ? opts.timeoutMs
      : DEFAULT_TIMEOUT_MS;

  const resolvedCommand = resolveActionCommand(command);
  const request = {
    id: Date.now(),
    command: resolvedCommand,
  };
  if (typeof authToken === "string" && authToken.length > 0) {
    request.auth_token = authToken;
  }

  if (!allowRemote && !isLoopbackHost(host)) {
    return Promise.resolve({
      id: request.id,
      ok: false,
      message: "refusing to send auth token to non-loopback host without allowRemote opt-in",
    });
  }

  let port = DEFAULT_PORT;
  if (opts.port !== undefined) {
    if (!isValidPort(opts.port)) {
      return Promise.resolve({
        id: request.id,
        ok: false,
        message: `invalid TCP port: ${String(opts.port)}`,
      });
    }
    port = opts.port;
  } else if (
    typeof process.env.CAPINK_TCP_PORT === "string" &&
    process.env.CAPINK_TCP_PORT.trim().length > 0
  ) {
    const parsedEnvPort = parsePortString(process.env.CAPINK_TCP_PORT);
    if (parsedEnvPort === null) {
      return Promise.resolve({
        id: request.id,
        ok: false,
        message: `invalid CAPINK_TCP_PORT: ${process.env.CAPINK_TCP_PORT}`,
      });
    }
    port = parsedEnvPort;
  }

  let payload;
  try {
    payload = `${JSON.stringify(request)}\n`;
  } catch (err) {
    return Promise.resolve({
      id: request.id,
      ok: false,
      message: err && err.message ? err.message : "failed to serialize request",
    });
  }

  return new Promise((resolve) => {
    let settled = false;
    const chunks = [];
    let totalBytes = 0;

    const finish = (result) => {
      if (!settled) {
        settled = true;
        resolve(result);
      }
    };

    const parseAndFinish = (rawText) => {
      const trimmed = rawText.trim();
      if (!trimmed) {
        finish({
          id: request.id,
          ok: false,
          message: "empty response from CapInk server",
        });
        return;
      }
      const firstLine = trimmed.split(/\r?\n/)[0];
      try {
        finish(JSON.parse(firstLine));
      } catch (_err) {
        finish({
          id: request.id,
          ok: false,
          message: "invalid JSON response from CapInk server",
        });
      }
    };

    let client;
    try {
      client = net.createConnection({ host, port }, () => {
        try {
          client.write(payload);
          client.end();
        } catch (err) {
          client.destroy();
          finish({
            id: request.id,
            ok: false,
            message: err && err.message ? err.message : "failed to write request",
          });
        }
      });
    } catch (err) {
      finish({
        id: request.id,
        ok: false,
        message: err && err.message ? err.message : "failed to create TCP connection",
      });
      return;
    }

    client.setTimeout(timeoutMs);

    client.on("data", (chunk) => {
      if (settled) {
        return;
      }
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(String(chunk), "utf8");
      totalBytes += buf.length;
      if (totalBytes > MAX_RESPONSE_BYTES) {
        client.destroy();
        finish({
          id: request.id,
          ok: false,
          message: `response exceeded ${MAX_RESPONSE_BYTES} byte limit`,
        });
        return;
      }
      chunks.push(buf);
      if (buf.includes(0x0a)) {
        const text = Buffer.concat(chunks).toString("utf8");
        client.destroy();
        parseAndFinish(text);
      }
    });

    client.on("end", () => {
      if (settled) {
        return;
      }
      const text = Buffer.concat(chunks).toString("utf8");
      parseAndFinish(text);
    });

    client.on("timeout", () => {
      client.destroy();
      finish({ id: request.id, ok: false, message: "connection timed out" });
    });

    client.on("error", (err) => {
      finish({
        id: request.id,
        ok: false,
        message: err && err.message ? err.message : "socket error",
      });
    });
  });
}

function sendAction(action, options = {}) {
  return sendCommand(resolveActionCommand(action), options);
}

function parseStreamDeckArgs(argv) {
  const args = {};
  for (let i = 0; i < argv.length; i += 1) {
    const flag = argv[i];
    const next = argv[i + 1];
    if (
      (flag === "-port" ||
        flag === "-pluginUUID" ||
        flag === "-registerEvent" ||
        flag === "-info") &&
      typeof next === "string"
    ) {
      args[flag.slice(1)] = next;
      i += 1;
    }
  }
  return args;
}

function startStreamDeckPlugin(argv = process.argv.slice(2)) {
  const args = parseStreamDeckArgs(argv);
  const wsPort = parsePortString(args.port);
  if (wsPort === null) {
    console.error("Missing or invalid Stream Deck -port argument (expected 1..65535).");
    process.exitCode = 1;
    return null;
  }
  if (!args.pluginUUID || !args.registerEvent) {
    console.error("Missing required Stream Deck -pluginUUID or -registerEvent argument.");
    process.exitCode = 1;
    return null;
  }

  let WebSocketImpl = globalThis.WebSocket;
  if (typeof WebSocketImpl !== "function") {
    try {
      WebSocketImpl = require("ws");
    } catch (_err) {
      console.error(
        "Stream Deck WebSocket bridge requires Node 20+ built-in globalThis.WebSocket or the 'ws' package."
      );
      process.exitCode = 1;
      return null;
    }
  }

  let ws;
  try {
    ws = new WebSocketImpl(`ws://127.0.0.1:${wsPort}`);
  } catch (err) {
    console.error(
      `Failed to open Stream Deck WebSocket: ${err && err.message ? err.message : String(err)}`
    );
    process.exitCode = 1;
    return null;
  }

  let globalSettings = {};

  ws.onopen = () => {
    try {
      ws.send(JSON.stringify({ event: args.registerEvent, uuid: args.pluginUUID }));
      ws.send(JSON.stringify({ event: "getGlobalSettings", context: args.pluginUUID }));
    } catch (err) {
      console.error(
        `Failed to register Stream Deck plugin: ${err && err.message ? err.message : String(err)}`
      );
    }
  };

  ws.onmessage = async (event) => {
    let msg;
    try {
      if (Buffer.isBuffer(event.data) && event.data.length > MAX_RESPONSE_BYTES) {
        console.error(
          `Ignoring oversized Stream Deck WebSocket payload (>${MAX_RESPONSE_BYTES} bytes)`
        );
        return;
      }
      const raw =
        typeof event.data === "string"
          ? event.data
          : Buffer.isBuffer(event.data)
            ? event.data.toString("utf8")
            : String(event.data);
      if (raw.length > MAX_RESPONSE_BYTES) {
        console.error(
          `Ignoring oversized Stream Deck WebSocket payload (${raw.length} > ${MAX_RESPONSE_BYTES})`
        );
        return;
      }
      msg = JSON.parse(raw);
    } catch (err) {
      console.error(
        `Invalid Stream Deck WebSocket payload: ${err && err.message ? err.message : String(err)}`
      );
      return;
    }

    if (
      msg &&
      msg.event === "didReceiveGlobalSettings" &&
      msg.payload &&
      msg.payload.settings &&
      typeof msg.payload.settings === "object"
    ) {
      globalSettings = msg.payload.settings;
      return;
    }

    if (msg && msg.event === "keyDown" && typeof msg.action === "string") {
      if (!Object.prototype.hasOwnProperty.call(ACTION_COMMANDS, msg.action)) {
        console.error(`Ignoring unknown Stream Deck action UUID: ${msg.action}`);
        return;
      }
      const perKeySettings =
        msg.payload && msg.payload.settings && typeof msg.payload.settings === "object"
          ? msg.payload.settings
          : {};
      const opts = {};
      const host = perKeySettings.host || globalSettings.host;
      const port = perKeySettings.port !== undefined ? perKeySettings.port : globalSettings.port;
      const authToken =
        typeof perKeySettings.authToken === "string" && perKeySettings.authToken.length > 0
          ? perKeySettings.authToken
          : globalSettings.authToken;
      if (typeof host === "string" && host.trim().length > 0) opts.host = host.trim();
      if (Number.isInteger(port) && isValidPort(port)) opts.port = port;
      if (typeof authToken === "string" && authToken.length > 0) opts.authToken = authToken;

      const result = await sendAction(msg.action, opts);
      if (!result.ok) {
        console.error(
          `CapInk action '${msg.action}' failed: ${result.message || "unknown error"}`
        );
      }
    }
  };

  ws.onerror = (err) => {
    const detail = err && err.message ? err.message : String(err || "WebSocket error");
    console.error(`Stream Deck WebSocket error: ${detail}`);
  };

  return ws;
}

if (require.main === module) {
  startStreamDeckPlugin();
}

module.exports = {
  DEFAULT_HOST,
  DEFAULT_PORT,
  MAX_RESPONSE_BYTES,
  LOOPBACK_HOSTS,
  ACTION_COMMANDS,
  isLoopbackHost,
  isValidPort,
  parsePortString,
  parseStreamDeckArgs,
  resolveActionCommand,
  sendAction,
  sendCommand,
  startStreamDeckPlugin,
};
