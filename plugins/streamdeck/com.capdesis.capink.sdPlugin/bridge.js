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
const http = require("http");
const crypto = require("crypto");

const DEFAULT_HOST = "127.0.0.1";
const DEFAULT_PORT = 9002;
const DEFAULT_TIMEOUT_MS = 2000;
const MAX_RESPONSE_BYTES = 8192;
const MAX_WS_FRAME_BYTES = 65536;
const WS_GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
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
  const rawHost =
    typeof opts.host === "string" && opts.host.trim().length > 0
      ? opts.host
      : process.env.CAPINK_TCP_HOST || DEFAULT_HOST;
  const host = String(rawHost).trim();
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

  if (!allowRemote && !isLoopbackHost(host)) {
    return Promise.resolve({
      id: request.id,
      ok: false,
      message: "refusing to send auth token to non-loopback host without allowRemote opt-in",
    });
  }

  let port = DEFAULT_PORT;
  if (opts.port !== undefined) {
    const parsedOptPort =
      typeof opts.port === "string"
        ? parsePortString(opts.port)
        : isValidPort(opts.port)
          ? opts.port
          : null;
    if (parsedOptPort === null) {
      return Promise.resolve({
        id: request.id,
        ok: false,
        message: `invalid TCP port: ${String(opts.port)}`,
      });
    }
    port = parsedOptPort;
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

  if (typeof authToken === "string" && authToken.length > 0) {
    request.auth_token = authToken;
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

function createLocalhostWebSocket(wsPort) {
  if (!isValidPort(wsPort)) {
    throw new Error(`Invalid WebSocket port: ${String(wsPort)}`);
  }
  const client = {
    readyState: 0,
    onopen: null,
    onmessage: null,
    onerror: null,
    onclose: null,
    _socket: null,
    send(data) {
      if (client.readyState !== 1 || !client._socket || client._socket.destroyed) {
        throw new Error("WebSocket is not open");
      }
      const payload = Buffer.from(String(data), "utf8");
      const maskKey = crypto.randomBytes(4);
      let header;
      if (payload.length < 126) {
        header = Buffer.alloc(6);
        header[0] = 0x81;
        header[1] = 0x80 | payload.length;
        maskKey.copy(header, 2);
      } else if (payload.length <= 0xffff) {
        header = Buffer.alloc(8);
        header[0] = 0x81;
        header[1] = 0x80 | 126;
        header.writeUInt16BE(payload.length, 2);
        maskKey.copy(header, 4);
      } else {
        throw new Error("WebSocket outgoing frame exceeds 64 KiB limit");
      }
      const masked = Buffer.allocUnsafe(payload.length);
      for (let i = 0; i < payload.length; i += 1) {
        masked[i] = payload[i] ^ maskKey[i & 3];
      }
      client._socket.write(Buffer.concat([header, masked]));
    },
    close() {
      if (client.readyState >= 2) {
        return;
      }
      client.readyState = 2;
      if (client._socket && !client._socket.destroyed) {
        const maskKey = crypto.randomBytes(4);
        const closeFrame = Buffer.alloc(6);
        closeFrame[0] = 0x88;
        closeFrame[1] = 0x80;
        maskKey.copy(closeFrame, 2);
        try {
          client._socket.end(closeFrame);
        } catch (_err) {
          client._socket.destroy();
        }
      }
    },
  };

  const secKey = crypto.randomBytes(16).toString("base64");
  const expectedAccept = crypto
    .createHash("sha1")
    .update(secKey + WS_GUID)
    .digest("base64");

  const req = http.request({
    hostname: "127.0.0.1",
    port: wsPort,
    path: "/",
    method: "GET",
    headers: {
      Connection: "Upgrade",
      Upgrade: "websocket",
      "Sec-WebSocket-Version": "13",
      "Sec-WebSocket-Key": secKey,
    },
  });

  const emitError = (err) => {
    client.readyState = 3;
    if (typeof client.onerror === "function") {
      client.onerror(err);
    }
  };

  let closedNotified = false;
  const emitClose = () => {
    client.readyState = 3;
    if (!closedNotified) {
      closedNotified = true;
      if (typeof client.onclose === "function") {
        client.onclose();
      }
    }
  };

  const sendControlFrame = (opcode, payloadBuf) => {
    if (socketDestroyed() || !client._socket || client._socket.destroyed) return;
    const data = Buffer.isBuffer(payloadBuf) ? payloadBuf : Buffer.alloc(0);
    if (data.length > 125) return;
    const mk = crypto.randomBytes(4);
    const hdr = Buffer.alloc(6);
    hdr[0] = 0x80 | (opcode & 0x0f);
    hdr[1] = 0x80 | data.length;
    mk.copy(hdr, 2);
    const masked = Buffer.allocUnsafe(data.length);
    for (let i = 0; i < data.length; i += 1) {
      masked[i] = data[i] ^ mk[i & 3];
    }
    client._socket.write(Buffer.concat([hdr, masked]));
  };
  const socketDestroyed = () => !client._socket || client._socket.destroyed;

  req.on("upgrade", (res, socket, head) => {
    const accept = String(res.headers["sec-websocket-accept"] || "").trim();
    if (accept !== expectedAccept) {
      socket.destroy();
      emitError(new Error("Invalid Sec-WebSocket-Accept handshake header"));
      return;
    }

    client._socket = socket;
    client.readyState = 1;
    let rx = head && head.length > 0 ? Buffer.from(head) : Buffer.alloc(0);
    let fragChunks = [];

    const drainFrames = () => {
      while (rx.length >= 2) {
        const b0 = rx[0];
        const b1 = rx[1];
        const fin = (b0 & 0x80) !== 0;
        const rsv = b0 & 0x70;
        const opcode = b0 & 0x0f;
        const masked = (b1 & 0x80) !== 0;
        if (rsv !== 0) {
          socket.destroy();
          emitError(new Error("WebSocket frame sets reserved RSV bits"));
          return;
        }
        const isControl = (opcode & 0x08) !== 0;
        let len = b1 & 0x7f;
        if (isControl && (!fin || len > 125)) {
          socket.destroy();
          emitError(new Error("Invalid fragmented or oversized WebSocket control frame"));
          return;
        }
        let off = 2;
        if (len === 126) {
          if (rx.length < 4) return;
          len = rx.readUInt16BE(2);
          off = 4;
        } else if (len === 127) {
          if (rx.length < 10) return;
          const hi = rx.readUInt32BE(2);
          const lo = rx.readUInt32BE(6);
          if (hi !== 0 || lo > MAX_WS_FRAME_BYTES) {
            socket.destroy();
            emitError(new Error("Incoming WebSocket frame exceeds size limit"));
            return;
          }
          len = lo;
          off = 10;
        }
        if (len > MAX_WS_FRAME_BYTES) {
          socket.destroy();
          emitError(new Error("Incoming WebSocket frame exceeds size limit"));
          return;
        }
        const maskLen = masked ? 4 : 0;
        if (rx.length < off + maskLen + len) {
          return;
        }
        let payload = rx.subarray(off + maskLen, off + maskLen + len);
        if (masked) {
          const mk = rx.subarray(off, off + 4);
          const unmasked = Buffer.allocUnsafe(len);
          for (let i = 0; i < len; i += 1) {
            unmasked[i] = payload[i] ^ mk[i & 3];
          }
          payload = unmasked;
        } else {
          payload = Buffer.from(payload);
        }
        rx = rx.subarray(off + maskLen + len);

        if (opcode === 0x8) {
          const closeCode = payload.length >= 2 ? payload.subarray(0, 2) : Buffer.alloc(0);
          sendControlFrame(0x8, closeCode);
          socket.end();
          emitClose();
          return;
        }
        if (opcode === 0x9) {
          // Pong frame reply for Stream Deck keepalive pings
          sendControlFrame(0xA, payload);
          continue;
        }
        if (opcode === 0xA) {
          continue;
        }
        if (opcode === 0x0) {
          if (fragChunks.length === 0) {
            socket.destroy();
            emitError(new Error("Unexpected WebSocket continuation frame"));
            return;
          }
        } else if (opcode === 0x1 || opcode === 0x2) {
          if (fragChunks.length > 0) {
            socket.destroy();
            emitError(new Error("New WebSocket data frame received before fragmented message ended"));
            return;
          }
        } else {
          socket.destroy();
          emitError(new Error(`Unsupported WebSocket opcode ${opcode}`));
          return;
        }
        fragChunks.push(payload);
        const totalFrag = fragChunks.reduce((acc, c) => acc + c.length, 0);
        if (totalFrag > MAX_WS_FRAME_BYTES) {
          fragChunks = [];
          socket.destroy();
          emitError(new Error("Fragmented WebSocket message exceeds size limit"));
          return;
        }
        if (fin) {
          const msgText = Buffer.concat(fragChunks).toString("utf8");
          fragChunks = [];
          if (typeof client.onmessage === "function") {
            client.onmessage({ data: msgText });
          }
        }
      }
    };

    socket.on("data", (chunk) => {
      rx = Buffer.concat([rx, chunk]);
      drainFrames();
    });
    socket.on("error", (err) => emitError(err));
    socket.on("close", () => emitClose());

    if (typeof client.onopen === "function") {
      client.onopen();
    }
    if (rx.length > 0) {
      drainFrames();
    }
  });

  req.on("response", (res) => {
    emitError(new Error(`Unexpected HTTP status ${res.statusCode} during WebSocket upgrade`));
  });
  req.on("error", (err) => emitError(err));
  req.end();
  return client;
}

const RECONNECT_BASE_MS = 500;
const RECONNECT_MAX_MS = 30000;

/** Exponential backoff for Stream Deck WebSocket reconnects: 500ms, 1s, 2s ... capped at 30s. */
function reconnectDelayMs(attempt) {
  const n = Number.isInteger(attempt) && attempt > 0 ? attempt : 0;
  return Math.min(RECONNECT_MAX_MS, RECONNECT_BASE_MS * 2 ** Math.min(n, 16));
}

/**
 * Starts the plugin. If the Stream Deck WebSocket drops, reconnects with backoff and registers
 * again (`registerEvent` + `getGlobalSettings`), so the plugin does not stay dead until restarted.
 * `options.createSocket(port)` and `options.setTimeoutFn` exist for tests.
 */
function startStreamDeckPlugin(argv = process.argv.slice(2), options = {}) {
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

  const createSocket =
    typeof options.createSocket === "function"
      ? options.createSocket
      : (port) => {
          let WebSocketImpl = globalThis.WebSocket;
          if (typeof WebSocketImpl !== "function") {
            try {
              WebSocketImpl = require("ws");
            } catch (_err) {
              WebSocketImpl = null;
            }
          }
          return typeof WebSocketImpl === "function"
            ? new WebSocketImpl(`ws://127.0.0.1:${port}`)
            : createLocalhostWebSocket(port);
        };
  const timer = typeof options.setTimeoutFn === "function" ? options.setTimeoutFn : setTimeout;
  const clearTimer =
    typeof options.clearTimeoutFn === "function" ? options.clearTimeoutFn : clearTimeout;

  let ws = null;
  let stopped = false;
  let attempt = 0;
  let reconnectScheduled = false;
  let reconnectHandle = null;

  const scheduleReconnect = () => {
    if (stopped || reconnectScheduled) {
      return;
    }
    reconnectScheduled = true;
    const delay = reconnectDelayMs(attempt);
    attempt += 1;
    reconnectHandle = timer(() => {
      reconnectHandle = null;
      reconnectScheduled = false;
      connect();
    }, delay);
  };

  const connect = () => {
    if (stopped) {
      return;
    }
    try {
      ws = createSocket(wsPort);
    } catch (err) {
      console.error(
        `Failed to open Stream Deck WebSocket: ${err && err.message ? err.message : String(err)}`
      );
      if (attempt === 0 && !options.retryInitialFailure) {
        process.exitCode = 1;
        return;
      }
      scheduleReconnect();
      return;
    }
    wire(ws);
  };

  const wire = (ws) => {
  let globalSettings = {};

  ws.onopen = () => {
    attempt = 0;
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
      const host =
        typeof perKeySettings.host === "string" && perKeySettings.host.trim().length > 0
          ? perKeySettings.host
          : globalSettings.host;
      const rawPort =
        perKeySettings.port !== undefined &&
        perKeySettings.port !== null &&
        String(perKeySettings.port).trim().length > 0
          ? perKeySettings.port
          : globalSettings.port;
      const portConfigured =
        rawPort !== undefined &&
        rawPort !== null &&
        !(typeof rawPort === "string" && rawPort.trim().length === 0);
      const resolvedPort =
        typeof rawPort === "string"
          ? parsePortString(rawPort)
          : Number.isInteger(rawPort) && isValidPort(rawPort)
            ? rawPort
            : null;
      const authToken =
        typeof perKeySettings.authToken === "string" && perKeySettings.authToken.length > 0
          ? perKeySettings.authToken
          : globalSettings.authToken;
      if (typeof host === "string" && host.trim().length > 0) opts.host = host.trim();
      if (resolvedPort !== null) opts.port = resolvedPort;
      if (typeof authToken === "string" && authToken.length > 0) opts.authToken = authToken;

      // An explicitly configured but invalid port must fail closed: never omit opts.port
      // and let sendCommand fall back to 9002 with auth_token attached.
      const result =
        portConfigured && resolvedPort === null
          ? { ok: false, message: `invalid TCP port: ${String(rawPort)}` }
          : await sendAction(msg.action, opts);
      if (!result.ok) {
        console.error(
          `CapInk action '${msg.action}' failed: ${result.message || "unknown error"}`
        );
        if (typeof msg.context === "string" && msg.context.length > 0) {
          try {
            ws.send(JSON.stringify({ event: "showAlert", context: msg.context }));
          } catch (_sendErr) {
            /* ignore alert error if socket closed */
          }
        }
      }
    }
  };

  ws.onerror = (err) => {
    const detail = err && err.message ? err.message : String(err || "WebSocket error");
    console.error(`Stream Deck WebSocket error: ${detail}`);
    scheduleReconnect();
  };

  ws.onclose = () => {
    scheduleReconnect();
  };
  };

  connect();
  const handle = {
    get socket() {
      return ws;
    },
    close() {
      handle.stop();
    },
    stop() {
      stopped = true;
      if (reconnectHandle !== null) {
        clearTimer(reconnectHandle);
        reconnectHandle = null;
        reconnectScheduled = false;
      }
      if (ws && typeof ws.close === "function") {
        try {
          ws.close();
        } catch (_err) {
          /* already closed */
        }
      }
    },
  };
  return handle;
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
  createLocalhostWebSocket,
  isLoopbackHost,
  isValidPort,
  parsePortString,
  parseStreamDeckArgs,
  resolveActionCommand,
  sendAction,
  sendCommand,
  reconnectDelayMs,
  startStreamDeckPlugin,
};
