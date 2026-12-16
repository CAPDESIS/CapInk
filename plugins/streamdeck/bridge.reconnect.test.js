"use strict";
// Regression test: the Stream Deck bridge must reconnect and re-register after the WebSocket drops.
const assert = require("assert");
const bridge = require("./com.capdesis.capink.sdPlugin/bridge.js");

assert.strictEqual(bridge.reconnectDelayMs(0), 500);
assert.strictEqual(bridge.reconnectDelayMs(1), 1000);
assert.strictEqual(bridge.reconnectDelayMs(3), 4000);
assert.strictEqual(bridge.reconnectDelayMs(50), 30000);

const sockets = [];
const pending = [];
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
const setTimeoutFn = (fn, ms) => {
  pending.push({ fn, ms });
  return {};
};

const handle = bridge.startStreamDeckPlugin(
  ["-port", "28196", "-pluginUUID", "uuid-1", "-registerEvent", "registerPlugin"],
  { createSocket, setTimeoutFn }
);
assert.ok(handle, "plugin should start");
assert.strictEqual(sockets.length, 1);
sockets[0].onopen();
assert.deepStrictEqual(sockets[0].sent[0], { event: "registerPlugin", uuid: "uuid-1" });

// Connection drops: exactly one reconnect is scheduled even if both error and close fire.
sockets[0].onerror(new Error("boom"));
sockets[0].onclose();
assert.strictEqual(pending.length, 1, "one reconnect timer");
assert.strictEqual(pending[0].ms, 500);

pending.shift().fn();
assert.strictEqual(sockets.length, 2, "a new socket is opened");
sockets[1].onopen();
assert.deepStrictEqual(sockets[1].sent[0], { event: "registerPlugin", uuid: "uuid-1" });
assert.deepStrictEqual(sockets[1].sent[1], { event: "getGlobalSettings", context: "uuid-1" });

// A failed reconnect backs off further; a successful open resets the backoff.
sockets[1].onclose();
assert.strictEqual(pending[0].ms, 500, "attempt counter reset after a successful open");
pending.shift().fn();
sockets[2].onclose();
assert.strictEqual(pending[0].ms, 1000, "second consecutive failure doubles the delay");

// stop() prevents any further reconnect.
handle.stop();
pending.shift().fn();
assert.strictEqual(sockets.length, 3, "no socket is opened after stop()");
console.log("Verified Stream Deck bridge reconnect + re-register.");
