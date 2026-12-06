/**
 * CapInk Stream Deck TCP JSON-RPC Bridge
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

const ACTION_COMMANDS = Object.freeze({
  pen: { SetTool: "Pen" },
  "com.capdesis.capink.pen": { SetTool: "Pen" },
  clear: "ClearBoard",
  "com.capdesis.capink.clear": "ClearBoard",
  stealth: "ToggleToolbarCapture",
  "com.capdesis.capink.stealth": "ToggleToolbarCapture",
  blackboard: "ToggleBlackboard",
  "com.capdesis.capink.blackboard": "ToggleBlackboard",
});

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
  const host = options.host || process.env.CAPINK_TCP_HOST || DEFAULT_HOST;
  const envPort = process.env.CAPINK_TCP_PORT
    ? Number.parseInt(process.env.CAPINK_TCP_PORT, 10)
    : undefined;
  const port =
    Number.isInteger(options.port) && options.port > 0
      ? options.port
      : Number.isInteger(envPort) && envPort > 0
        ? envPort
        : DEFAULT_PORT;
  const authToken =
    typeof options.authToken === "string"
      ? options.authToken
      : process.env.CAPINK_AUTH_TOKEN;
  const timeoutMs =
    Number.isInteger(options.timeoutMs) && options.timeoutMs > 0
      ? options.timeoutMs
      : DEFAULT_TIMEOUT_MS;

  const resolvedCommand = resolveActionCommand(command);
  const request = {
    id: Date.now(),
    command: resolvedCommand,
  };
  if (typeof authToken === "string" && authToken.length > 0) {
    request.auth_token = authToken;
  }

  return new Promise((resolve) => {
    let settled = false;
    let buffer = "";

    const finish = (result) => {
      if (!settled) {
        settled = true;
        resolve(result);
      }
    };

    const client = net.createConnection({ host, port }, () => {
      client.write(`${JSON.stringify(request)}\n`);
      client.end();
    });

    client.setTimeout(timeoutMs);

    client.on("data", (chunk) => {
      buffer += chunk.toString("utf8");
    });

    client.on("end", () => {
      const trimmed = buffer.trim();
      if (trimmed.length > 0) {
        try {
          finish(JSON.parse(trimmed.split(/\r?\n/)[0]));
          return;
        } catch (_err) {
          // Fall through to raw acknowledgement if response is non-JSON.
        }
      }
      finish({ id: request.id, ok: true, message: "sent" });
    });

    client.on("timeout", () => {
      client.destroy();
      finish({ id: request.id, ok: false, message: "connection timed out" });
    });

    client.on("error", (err) => {
      finish({ id: request.id, ok: false, message: err.message });
    });
  });
}

function sendAction(action, options = {}) {
  return sendCommand(resolveActionCommand(action), options);
}

module.exports = {
  DEFAULT_HOST,
  DEFAULT_PORT,
  ACTION_COMMANDS,
  resolveActionCommand,
  sendAction,
  sendCommand,
};
