"use strict";
// #211: Property Inspector (pi.js) coverage — port/host validation, corrupt
// settings on load, and setGlobalSettings emission. pi.js is a browser IIFE,
// so it runs in a vm context with minimal document/window/WebSocket stubs.
const assert = require("assert");
const fs = require("fs");
const path = require("path");
const vm = require("vm");
const { test } = require("node:test");

const PI_SRC = fs.readFileSync(
  path.join(__dirname, "com.capdesis.capink.sdPlugin", "pi.js"),
  "utf8"
);

function loadPi() {
  const listeners = {};
  const inputs = {};
  for (const id of ["capink-host", "capink-port", "capink-token"]) {
    inputs[id] = {
      value: "",
      addEventListener(type, fn) {
        (listeners[id] ||= {})[type] = fn;
      },
    };
  }
  const sockets = [];
  class FakeWebSocket {
    constructor(url) {
      this.url = url;
      this.sent = [];
      this.readyState = 1; // OPEN
      sockets.push(this);
    }
    send(data) {
      this.sent.push(JSON.parse(data));
    }
  }
  FakeWebSocket.OPEN = 1;
  const window = {};
  const sandbox = {
    window,
    document: { getElementById: (id) => inputs[id] || null },
    WebSocket: FakeWebSocket,
    setTimeout,
    clearTimeout,
    JSON,
    Number,
    String,
  };
  vm.createContext(sandbox);
  vm.runInContext(PI_SRC, sandbox);
  return { inputs, listeners, sockets, window };
}

function connect(pi, port = "28196") {
  pi.window.connectElgatoStreamDeckSocket(port, "uuid-pi", "registerPlugin");
  const ws = pi.sockets[pi.sockets.length - 1];
  assert.ok(ws, "expected a WebSocket to be constructed");
  ws.onopen();
  return ws;
}

test("invalid Stream Deck socket ports never open a WebSocket", () => {
  for (const bad of ["0", "-1", "65536", "abc", "", "NaN", "90.2"]) {
    const pi = loadPi();
    pi.window.connectElgatoStreamDeckSocket(bad, "uuid-pi", "registerPlugin");
    assert.strictEqual(pi.sockets.length, 0, `port ${JSON.stringify(bad)}`);
  }
  const pi = loadPi();
  pi.window.connectElgatoStreamDeckSocket("28196", "", "registerPlugin");
  assert.strictEqual(pi.sockets.length, 0, "missing UUID must not connect");
});

test("connect registers and requests global settings", () => {
  const pi = loadPi();
  const ws = connect(pi);
  assert.strictEqual(ws.url, "ws://127.0.0.1:28196");
  assert.deepStrictEqual(ws.sent[0], { event: "registerPlugin", uuid: "uuid-pi" });
  assert.deepStrictEqual(ws.sent[1], { event: "getGlobalSettings", context: "uuid-pi" });
});

test("didReceiveGlobalSettings applies valid settings and defaults corrupt ones", () => {
  const pi = loadPi();
  const ws = connect(pi);

  ws.onmessage({
    data: JSON.stringify({
      event: "didReceiveGlobalSettings",
      payload: { settings: { host: " localhost ", port: 9500, authToken: "tok" } },
    }),
  });
  assert.strictEqual(pi.inputs["capink-host"].value, " localhost ");
  assert.strictEqual(pi.inputs["capink-port"].value, "9500");
  assert.strictEqual(pi.inputs["capink-token"].value, "tok");

  for (const badPort of [0, -1, 65536, "9500", NaN, null]) {
    ws.onmessage({
      data: JSON.stringify({
        event: "didReceiveGlobalSettings",
        payload: { settings: { host: "", port: badPort, authToken: 42 } },
      }),
    });
    assert.strictEqual(pi.inputs["capink-host"].value, "127.0.0.1", `port ${String(badPort)}`);
    assert.strictEqual(pi.inputs["capink-port"].value, "9002", `port ${String(badPort)}`);
    assert.strictEqual(pi.inputs["capink-token"].value, "", `port ${String(badPort)}`);
  }

  // Malformed frames and missing payload are ignored without throwing.
  ws.onmessage({ data: "{broken-json" });
  ws.onmessage({ data: JSON.stringify({ event: "didReceiveGlobalSettings" }) });
  ws.onmessage({ data: "" });
  assert.strictEqual(pi.inputs["capink-port"].value, "9002");
});

test("change saves sanitized setGlobalSettings; boundary ports fall back to 9002", () => {
  const pi = loadPi();
  const ws = connect(pi);
  const save = pi.listeners["capink-port"].change;

  pi.inputs["capink-host"].value = "  ";
  pi.inputs["capink-port"].value = "65536";
  pi.inputs["capink-token"].value = "tok-9";
  save();
  let msg = ws.sent[ws.sent.length - 1];
  assert.deepStrictEqual(msg, {
    event: "setGlobalSettings",
    context: "uuid-pi",
    payload: { host: "127.0.0.1", port: 9002, authToken: "tok-9" },
  });

  for (const badPort of ["0", "-1", "abc", "", "NaN"]) {
    pi.inputs["capink-port"].value = badPort;
    save();
    msg = ws.sent[ws.sent.length - 1];
    assert.strictEqual(msg.payload.port, 9002, `port ${JSON.stringify(badPort)}`);
  }

  pi.inputs["capink-host"].value = " localhost ";
  pi.inputs["capink-port"].value = "12345";
  save();
  msg = ws.sent[ws.sent.length - 1];
  assert.deepStrictEqual(msg.payload, { host: "localhost", port: 12345, authToken: "tok-9" });
});

test("input events debounce-save once after 180ms", async () => {
  const pi = loadPi();
  const ws = connect(pi);
  const before = ws.sent.length;
  pi.listeners["capink-token"].input();
  pi.listeners["capink-token"].input();
  assert.strictEqual(ws.sent.length, before, "no immediate send");
  await new Promise((r) => setTimeout(r, 300));
  assert.strictEqual(ws.sent.length, before + 1);
  assert.strictEqual(ws.sent[before].event, "setGlobalSettings");
});
