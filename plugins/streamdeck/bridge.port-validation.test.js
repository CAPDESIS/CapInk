"use strict";
// Regression tests for issue #217: an explicitly configured but invalid Stream Deck
// bridge port must fail closed (ok:false + showAlert, zero network, zero auth leak)
// instead of silently falling back to 9002. Empty/null/absent ports remain unset and
// keep the existing default behavior.
const assert = require("assert");
const net = require("net");
const bridge = require("./com.capdesis.capink.sdPlugin/bridge.js");

const TOKEN = "capink-unit-test-token-not-real";
const ACTION = "com.capdesis.capink.pen";
const PLUGIN_ARGS = ["-port", "28196", "-pluginUUID", "uuid-1", "-registerEvent", "registerPlugin"];

const originalCreateConnection = net.createConnection;
const originalConsoleError = console.error;
const originalEnv = {
  CAPINK_TCP_HOST: process.env.CAPINK_TCP_HOST,
  CAPINK_TCP_PORT: process.env.CAPINK_TCP_PORT,
  CAPINK_ALLOW_REMOTE: process.env.CAPINK_ALLOW_REMOTE,
  CAPINK_AUTH_TOKEN: process.env.CAPINK_AUTH_TOKEN,
};

let connections = [];
const loggedErrors = [];

function restoreAll() {
  net.createConnection = originalCreateConnection;
  console.error = originalConsoleError;
  for (const [key, value] of Object.entries(originalEnv)) {
    if (value === undefined) {
      delete process.env[key];
    } else {
      process.env[key] = value;
    }
  }
}

function installFakeNet() {
  connections = [];
  net.createConnection = (options, onConnect) => {
    const entry = { host: options.host, port: options.port, payload: "" };
    connections.push(entry);
    const handlers = {};
    const client = {
      setTimeout() {},
      on(event, handler) {
        handlers[event] = handler;
        return client;
      },
      write(chunk) {
        entry.payload += String(chunk);
        return true;
      },
      end() {
        setImmediate(() => {
          if (typeof handlers.data === "function") {
            handlers.data(Buffer.from(JSON.stringify({ id: 1, ok: true }) + "\n", "utf8"));
          }
        });
      },
      destroy() {},
    };
    setImmediate(() => {
      if (typeof onConnect === "function") onConnect();
    });
    return client;
  };
}

async function runKeyDown({
  globalSettings = {},
  perKeySettings = {},
  context = "ctx-test",
} = {}) {
  connections = [];
  const frames = [];
  const socket = {
    send(data) {
      frames.push(JSON.parse(data));
    },
    close() {},
  };
  let handle;
  try {
    handle = bridge.startStreamDeckPlugin(PLUGIN_ARGS, {
      createSocket: () => socket,
      setTimeoutFn: () => ({ unref() {} }),
    });
    assert.ok(handle, "plugin should start");
    socket.onopen();
    frames.length = 0;
    await socket.onmessage({
      data: JSON.stringify({
        event: "didReceiveGlobalSettings",
        payload: { settings: globalSettings },
      }),
    });
    await socket.onmessage({
      data: JSON.stringify({
        event: "keyDown",
        action: ACTION,
        context,
        payload: { settings: perKeySettings },
      }),
    });
  } finally {
    if (handle) handle.stop();
  }
  return { frames, connections: connections.slice() };
}

function alertsFor(frames, context) {
  return frames.filter((frame) => frame.event === "showAlert" && frame.context === context);
}

function parsePayload(connection) {
  const raw = connection.payload.trim();
  assert.ok(raw.length > 0, "expected a JSON-RPC request payload");
  return JSON.parse(raw);
}

async function assertFailsClosed({ perKeySettings, globalSettings }) {
  const context = "ctx-invalid";
  loggedErrors.length = 0;
  const { frames, connections: opened } = await runKeyDown({
    perKeySettings,
    globalSettings,
    context,
  });
  assert.strictEqual(
    opened.length,
    0,
    `invalid configured port must not open any TCP connection (got: ${opened
      .map((connection) => `${connection.host}:${connection.port} auth=${connection.payload.includes(TOKEN)}`)
      .join(", ")})`
  );
  assert.strictEqual(
    alertsFor(frames, context).length,
    1,
    "invalid configured port must show a Stream Deck alert"
  );
  assert.ok(
    loggedErrors.some((line) => line.includes("invalid TCP port")),
    "invalid configured port must log an explicit invalid TCP port error"
  );
  for (const line of loggedErrors) {
    assert.ok(!line.includes(TOKEN), `console.error must not leak auth token: ${line}`);
  }
}

async function assertValidConnection({
  perKeySettings,
  globalSettings,
  expectedPort,
  expectedToken = TOKEN,
}) {
  const context = "ctx-valid";
  loggedErrors.length = 0;
  const { frames, connections: opened } = await runKeyDown({
    perKeySettings,
    globalSettings,
    context,
  });
  assert.strictEqual(opened.length, 1, "valid configuration must open exactly one connection");
  assert.strictEqual(opened[0].host, "127.0.0.1");
  assert.strictEqual(opened[0].port, expectedPort);
  const request = parsePayload(opened[0]);
  assert.deepStrictEqual(request.command, { SetTool: "Pen" });
  if (expectedToken) {
    assert.strictEqual(request.auth_token, expectedToken);
  } else {
    assert.ok(!("auth_token" in request), "request must not include an auth token when unset");
  }
  assert.strictEqual(alertsFor(frames, context).length, 0, "valid port must not show an alert");
  assert.strictEqual(loggedErrors.length, 0, "valid port must not log errors");
}

async function main() {
  delete process.env.CAPINK_TCP_HOST;
  delete process.env.CAPINK_TCP_PORT;
  delete process.env.CAPINK_ALLOW_REMOTE;
  delete process.env.CAPINK_AUTH_TOKEN;

  installFakeNet();
  console.error = (...args) => {
    loggedErrors.push(args.map(String).join(" "));
  };

  // 1. Invalid per-key port overrides a valid global port: fail closed, no 9002 fallback.
  for (const invalidPort of [
    0,
    99999,
    "abc",
    "0",
    "-1",
    "65536",
    "9002abc",
    3.5,
    true,
    {},
  ]) {
    await assertFailsClosed({
      perKeySettings: { port: invalidPort, authToken: TOKEN },
      globalSettings: { host: "127.0.0.1", port: 9002, authToken: TOKEN },
    });
  }

  // 2. Invalid global port with no per-key override: fail closed, no 9002 fallback.
  for (const invalidPort of [0, 99999, "abc"]) {
    await assertFailsClosed({
      perKeySettings: {},
      globalSettings: { port: invalidPort, authToken: TOKEN },
    });
  }

  // 3. Empty/whitespace per-key port falls through to an invalid global port: fail closed.
  for (const emptyPort of ["", "   "]) {
    await assertFailsClosed({
      perKeySettings: { port: emptyPort, authToken: TOKEN },
      globalSettings: { port: "abc", authToken: TOKEN },
    });
  }

  // 4. Absent/unset/empty ports keep the default 127.0.0.1:9002 behavior and send auth.
  await assertValidConnection({
    perKeySettings: {},
    globalSettings: { authToken: TOKEN },
    expectedPort: 9002,
  });
  await assertValidConnection({
    perKeySettings: { port: "" },
    globalSettings: { port: "", authToken: TOKEN },
    expectedPort: 9002,
  });
  await assertValidConnection({
    perKeySettings: {},
    globalSettings: { port: "   ", authToken: TOKEN },
    expectedPort: 9002,
  });
  await assertValidConnection({
    perKeySettings: {},
    globalSettings: { port: null, authToken: TOKEN },
    expectedPort: 9002,
  });

  // 5. Valid configured ports (numeric/string, per-key/global) are forwarded verbatim.
  await assertValidConnection({
    perKeySettings: {},
    globalSettings: { port: 19001, authToken: TOKEN },
    expectedPort: 19001,
  });
  await assertValidConnection({
    perKeySettings: {},
    globalSettings: { port: "19002", authToken: TOKEN },
    expectedPort: 19002,
  });
  await assertValidConnection({
    perKeySettings: { port: 9002 },
    globalSettings: { port: 19003, authToken: TOKEN },
    expectedPort: 9002,
  });
  await assertValidConnection({
    perKeySettings: { port: 19004, authToken: TOKEN },
    globalSettings: { port: 19005 },
    expectedPort: 19004,
  });
  await assertValidConnection({
    perKeySettings: { port: " 19006 ", authToken: TOKEN },
    globalSettings: {},
    expectedPort: 19006,
  });
  await assertValidConnection({
    perKeySettings: { port: "", authToken: TOKEN },
    globalSettings: { port: 19007 },
    expectedPort: 19007,
  });
  await assertValidConnection({
    perKeySettings: { port: null, authToken: TOKEN },
    globalSettings: { port: 19008 },
    expectedPort: 19008,
  });

  // 6. Default env override still works when no port is configured.
  process.env.CAPINK_TCP_PORT = "19009";
  process.env.CAPINK_AUTH_TOKEN = TOKEN;
  await assertValidConnection({
    perKeySettings: {},
    globalSettings: {},
    expectedPort: 19009,
  });
  delete process.env.CAPINK_TCP_PORT;
  delete process.env.CAPINK_AUTH_TOKEN;

  // 7. No configured or env auth token -> no auth_token field is sent.
  await assertValidConnection({
    perKeySettings: { port: 19010 },
    globalSettings: {},
    expectedPort: 19010,
    expectedToken: null,
  });

  // 8. sendCommand itself fails closed on invalid explicit ports without opening a socket.
  for (const invalidPort of [0, 99999, "abc", "", "9002abc", -1]) {
    connections = [];
    const result = await bridge.sendCommand("Pen", { port: invalidPort, authToken: TOKEN });
    assert.strictEqual(result.ok, false);
    assert.match(result.message, /invalid TCP port/);
    assert.strictEqual(connections.length, 0, "sendCommand must not connect on invalid port");
    assert.ok(!JSON.stringify(result).includes(TOKEN), "error result must not contain auth token");
  }
  connections = [];
  const defaultResult = await bridge.sendCommand("Pen", { authToken: TOKEN });
  assert.strictEqual(defaultResult.ok, true);
  assert.strictEqual(connections.length, 1);
  assert.strictEqual(connections[0].host, "127.0.0.1");
  assert.strictEqual(connections[0].port, bridge.DEFAULT_PORT);
  assert.strictEqual(parsePayload(connections[0]).auth_token, TOKEN);
}

main().then(
  () => {
    restoreAll();
    console.log(
      "Verified Stream Deck bridge invalid-port fail-closed handling and default port behavior."
    );
  },
  (err) => {
    restoreAll();
    process.stderr.write(`${err && err.stack ? err.stack : String(err)}\n`);
    process.exit(1);
  }
);
