// Computes WCAG 2.1 AA contrast for KeyCast web replica color tokens.
// Dependency-free; run with `node check-contrast.mjs` (also runs as npm postbuild).
import assert from "node:assert/strict";
import {
  KEYCAST_REPEAT_BADGE_BG,
  KEYCAST_REPEAT_BADGE_FG,
  KEYCAST_REPEAT_BADGE_CLASS,
  KEYCAST_REPEAT_BADGE_CONTRAST_CLASS,
} from "./src/scripts/keycastBadge.mjs";

function parseHex(hex) {
  const match = /^#([0-9a-f]{6})$/i.exec(hex);
  assert.ok(match, `invalid hex color: ${hex}`);
  const value = Number.parseInt(match[1], 16);
  return [(value >> 16) & 0xff, (value >> 8) & 0xff, value & 0xff];
}

function linearChannel(channel) {
  const srgb = channel / 255;
  return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
}

function relativeLuminance([r, g, b]) {
  return 0.2126 * linearChannel(r) + 0.7152 * linearChannel(g) + 0.0722 * linearChannel(b);
}

function contrastRatio(fg, bg) {
  const fgLum = relativeLuminance(fg);
  const bgLum = relativeLuminance(bg);
  return (Math.max(fgLum, bgLum) + 0.05) / (Math.min(fgLum, bgLum) + 0.05);
}

function bgHexFromClass(className) {
  const arbitrary = /\bbg-\[(#[0-9a-f]{6})\]/i.exec(className);
  if (arbitrary) return arbitrary[1];
  const named = /\bbg-(white|black)\b/.exec(className);
  assert.ok(named, `missing background color class (hex or white/black) in: ${className}`);
  return named[1] === "white" ? "#FFFFFF" : "#000000";
}

function fgHexFromClass(className) {
  const match = /\btext-(white|black)\b/.exec(className);
  assert.ok(match, `missing foreground color class (white/black) in: ${className}`);
  return match[1] === "white" ? "#FFFFFF" : "#000000";
}

const badgeBg = bgHexFromClass(KEYCAST_REPEAT_BADGE_CLASS);
const badgeFg = fgHexFromClass(KEYCAST_REPEAT_BADGE_CLASS);
assert.equal(
  badgeBg.toUpperCase(),
  KEYCAST_REPEAT_BADGE_BG.toUpperCase(),
  "repeat badge class background must stay in sync with KEYCAST_REPEAT_BADGE_BG",
);
assert.equal(
  badgeFg.toUpperCase(),
  KEYCAST_REPEAT_BADGE_FG.toUpperCase(),
  "repeat badge class foreground must stay in sync with KEYCAST_REPEAT_BADGE_FG",
);
const badgeRatio = contrastRatio(parseHex(badgeFg), parseHex(badgeBg));
assert.ok(
  badgeRatio >= 4.5,
  `KeyCast repeat badge ${badgeFg} on ${badgeBg} contrast ${badgeRatio.toFixed(2)} < 4.5`,
);

const contrastBg = bgHexFromClass(KEYCAST_REPEAT_BADGE_CONTRAST_CLASS);
const contrastFg = fgHexFromClass(KEYCAST_REPEAT_BADGE_CONTRAST_CLASS);
const contrastRatioValue = contrastRatio(parseHex(contrastFg), parseHex(contrastBg));
assert.ok(
  contrastRatioValue >= 4.5,
  `High-contrast repeat badge ${contrastFg} on ${contrastBg} contrast ${contrastRatioValue.toFixed(2)} < 4.5`,
);

console.log(
  `check-contrast: repeat badge ${badgeFg} on ${badgeBg} = ${badgeRatio.toFixed(2)}:1; ` +
    `contrast badge ${contrastFg} on ${contrastBg} = ${contrastRatioValue.toFixed(2)}:1 (WCAG AA >= 4.5:1) OK`,
);
