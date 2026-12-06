#!/usr/bin/env node
/**
 * CapInk Flagship Icon & Binary Asset Generator (Zero external dependencies)
 *
 * Uses exact 4x4 supersampled SDF rasterization + Node.js zlib.deflateSync to
 * produce crisp anti-aliased PNG, Windows multi-frame ICO, Apple ICNS, master SVG,
 * Stream Deck SDK v2 icons, and web/site favicon + OG artwork.
 */
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");
const ASSETS_ICONS = path.join(ROOT, "assets", "icons");
const STREAMDECK_ICONS = path.join(
  ROOT,
  "plugins",
  "streamdeck",
  "com.capdesis.capink.sdPlugin",
  "icons"
);
const WEB_PUBLIC = path.join(ROOT, "web", "site", "public");

fs.mkdirSync(ASSETS_ICONS, { recursive: true });
fs.mkdirSync(STREAMDECK_ICONS, { recursive: true });
fs.mkdirSync(WEB_PUBLIC, { recursive: true });

// ---------------------------------------------------------------------------
// Minimal PNG / ICO / ICNS Encoders (CRC32 + IHDR/IDAT/IEND)
// ---------------------------------------------------------------------------
const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    t[n] = c >>> 0;
  }
  return t;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const out = Buffer.alloc(12 + data.length);
  out.writeUInt32BE(data.length, 0);
  out.write(type, 4, 4, "ascii");
  data.copy(out, 8);
  const crc = crc32(out.subarray(4, 8 + data.length));
  out.writeUInt32BE(crc, 8 + data.length);
  return out;
}

function encodePng(width, height, rgba) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    const dstRow = y * (stride + 1);
    raw[dstRow] = 0; // None filter
    rgba.copy(raw, dstRow + 1, y * stride, (y + 1) * stride);
  }
  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", idat),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);
}

function buildIco(frames) {
  // frames: [{ size, png }]
  const count = frames.length;
  const header = Buffer.alloc(6 + count * 16);
  header.writeUInt16LE(0, 0); // reserved
  header.writeUInt16LE(1, 2); // type 1 = ICO
  header.writeUInt16LE(count, 4);
  let offset = header.length;
  const parts = [header];
  for (let i = 0; i < count; i++) {
    const { size, png } = frames[i];
    const off = 6 + i * 16;
    header[off] = size >= 256 ? 0 : size;
    header[off + 1] = size >= 256 ? 0 : size;
    header[off + 2] = 0;
    header[off + 3] = 0;
    header.writeUInt16LE(1, off + 4);
    header.writeUInt16LE(32, off + 6);
    header.writeUInt32LE(png.length, off + 8);
    header.writeUInt32LE(offset, off + 12);
    offset += png.length;
    parts.push(png);
  }
  return Buffer.concat(parts);
}

function buildIcns(entries) {
  // entries: [{ type: 'ic07'|'ic08'|'ic09'|'ic10', png }]
  const chunks = [];
  let totalLen = 8;
  for (const { type, png } of entries) {
    const c = Buffer.alloc(8 + png.length);
    c.write(type, 0, 4, "ascii");
    c.writeUInt32BE(8 + png.length, 4);
    png.copy(c, 8);
    totalLen += c.length;
    chunks.push(c);
  }
  const head = Buffer.alloc(8);
  head.write("icns", 0, 4, "ascii");
  head.writeUInt32BE(totalLen, 4);
  return Buffer.concat([head, ...chunks]);
}

// ---------------------------------------------------------------------------
// SDF Geometry & Color Utilities
// ---------------------------------------------------------------------------
const clamp01 = (v) => (v < 0 ? 0 : v > 1 ? 1 : v);
const lerp = (a, b, t) => a + (b - a) * t;
const smoothstep = (e0, e1, x) => {
  const t = clamp01((x - e0) / (e1 - e0));
  return t * t * (3 - 2 * t);
};

function lerpRgb(c1, c2, t) {
  const k = clamp01(t);
  return [
    lerp(c1[0], c2[0], k),
    lerp(c1[1], c2[1], k),
    lerp(c1[2], c2[2], k),
  ];
}

function overPremul(dst, r, g, b, a) {
  const inv = 1 - a;
  dst[0] = r * a + dst[0] * inv;
  dst[1] = g * a + dst[1] * inv;
  dst[2] = b * a + dst[2] * inv;
  dst[3] = a + dst[3] * inv;
}

function sdRoundRect(px, py, cx, cy, hx, hy, rad) {
  const qx = Math.abs(px - cx) - (hx - rad);
  const qy = Math.abs(py - cy) - (hy - rad);
  const ox = Math.max(qx, 0);
  const oy = Math.max(qy, 0);
  return Math.hypot(ox, oy) + Math.min(Math.max(qx, qy), 0) - rad;
}

function sdSegment(px, py, ax, ay, bx, by) {
  const pax = px - ax;
  const pay = py - ay;
  const bax = bx - ax;
  const bay = by - ay;
  const denom = bax * bax + bay * bay || 1e-9;
  const h = clamp01((pax * bax + pay * bay) / denom);
  return {
    dist: Math.hypot(pax - bax * h, pay - bay * h),
    t: h,
  };
}

function sdPolygon(px, py, pts) {
  let d = Infinity;
  let inside = false;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const [xi, yi] = pts[i];
    const [xj, yj] = pts[j];
    const { dist } = sdSegment(px, py, xj, yj, xi, yi);
    if (dist < d) d = dist;
    if (yi > py !== yj > py) {
      const xint = ((xj - xi) * (py - yi)) / (yj - yi) + xi;
      if (px < xint) inside = !inside;
    }
  }
  return inside ? -d : d;
}

function sdCubicSamples(ax, ay, c1x, c1y, c2x, c2y, bx, by, steps = 48) {
  const pts = [];
  for (let i = 0; i <= steps; i++) {
    const t = i / steps;
    const mt = 1 - t;
    const x =
      mt * mt * mt * ax +
      3 * mt * mt * t * c1x +
      3 * mt * t * t * c2x +
      t * t * t * bx;
    const y =
      mt * mt * mt * ay +
      3 * mt * mt * t * c1y +
      3 * mt * t * t * c2y +
      t * t * t * by;
    pts.push([x, y, t]);
  }
  return pts;
}

const INK_WAVE_PTS = sdCubicSamples(0.18, 0.78, 0.31, 0.87, 0.44, 0.68, 0.62, 0.76, 56);
const SECONDARY_SWOOSH_PTS = sdCubicSamples(0.62, 0.76, 0.72, 0.81, 0.81, 0.72, 0.84, 0.63, 40);

const FULL_INK_WAVE_PTS = [
  ...INK_WAVE_PTS.slice(0, -1).map(([x, y, t]) => [x, y, t * 0.6]),
  ...SECONDARY_SWOOSH_PTS.map(([x, y, t]) => [x, y, 0.6 + t * 0.4]),
];

function sampleInkWave(px, py) {
  let minDist = Infinity;
  let bestT = 0;
  for (let i = 0; i < FULL_INK_WAVE_PTS.length - 1; i++) {
    const [ax, ay, ta] = FULL_INK_WAVE_PTS[i];
    const [bx, by, tb] = FULL_INK_WAVE_PTS[i + 1];
    const seg = sdSegment(px, py, ax, ay, bx, by);
    const t = lerp(ta, tb, seg.t);
    // Smooth swell in the middle, tapered tip and tail
    const r = t < 0.6 ? lerp(0.02, 0.034, t / 0.6) : lerp(0.034, 0.013, (t - 0.6) / 0.4);
    const d = seg.dist - r;
    if (d < minDist) {
      minDist = d;
      bestT = t;
    }
  }
  return { dist: minDist, t: bestT };
}

// Stylus body polygon (45 deg diagonal) + nib tip polygon
const STYLUS_BARREL = [
  [0.735, 0.165],
  [0.835, 0.265],
  [0.455, 0.645],
  [0.355, 0.545],
];
const STYLUS_TIP = [
  [0.355, 0.545],
  [0.455, 0.645],
  [0.295, 0.705],
];

// ---------------------------------------------------------------------------
// 4x4 Supersampled Canvas Renderer for Crisp Minimalist Artworks
// ---------------------------------------------------------------------------
function renderSupersampled(size, sampleFn) {
  const out = Buffer.alloc(size * size * 4);
  const sub = size <= 32 ? 4 : 3;
  const invSub = 1 / sub;
  const pxScale = 1 / size;
  const aa = 1.15 / size;
  const sampleCount = sub * sub;

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      let sr = 0;
      let sg = 0;
      let sb = 0;
      let sa = 0;
      for (let sy = 0; sy < sub; sy++) {
        for (let sx = 0; sx < sub; sx++) {
          const u = (x + (sx + 0.5) * invSub) * pxScale;
          const v = (y + (sy + 0.5) * invSub) * pxScale;
          const px = sampleFn(u, v, aa);
          sr += px[0] * px[3];
          sg += px[1] * px[3];
          sb += px[2] * px[3];
          sa += px[3];
        }
      }
      const avgA = sa / sampleCount;
      const idx = (y * size + x) * 4;
      if (avgA > 1e-4) {
        out[idx] = Math.min(255, Math.round((sr / sa) * 255));
        out[idx + 1] = Math.min(255, Math.round((sg / sa) * 255));
        out[idx + 2] = Math.min(255, Math.round((sb / sa) * 255));
        out[idx + 3] = Math.min(255, Math.round(avgA * 255));
      }
    }
  }
  return out;
}

function sampleCapInkSquircle(u, v, aa) {
  const px = [0, 0, 0, 0];
  const dCard = sdRoundRect(u, v, 0.5, 0.5, 0.445, 0.445, 0.215);
  const cardAlpha = 1 - smoothstep(-aa, aa, dCard);
  if (cardAlpha <= 0) return px;

  // Obsidian navy gradient backdrop (#0B1120 -> #15213B) + subtle top-left cobalt aura
  const gradT = clamp01(0.55 * u + 0.45 * v);
  let bg = lerpRgb([11 / 255, 17 / 255, 32 / 255], [20 / 255, 32 / 255, 58 / 255], gradT);
  const glow = Math.exp(-((u - 0.34) ** 2 + (v - 0.28) ** 2) * 5.2) * 0.28;
  bg = [
    bg[0] + glow * (79 / 255),
    bg[1] + glow * (145 / 255),
    bg[2] + glow * 1.0,
  ];
  overPremul(px, bg[0], bg[1], bg[2], cardAlpha);

  // Subtle crisp glass hairline border
  const borderMask = (1 - smoothstep(0, aa * 1.4, Math.abs(dCard + 0.008))) * cardAlpha;
  if (borderMask > 0) {
    const rim = lerpRgb([79 / 255, 124 / 255, 1.0], [148 / 255, 163 / 255, 184 / 255], v);
    overPremul(px, rim[0], rim[1], rim[2], borderMask * 0.48);
  }

  // Flowing emerald -> cyan -> cobalt ink curve beneath the stylus nib (single continuous stroke)
  const wave = sampleInkWave(u, v);
  const waveAlpha = (1 - smoothstep(-aa, aa, wave.dist)) * cardAlpha;
  if (waveAlpha > 0) {
    const col =
      wave.t < 0.55
        ? lerpRgb([16 / 255, 185 / 255, 129 / 255], [34 / 255, 211 / 255, 238 / 255], wave.t / 0.55)
        : lerpRgb([34 / 255, 211 / 255, 238 / 255], [79 / 255, 124 / 255, 1.0], (wave.t - 0.55) / 0.45);
    overPremul(px, col[0], col[1], col[2], waveAlpha);
  }

  // Stylus barrel (cobalt -> cyan metallic sheen)
  const dBarrel = sdPolygon(u, v, STYLUS_BARREL) - 0.018;
  const barrelAlpha = (1 - smoothstep(-aa, aa, dBarrel)) * cardAlpha;
  if (barrelAlpha > 0) {
    const bt = clamp01((0.78 - u + v - 0.22) * 0.9);
    const bodyCol = lerpRgb([79 / 255, 124 / 255, 1.0], [56 / 255, 189 / 255, 248 / 255], bt);
    overPremul(px, bodyCol[0], bodyCol[1], bodyCol[2], barrelAlpha);

    // Center ink flute highlight
    const flute = sdSegment(u, v, 0.72, 0.23, 0.44, 0.51);
    const fluteAlpha = (1 - smoothstep(0.012 - aa, 0.012 + aa, flute.dist)) * barrelAlpha;
    if (fluteAlpha > 0) {
      overPremul(px, 224 / 255, 242 / 255, 1.0, fluteAlpha * 0.55);
    }
  }

  // Crisp bright white-to-cyan collar ring dividing barrel and tip
  const collar = sdSegment(u, v, 0.365, 0.535, 0.465, 0.635);
  const collarAlpha = (1 - smoothstep(0.013 - aa, 0.013 + aa, collar.dist)) * cardAlpha;
  if (collarAlpha > 0) {
    overPremul(px, 248 / 255, 250 / 255, 252 / 255, collarAlpha);
  }

  // Precision stylus tip
  const dTip = sdPolygon(u, v, STYLUS_TIP) - 0.008;
  const tipAlpha = (1 - smoothstep(-aa, aa, dTip)) * cardAlpha;
  if (tipAlpha > 0) {
    const tipCol = lerpRgb([241 / 255, 245 / 255, 249 / 255], [34 / 255, 211 / 255, 238 / 255], smoothstep(0.29, 0.42, u));
    overPremul(px, tipCol[0], tipCol[1], tipCol[2], tipAlpha);
  }

  // Radiant droplet dot at nib contact point
  const dotD = Math.hypot(u - 0.278, v - 0.722) - 0.025;
  const dotAlpha = (1 - smoothstep(-aa, aa, dotD)) * cardAlpha;
  if (dotAlpha > 0) {
    overPremul(px, 16 / 255, 185 / 255, 129 / 255, dotAlpha);
  }

  return px;
}

// Stream Deck custom action icons (dark #0B1120 card + crisp minimalist glyph)
function sampleStreamDeckTile(u, v, aa, glyphFn) {
  const px = [0, 0, 0, 0];
  const dCard = sdRoundRect(u, v, 0.5, 0.5, 0.46, 0.46, 0.18);
  const cardAlpha = 1 - smoothstep(-aa, aa, dCard);
  if (cardAlpha <= 0) return px;
  const bg = lerpRgb([11 / 255, 17 / 255, 32 / 255], [17 / 255, 26 / 255, 46 / 255], v);
  overPremul(px, bg[0], bg[1], bg[2], cardAlpha);
  const border = (1 - smoothstep(0, aa * 1.4, Math.abs(dCard + 0.01))) * cardAlpha;
  if (border > 0) overPremul(px, 79 / 255, 124 / 255, 1.0, border * 0.4);
  glyphFn(px, u, v, aa, cardAlpha);
  return px;
}

function sdPolylineUniform(px, py, pts, r) {
  let minDist = Infinity;
  for (let i = 0; i < pts.length - 1; i++) {
    const [ax, ay] = pts[i];
    const [bx, by] = pts[i + 1];
    const d = sdSegment(px, py, ax, ay, bx, by).dist - r;
    if (d < minDist) minDist = d;
  }
  return minDist;
}

function glyphPen(px, u, v, aa, mask) {
  const dB = sdPolygon(u, v, STYLUS_BARREL) - 0.016;
  const dT = sdPolygon(u, v, STYLUS_TIP) - 0.008;
  const aB = (1 - smoothstep(-aa, aa, dB)) * mask;
  const aT = (1 - smoothstep(-aa, aa, dT)) * mask;
  if (aB > 0) overPremul(px, 79 / 255, 124 / 255, 1.0, aB);
  if (aT > 0) overPremul(px, 248 / 255, 250 / 255, 252 / 255, aT);
  const sw = sampleInkWave(u, v);
  const aS = (1 - smoothstep(-aa, aa, sw.dist)) * mask;
  if (aS > 0) overPremul(px, 16 / 255, 185 / 255, 129 / 255, aS);
}

function glyphClear(px, u, v, aa, mask) {
  // Minimalist diagonal X + outer clean ring
  const d1 = sdSegment(u, v, 0.31, 0.31, 0.69, 0.69).dist - 0.04;
  const d2 = sdSegment(u, v, 0.69, 0.31, 0.31, 0.69).dist - 0.04;
  const dRing = Math.abs(Math.hypot(u - 0.5, v - 0.5) - 0.32) - 0.024;
  const a = (1 - smoothstep(-aa, aa, Math.min(d1, d2))) * mask;
  const ar = (1 - smoothstep(-aa, aa, dRing)) * mask;
  if (ar > 0) overPremul(px, 244 / 255, 63 / 255, 94 / 255, ar * 0.55);
  if (a > 0) overPremul(px, 248 / 255, 250 / 255, 252 / 255, a);
}

function glyphStealth(px, u, v, aa, mask) {
  // Eye almond arc + pupil + diagonal stealth slash
  const arcPtsTop = sdCubicSamples(0.2, 0.5, 0.35, 0.3, 0.65, 0.3, 0.8, 0.5, 28);
  const arcPtsBot = sdCubicSamples(0.2, 0.5, 0.35, 0.7, 0.65, 0.7, 0.8, 0.5, 28);
  const dTop = sdPolylineUniform(u, v, arcPtsTop, 0.026);
  const dBot = sdPolylineUniform(u, v, arcPtsBot, 0.026);
  const dEye = Math.min(dTop, dBot);
  const aEye = (1 - smoothstep(-aa, aa, dEye)) * mask;
  if (aEye > 0) overPremul(px, 147 / 255, 180 / 255, 1.0, aEye);
  const dPupil = Math.hypot(u - 0.5, v - 0.5) - 0.075;
  const aP = (1 - smoothstep(-aa, aa, dPupil)) * mask;
  if (aP > 0) overPremul(px, 34 / 255, 211 / 255, 238 / 255, aP);
  const dSlash = sdSegment(u, v, 0.25, 0.75, 0.75, 0.25).dist - 0.028;
  const aSl = (1 - smoothstep(-aa, aa, dSlash)) * mask;
  if (aSl > 0) overPremul(px, 16 / 255, 185 / 255, 129 / 255, aSl);
}

function glyphBlackboard(px, u, v, aa, mask) {
  const outer = sdRoundRect(u, v, 0.5, 0.46, 0.3, 0.21, 0.055);
  const frameDist = Math.abs(outer) - 0.025;
  const aFill = (1 - smoothstep(-aa, aa, outer)) * mask;
  if (aFill > 0) overPremul(px, 18 / 255, 26 / 255, 42 / 255, aFill);
  const aFrame = (1 - smoothstep(-aa, aa, frameDist)) * mask;
  if (aFrame > 0) overPremul(px, 79 / 255, 124 / 255, 1.0, aFrame);
  // Subtle chalk line + stand leg
  const chalk = sdSegment(u, v, 0.32, 0.44, 0.58, 0.44).dist - 0.02;
  const aC = (1 - smoothstep(-aa, aa, chalk)) * mask;
  if (aC > 0) overPremul(px, 248 / 255, 250 / 255, 252 / 255, aC);
  const leg1 = sdSegment(u, v, 0.38, 0.67, 0.31, 0.81).dist - 0.022;
  const leg2 = sdSegment(u, v, 0.62, 0.67, 0.69, 0.81).dist - 0.022;
  const aL = (1 - smoothstep(-aa, aa, Math.min(leg1, leg2))) * mask;
  if (aL > 0) overPremul(px, 148 / 255, 163 / 255, 184 / 255, aL);
}

// ---------------------------------------------------------------------------
// Master SVGs
// ---------------------------------------------------------------------------
const CAPINK_ICON_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" fill="none">
  <defs>
    <linearGradient id="capinkBg" x1="40" y1="36" x2="472" y2="476" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#0B1120"/>
      <stop offset="100%" stop-color="#14203A"/>
    </linearGradient>
    <radialGradient id="capinkGlow" cx="34%" cy="28%" r="60%">
      <stop offset="0%" stop-color="#4F7CFF" stop-opacity="0.34"/>
      <stop offset="100%" stop-color="#4F7CFF" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="capinkNib" x1="165" y1="345" x2="410" y2="105" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#38BDF8"/>
      <stop offset="100%" stop-color="#4F7CFF"/>
    </linearGradient>
    <linearGradient id="capinkWave" x1="92" y1="400" x2="430" y2="322" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#10B981"/>
      <stop offset="55%" stop-color="#22D3EE"/>
      <stop offset="100%" stop-color="#4F7CFF"/>
    </linearGradient>
  </defs>
  <rect x="28" y="28" width="456" height="456" rx="110" fill="url(#capinkBg)"/>
  <rect x="28" y="28" width="456" height="456" rx="110" fill="url(#capinkGlow)"/>
  <rect x="31" y="31" width="450" height="450" rx="107" stroke="#60A5FA" stroke-opacity="0.35" stroke-width="5"/>
  <path d="M92 399C159 445 225 348 317 389C369 415 415 369 430 323" stroke="url(#capinkWave)" stroke-width="26" stroke-linecap="round"/>
  <path d="M182 279L233 330L427 136C434 129 434 117 427 110L390 73C383 66 371 66 364 73L182 279Z" fill="url(#capinkNib)"/>
  <path d="M368 118L225 261" stroke="#E0F2FE" stroke-opacity="0.58" stroke-width="11" stroke-linecap="round"/>
  <path d="M182 279L233 330L151 361L182 279Z" fill="#E2E8F0"/>
  <path d="M187 274L238 325" stroke="#FFFFFF" stroke-width="12" stroke-linecap="round"/>
  <circle cx="142" cy="370" r="13" fill="#10B981"/>
</svg>
`;

const OG_PREVIEW_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 630" width="1200" height="630" fill="none">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1200" y2="630" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="#070B14"/>
      <stop offset="100%" stop-color="#0F172A"/>
    </linearGradient>
    <radialGradient id="glow" cx="24%" cy="22%" r="58%">
      <stop offset="0%" stop-color="#4F7CFF" stop-opacity="0.22"/>
      <stop offset="100%" stop-color="#4F7CFF" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="accent" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#10B981"/>
      <stop offset="50%" stop-color="#22D3EE"/>
      <stop offset="100%" stop-color="#4F7CFF"/>
    </linearGradient>
  </defs>
  <rect width="1200" height="630" fill="url(#bg)"/>
  <rect width="1200" height="630" fill="url(#glow)"/>
  <g opacity="0.14" stroke="#4F7CFF" stroke-width="1">
    <path d="M0 128H1200M0 256H1200M0 384H1200M0 512H1200"/>
    <path d="M256 0V630M512 0V630M768 0V630M1024 0V630"/>
  </g>
  <rect x="64" y="64" width="1072" height="502" rx="28" fill="#0B1120" fill-opacity="0.92" stroke="#60A5FA" stroke-opacity="0.22" stroke-width="2"/>
  <rect x="112" y="108" width="60" height="60" rx="16" fill="#0F172A" stroke="#4F7CFF" stroke-width="2.5"/>
  <path d="M123 155C132 162 142 148 156 154" stroke="#10B981" stroke-width="3.2" stroke-linecap="round"/>
  <path d="M132 141L153 120L159 126L138 147L129 150L132 141Z" fill="#4F7CFF" stroke="#38BDF8" stroke-width="1.6"/>
  <text x="192" y="149" fill="#F8FAFC" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="36" font-weight="800">CapInk</text>
  <rect x="332" y="122" width="144" height="32" rx="16" fill="#4F7CFF" fill-opacity="0.18" stroke="#4F7CFF" stroke-opacity="0.45"/>
  <text x="404" y="143" text-anchor="middle" fill="#93B4FF" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="15" font-weight="600">capink.pro</text>
  <text x="112" y="248" fill="#F8FAFC" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="54" font-weight="800">Annotate your screen at 120Hz.</text>
  <text x="112" y="314" fill="#93B4FF" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="54" font-weight="800">Zero WebView overhead.</text>
  <text x="112" y="376" fill="#CBD5E1" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="23">Direct2D + DirectWrite + DirectComposition • Stealth OBS Toolbar • x86_64 &amp; ARM64</text>
  <rect x="112" y="432" width="212" height="72" rx="14" fill="#0F172A" stroke="#FFFFFF" stroke-opacity="0.12"/>
  <text x="136" y="466" fill="#F8FAFC" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="24" font-weight="700">&lt; 1 ms p95</text>
  <text x="136" y="490" fill="#94A3B8" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="15">10k Segments Ink Bench</text>
  <rect x="344" y="432" width="214" height="72" rx="14" fill="#0F172A" stroke="#FFFFFF" stroke-opacity="0.12"/>
  <text x="368" y="466" fill="#10B981" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="24" font-weight="700">0 Repaints</text>
  <text x="368" y="490" fill="#94A3B8" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="15">0% Idle CPU (256px Tiles)</text>
  <rect x="578" y="432" width="224" height="72" rx="14" fill="#0F172A" stroke="#FFFFFF" stroke-opacity="0.12"/>
  <text x="602" y="466" fill="#22D3EE" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="24" font-weight="700">1.5–1.9 MB</text>
  <text x="602" y="490" fill="#94A3B8" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="15">Win • macOS • Linux ARM/x64</text>
  <path d="M844 472C890 422 930 492 982 438C1018 400 1052 440 1084 398" stroke="url(#accent)" stroke-width="8" stroke-linecap="round"/>
  <circle cx="1084" cy="398" r="10" fill="#10B981"/>
</svg>
`;

const SD_SVGS = {
  capink: CAPINK_ICON_SVG,
  pen: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M26 112C45 125 63 98 89 109" stroke="#10B981" stroke-width="8" stroke-linecap="round"/><path d="M51 78L66 93L113 46L98 31L51 78Z" fill="#4F7CFF"/><path d="M51 78L66 93L41 103L51 78Z" fill="#F8FAFC"/></svg>`,
  clear: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><circle cx="72" cy="72" r="44" stroke="#F43F5E" stroke-opacity="0.55" stroke-width="4"/><path d="M46 46L98 98M98 46L46 98" stroke="#F8FAFC" stroke-width="10" stroke-linecap="round"/></svg>`,
  stealth: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M28 72C42 46 102 46 116 72C102 98 42 98 28 72Z" stroke="#93B4FF" stroke-width="7" stroke-linejoin="round"/><circle cx="72" cy="72" r="11" fill="#22D3EE"/><path d="M36 108L108 36" stroke="#10B981" stroke-width="8" stroke-linecap="round"/></svg>`,
  blackboard: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><rect x="28" y="36" width="88" height="60" rx="8" fill="#121A2A" stroke="#4F7CFF" stroke-width="7"/><path d="M46 63H84M55 96L45 117M89 96L99 117" stroke="#F8FAFC" stroke-width="7" stroke-linecap="round"/></svg>`,
};

// ---------------------------------------------------------------------------
// Generate All Assets
// ---------------------------------------------------------------------------
fs.writeFileSync(path.join(ASSETS_ICONS, "capink-icon.svg"), CAPINK_ICON_SVG);
fs.writeFileSync(path.join(WEB_PUBLIC, "favicon.svg"), CAPINK_ICON_SVG);
fs.writeFileSync(path.join(WEB_PUBLIC, "og-preview.svg"), OG_PREVIEW_SVG);

const APP_SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
const pngBySize = new Map();
for (const size of APP_SIZES) {
  const rgba = renderSupersampled(size, sampleCapInkSquircle);
  const png = encodePng(size, size, rgba);
  pngBySize.set(size, png);
  fs.writeFileSync(path.join(ASSETS_ICONS, `capink-${size}.png`), png);
}

const icoSizes = [16, 24, 32, 48, 64, 256];
fs.writeFileSync(
  path.join(ASSETS_ICONS, "capink.ico"),
  buildIco(icoSizes.map((size) => ({ size, png: pngBySize.get(size) })))
);

fs.writeFileSync(
  path.join(ASSETS_ICONS, "capink.icns"),
  buildIcns([
    { type: "ic07", png: pngBySize.get(128) },
    { type: "ic08", png: pngBySize.get(256) },
    { type: "ic09", png: pngBySize.get(512) },
    { type: "ic10", png: pngBySize.get(1024) },
  ])
);

const sdGlyphs = {
  capink: (px, u, v, aa, mask) => {
    const c = sampleCapInkSquircle(u, v, aa);
    overPremul(px, c[0], c[1], c[2], c[3] * mask);
  },
  pen: glyphPen,
  clear: glyphClear,
  stealth: glyphStealth,
  blackboard: glyphBlackboard,
};

for (const [name, fn] of Object.entries(sdGlyphs)) {
  fs.writeFileSync(path.join(STREAMDECK_ICONS, `${name}.svg`), SD_SVGS[name]);
  const png72 = encodePng(
    72,
    72,
    renderSupersampled(72, (u, v, aa) =>
      name === "capink" ? sampleCapInkSquircle(u, v, aa) : sampleStreamDeckTile(u, v, aa, fn)
    )
  );
  const png144 = encodePng(
    144,
    144,
    renderSupersampled(144, (u, v, aa) =>
      name === "capink" ? sampleCapInkSquircle(u, v, aa) : sampleStreamDeckTile(u, v, aa, fn)
    )
  );
  fs.writeFileSync(path.join(STREAMDECK_ICONS, `${name}.png`), png72);
  fs.writeFileSync(path.join(STREAMDECK_ICONS, `${name}@2x.png`), png144);
}

console.log("Generated CapInk icons cleanly in assets/icons, Stream Deck plugin, and web/site/public.");
