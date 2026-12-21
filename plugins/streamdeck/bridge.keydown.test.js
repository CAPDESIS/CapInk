"use strict";
// #211: boundary + keyDown dispatch coverage for bridge.js over real loopback sockets.
const assert = require("assert");
const crypto = require("crypto");
const http = require("http");
const net = require("net");
const { test } = require("node:test");
const bridge = require("./com.capdesis.capink.sdPlugin/bridge.js");

function startTcpServer(onLine) {
  return new Promise((resolve) => {
    const received = [];
    const server = net.createServer((socket) => {
      let buf = "";
      socket.setEncoding("utf8");
      socket.on("data", (chunk) => {
        buf += chunk;
        const nl = buf.indexOf("\n");
        if (nl >= 0) {
          const line = buf.slice(0, nl);
          buf = buf.slice(nl + 1);
          const parsed = JSON.parse(line);
          received.push(parsed);
          const reply = onLine(parsed, socket);
          if (reply !== null) socket.end(`${JSON.stringify(reply)}\n`);
        }
      });
      socket.on("error", () => {});
    });
    server.listen(0, "127.0.0.1", () =>
      resolve({ server, port: server.address().port, received })
    );
  });
}

function fakePluginSocketFactory() {
  const sockets = [];
  const createSocket = () => {
    const sent = [];
    const sock = {
      sent,
      send: (d) => sent.push(JSON.parse(d)),
      close() {},
    };
    sockets.push(sock);
    return sock;
  };
  return { sockets, createSocket };
}

const noReconnectTimer = () => ({});

test("parsePortString boundary ports", () => {
  assert.strictEqual(bridge.parsePortString("9002"), 9002);
  assert.strictEqual(bridge.parsePortString(" 9002 "), 9002);
  assert.strictEqual(bridge.parsePortString("1"), 1);
  assert.strictEqual(bridge.parsePortString("65535"), 65535);
  for (const bad of ["0", "-1", "65536", "NaN", "9002abc", "", "  ", "90.2"]) {
    assert.strictEqual(bridge.parsePortString(bad), null, `port ${JSON.stringify(bad)}`);
  }
  assert.strictEqual(bridge.parsePortString(9002), null);
  assert.strictEqual(bridge.parsePortString(null), null);
  assert.strictEqual(bridge.parsePortString(undefined), null);
});

test("isValidPort and isLoopbackHost boundaries", () => {
  for (const bad of [0, -1, 65536, NaN, 9002.5, "9002", null]) {
    assert.strictEqual(bridge.isValidPort(bad), false, `port ${String(bad)}`);
  }
  for (const good of [1, 9002, 65535]) {
    assert.strictEqual(bridge.isValidPort(good), true, `port ${good}`);
  }
  for (const good of ["127.0.0.1", " 127.0.0.1 ", "LOCALHOST", "localhost", "::1", "[::1]"]) {
    assert.strictEqual(bridge.isLoopbackHost(good), true, `host ${good}`);
  }
  for (const bad of ["192.168.1.5", "example.com", "", "127.0.0.1.evil.com", null, 42]) {
    assert.strictEqual(bridge.isLoopbackHost(bad), false, `host ${String(bad)}`);
  }
});

test("sendCommand over real TCP: action mapping, auth token, boundaries", async () => {
  const { server, port, received } = await startTcpServer((req) => ({
    id: req.id,
    ok: req.command && req.command.SetTool === "Pen",
    message: "ok",
  }));
  try {
    const ok = await bridge.sendAction("com.capdesis.capink.pen", {
      port,
      authToken: "s3cret",
    });
    assert.strictEqual(ok.ok, true);
    assert.deepStrictEqual(received[0].command, { SetTool: "Pen" });
    assert.strictEqual(received[0].auth_token, "s3cret");

    const refused = await bridge.sendCommand("Undo", { host: "192.0.2.1", port });
    assert.strictEqual(refused.ok, false);
    assert.match(refused.message, /non-loopback/);
    assert.strictEqual(received.length, 1, "non-loopback must not open a socket");

    for (const badPort of [0, -1, 65536, NaN, "abc"]) {
      const res = await bridge.sendCommand("Undo", { port: badPort });
      assert.strictEqual(res.ok, false, `port ${String(badPort)}`);
      assert.match(res.message, /invalid TCP port/);
    }
    assert.strictEqual(received.length, 1, "invalid ports must not open a socket");
  } finally {
    server.close();
  }
});

test("sendCommand: malformed JSON reply and mid-request disconnect", async () => {
  const junk = net.createServer((socket) => {
    socket.on("data", () => socket.end("not-json\n"));
    socket.on("error", () => {});
  });
  await new Promise((r) => junk.listen(0, "127.0.0.1", r));
  const dropper = net.createServer((socket) => {
    socket.on("data", () => socket.destroy());
    socket.on("error", () => {});
  });
  await new Promise((r) => dropper.listen(0, "127.0.0.1", r));
  try {
    const bad = await bridge.sendCommand("Undo", { port: junk.address().port });
    assert.strictEqual(bad.ok, false);
    assert.match(bad.message, /invalid JSON/);

    const dropped = await bridge.sendCommand("Undo", { port: dropper.address().port });
    assert.strictEqual(dropped.ok, false);
    assert.ok(dropped.message.length > 0);
  } finally {
    junk.close();
    dropper.close();
  }
});

test("keyDown dispatch over fake Stream Deck socket to real TCP", async () => {
  const { server, port, received } = await startTcpServer((req, socket) => {
    if (req.command === "DropMe") {
      socket.destroy();
      return null;
    }
    return { id: req.id, ok: req.command !== "Undo", message: "done" };
  });
  const { sockets, createSocket } = fakePluginSocketFactory();
  const handle = bridge.startStreamDeckPlugin(
    ["-port", "28196", "-pluginUUID", "uuid-9", "-registerEvent", "registerPlugin"],
    { createSocket, setTimeoutFn: noReconnectTimer }
  );
  try {
    assert.ok(handle);
    const ws = sockets[0];
    ws.onopen();
    assert.deepStrictEqual(ws.sent[0], { event: "registerPlugin", uuid: "uuid-9" });

    // Malformed JSON from Stream Deck is ignored, never thrown.
    ws.onmessage({ data: "{not-json" });
    // Unknown action UUID never reaches TCP.
    await ws.onmessage({
      data: JSON.stringify({ event: "keyDown", action: "com.unknown.nope", context: "c-x" }),
    });
    assert.strictEqual(received.length, 0);

    // Happy path: keyDown pen with per-key port/token reaches the TCP server.
    await ws.onmessage({
      data: JSON.stringify({
        event: "keyDown",
        action: "com.capdesis.capink.pen",
        context: "ctx-1",
        payload: { settings: { port, authToken: "tok-1" } },
      }),
    });
    assert.strictEqual(received.length, 1);
    assert.deepStrictEqual(received[0].command, { SetTool: "Pen" });
    assert.strictEqual(received[0].auth_token, "tok-1");
    assert.strictEqual(ws.sent.some((m) => m.event === "showAlert"), false);

    // Server-side failure surfaces showAlert with the keyDown context.
    await ws.onmessage({
      data: JSON.stringify({
        event: "keyDown",
        action: "undo",
        context: "ctx-2",
        payload: { settings: { port } },
      }),
    });
    const alert = ws.sent.find((m) => m.event === "showAlert");
    assert.deepStrictEqual(alert, { event: "showAlert", context: "ctx-2" });

    // An out-of-range port in per-key settings fails closed (no fallback to the
    // default 9002): no server receives the request and the key still alerts.
    await ws.onmessage({
      data: JSON.stringify({
        event: "keyDown",
        action: "pen",
        context: "ctx-3",
        payload: { settings: { port: 65536 } },
      }),
    });
    assert.strictEqual(received.length, 2, "boundary port must not reach the test server");
    assert.ok(ws.sent.some((m) => m.event === "showAlert" && m.context === "ctx-3"));

    // Unexpected disconnect while the command is in flight alerts, no crash.
    const dropper = net.createServer((socket) => {
      socket.on("data", () => socket.destroy());
      socket.on("error", () => {});
    });
    await new Promise((r) => dropper.listen(0, "127.0.0.1", r));
    try {
      await ws.onmessage({
        data: JSON.stringify({
          event: "keyDown",
          action: "pen",
          context: "ctx-4",
          payload: { settings: { port: dropper.address().port } },
        }),
      });
      assert.ok(ws.sent.some((m) => m.event === "showAlert" && m.context === "ctx-4"));
    } finally {
      dropper.close();
    }
  } finally {
    handle.stop();
    server.close();
  }
});

test("RFC 6455 localhost fallback client still launches (moved from ci.yml inline)", async () => {
  const server = http.createServer();
  let upgradedSocket = null;
  server.on("upgrade", (req, socket) => {
    upgradedSocket = socket;
    const key = req.headers["sec-websocket-key"];
    const accept = crypto
      .createHash("sha1")
      .update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11")
      .digest("base64");
    socket.write(
      "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
        `Sec-WebSocket-Accept: ${accept}\r\n\r\n`
    );
    const msg = Buffer.from(
      JSON.stringify({ event: "keyDown", action: "com.capdesis.capink.pen", context: "ctx1" }),
      "utf8"
    );
    socket.write(Buffer.concat([Buffer.from([0x81, msg.length]), msg]));
    socket.on("error", () => {});
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const prevWs = globalThis.WebSocket;
  globalThis.WebSocket = undefined;
  let handle = null;
  try {
    handle = bridge.startStreamDeckPlugin([
      "-port",
      String(server.address().port),
      "-pluginUUID",
      "u1",
      "-registerEvent",
      "reg",
    ]);
    assert.ok(handle, "expected fallback localhost WebSocket client");
    await new Promise((r) => setTimeout(r, 350));
  } finally {
    globalThis.WebSocket = prevWs;
    // Destroy both ends explicitly: the upgraded socket keeps the event
    // loop alive (the old ci.yml inline script used process.exit here).
    if (handle && handle.socket && handle.socket._socket) handle.socket._socket.destroy();
    if (handle) handle.close();
    if (upgradedSocket) upgradedSocket.destroy();
    if (server.closeAllConnections) server.closeAllConnections();
    server.close();
  }
});
