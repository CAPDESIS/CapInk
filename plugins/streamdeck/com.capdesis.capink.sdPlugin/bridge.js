const net = require("net");

function sendCommand(command) {
  const client = net.createConnection({ host: "127.0.0.1", port: 47890 }, () => {
    const payload = JSON.stringify({ id: Date.now(), command }) + "\n";
    client.write(payload);
    client.end();
  });
  client.on("error", () => {});
}

module.exports = { sendCommand };
