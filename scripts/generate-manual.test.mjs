import assert from "node:assert/strict";
import test from "node:test";

import {
  buildMarkdown,
  buildPdfBytes,
  validateManualMarkdown,
  validatePdfBuffer,
} from "./generate-manual.mjs";

test("generated manual documents embedded release key and valid end-user commands", () => {
  const md = buildMarkdown();
  assert.doesNotThrow(() => validateManualMarkdown(md));
  assert.match(
    md,
    /capink --activate <TOKEN_CAPINK1> \[--email tu@correo\.com\]\./,
  );
  assert.match(
    md,
    /capink --account-status --json \(nunca imprime el token completo\)\./,
  );
  assert.match(
    md,
    /capink --verify-update-manifest manifest\.json \[--artifact paquete\.zip\]\./,
  );
  assert.match(md, /clave pública Ed25519 embebida en el binario al compilar/);
  assert.match(md, /--pubkey-hex[^.]*solo se aceptan en builds debug/);
  assert.doesNotMatch(md, /capink --(?:activate|account-status|verify-update-manifest)[^\n]*--pubkey-hex/);

  const { buffer, pageCount } = buildPdfBytes();
  assert.doesNotThrow(() => validatePdfBuffer(buffer));
  assert.ok(pageCount >= 4);
  assert.ok(buffer.toString("latin1").includes("embebida"));
});

test("guard rejects mutation that reintroduces --pubkey-hex in --activate command", () => {
  const original = buildMarkdown();
  const mutated = original.replace(
    "capink --activate <TOKEN_CAPINK1> [--email tu@correo.com]",
    "capink --activate <TOKEN_CAPINK1> --pubkey-hex <CLAVE_PUBLICA_64HEX> [--email tu@correo.com]",
  );
  assert.notEqual(mutated, original);
  assert.throws(() => validateManualMarkdown(mutated), /must not pass --pubkey-hex/);
});

test("guard rejects mutation that reintroduces --pubkey-hex in --verify-update-manifest command", () => {
  const original = buildMarkdown();
  const mutated = original.replace(
    "capink --verify-update-manifest manifest.json [--artifact paquete.zip]",
    "capink --verify-update-manifest manifest.json --pubkey-hex <CLAVE_64HEX> --artifact paquete.zip",
  );
  assert.notEqual(mutated, original);
  assert.throws(() => validateManualMarkdown(mutated), /must not pass --pubkey-hex/);
});

test("guard rejects mutation that drops embedded-key/debug-only explanation", () => {
  const original = buildMarkdown();
  const mutated = original
    .replace(/Clave pública de verificación:[^\n]+\n/, "")
    .replace(/--pubkey-hex/g, "--removed-flag");
  assert.notEqual(mutated, original);
  assert.throws(() => validateManualMarkdown(mutated));
});
