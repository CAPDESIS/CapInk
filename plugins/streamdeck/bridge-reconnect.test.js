"use strict";
// #182: scheduleReconnect() must NOT call handle.unref(), or Node exits before
// the backoff timer fires on transient Stream Deck WebSocket disconnects.
const assert = require("assert");
const { test } = require("node:test");
const path = require("path");
const { spawnSync } = require("child_process");

const BRIDGE_PATH = path.join(
  __dirname,
  "com.capdesis.capink.sdPlugin",
  "bridge.js"
);
const { startStreamDeckPlugin } = require(BRIDGE_PATH);

test("scheduleReconnect keeps the timer referenced so Node stays alive to reconnect (#182)", () => {
  const sockets = [];
  const timers = [];
  let unrefCalls = 0;
  let clearedCalls = 0;

  const plugin = startStreamDeckPlugin(
    ["-port", "28196", "-pluginUUID", "uuid-182", "-registerEvent", "registerPlugin", "-info", "{}"],
    {
      createSocket: () => {
        const ws = {
          readyState: 1,
          sent: [],
          send(data) {
            this.sent.push(data);
          },
          close() {
            if (typeof this.onclose === "function") this.onclose();
          },
        };
        sockets.push(ws);
        return ws;
      },
      setTimeoutFn: (fn, delay) => {
        const handle = {
          fn,
          delay,
          unref() {
            unrefCalls += 1;
          },
        };
        timers.push(handle);
        return handle;
      },
      clearTimeoutFn: () => {
        clearedCalls += 1;
      },
    }
  );

  assert.strictEqual(sockets.length, 1);
  sockets[0].onclose();
  assert.strictEqual(timers.length, 1);
  assert.strictEqual(unrefCalls, 0, "reconnect timer must not be unref'd");

  // Explicit stop cancels any pending reconnect and prevents a new socket.
  plugin.stop();
  assert.strictEqual(clearedCalls, 1, "stop() must clear pending reconnect timer");
  timers[0].fn();
  assert.strictEqual(sockets.length, 1);
});

test("node process does not exit before reconnect timer fires on disconnect (#182)", () => {
  const script = `
    const { startStreamDeckPlugin } = require(${JSON.stringify(BRIDGE_PATH)});
    let count = 0;
    const plugin = startStreamDeckPlugin(
      ["-port", "28196", "-pluginUUID", "uuid-182", "-registerEvent", "registerPlugin", "-info", "{}"],
      {
        createSocket: () => {
          count += 1;
          const ws = { readyState: 1, send() {}, close() {} };
          if (count === 1) {
            setImmediate(() => ws.onclose && ws.onclose());
          } else {
            console.log("RECONNECTED:" + count);
            plugin.stop();
          }
          return ws;
        },
      }
    );
  `;
  const res = spawnSync(process.execPath, ["-e", script], {
    encoding: "utf8",
    timeout: 5000,
  });
  assert.strictEqual(res.status, 0, res.stderr);
  assert.ok(
    res.stdout.includes("RECONNECTED:2"),
    `expected RECONNECTED:2 in stdout, got ${JSON.stringify(res.stdout)}`
  );
});
