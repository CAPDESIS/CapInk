/* CapInk Stream Deck SDK v2 Property Inspector */
(function () {
  "use strict";

  let websocket = null;
  let pluginUuid = "";
  let saveTimer = null;

  const hostInput = document.getElementById("capink-host");
  const portInput = document.getElementById("capink-port");
  const tokenInput = document.getElementById("capink-token");

  function saveGlobalSettings() {
    if (!websocket || websocket.readyState !== WebSocket.OPEN || !pluginUuid) {
      return;
    }
    const host = (hostInput.value || "127.0.0.1").trim() || "127.0.0.1";
    const portRaw = String(portInput.value || "").trim();
    const parsedPort = /^\d+$/.test(portRaw) ? Number.parseInt(portRaw, 10) : NaN;
    const port = Number.isInteger(parsedPort) && parsedPort >= 1 && parsedPort <= 65535 ? parsedPort : 9002;
    const authToken = tokenInput.value || "";

    websocket.send(
      JSON.stringify({
        event: "setGlobalSettings",
        context: pluginUuid,
        payload: { host, port, authToken },
      })
    );
  }

  function scheduleSave() {
    if (saveTimer !== null) {
      clearTimeout(saveTimer);
    }
    saveTimer = setTimeout(() => {
      saveTimer = null;
      saveGlobalSettings();
    }, 180);
  }

  function applySettings(payload) {
    const cfg = payload && typeof payload === "object" ? payload : {};
    hostInput.value = typeof cfg.host === "string" && cfg.host.trim() ? cfg.host : "127.0.0.1";
    portInput.value =
      Number.isInteger(cfg.port) && cfg.port >= 1 && cfg.port <= 65535 ? String(cfg.port) : "9002";
    tokenInput.value = typeof cfg.authToken === "string" ? cfg.authToken : "";
  }

  window.connectElgatoStreamDeckSocket = function (inPort, inUUID, inRegisterEvent) {
    const portRaw = String(inPort || "").trim();
    const parsedInPort = /^\d+$/.test(portRaw) ? Number.parseInt(portRaw, 10) : NaN;
    if (!Number.isInteger(parsedInPort) || parsedInPort < 1 || parsedInPort > 65535 || !inUUID || !inRegisterEvent) {
      return;
    }
    pluginUuid = inUUID;
    websocket = new WebSocket("ws://127.0.0.1:" + parsedInPort);
    websocket.onopen = function () {
      websocket.send(JSON.stringify({ event: inRegisterEvent, uuid: inUUID }));
      websocket.send(JSON.stringify({ event: "getGlobalSettings", context: inUUID }));
    };
    websocket.onmessage = function (evt) {
      try {
        const msg = JSON.parse(String(evt.data || "{}"));
        if (msg.event === "didReceiveGlobalSettings" && msg.payload) {
          applySettings(msg.payload.settings);
        }
      } catch (_err) {
        /* ignore malformed Stream Deck frames */
      }
    };
  };

  for (const el of [hostInput, portInput, tokenInput]) {
    if (el) {
      el.addEventListener("change", saveGlobalSettings);
      el.addEventListener("input", scheduleSave);
    }
  }
})();
