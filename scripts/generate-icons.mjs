#!/usr/bin/env node
/**
 * CapInk Flagship Icon & Binary Asset Generator (Zero external dependencies)
 *
 * Uses exact 4x4 supersampled SDF rasterization + Node.js zlib.deflateSync to
 * produce crisp anti-aliased PNG, Windows multi-frame ICO, Apple ICNS, master SVG,
 * Stream Deck SDK v2 icons, and web/site favicon + raster/vector OG artwork.
 */
import crypto from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, "..");
const STREAMDECK_REL = "plugins/streamdeck/com.capdesis.capink.sdPlugin/icons";

const MIRRORED_PAIRS = [
  ["assets/icons/capink-icon.svg", "web/site/public/favicon.svg"],
  ["assets/icons/capink-256.png", `${STREAMDECK_REL}/capink.png`],
  ["assets/icons/capink-512.png", `${STREAMDECK_REL}/capink@2x.png`],
  ["docs/CapInk-User-Manual.pdf", "web/site/public/CapInk-User-Manual.pdf"],
];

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

function buildIcoDibFrame(size, rgba) {
  const xorBytes = size * size * 4;
  const andStride = Math.ceil(size / 32) * 4;
  const andBytes = andStride * size;
  const buf = Buffer.alloc(40 + xorBytes + andBytes);

  // BITMAPINFOHEADER (40 bytes)
  buf.writeUInt32LE(40, 0);
  buf.writeInt32LE(size, 4);
  buf.writeInt32LE(size * 2, 8); // XOR + AND mask height
  buf.writeUInt16LE(1, 12); // planes
  buf.writeUInt16LE(32, 14); // 32 bpp BGRA
  buf.writeUInt32LE(0, 16); // BI_RGB
  buf.writeUInt32LE(xorBytes + andBytes, 20);

  // Bottom-up BGRA XOR bitmap
  let xorOff = 40;
  for (let y = size - 1; y >= 0; y--) {
    for (let x = 0; x < size; x++) {
      const src = (y * size + x) * 4;
      buf[xorOff] = rgba[src + 2];     // B
      buf[xorOff + 1] = rgba[src + 1]; // G
      buf[xorOff + 2] = rgba[src];     // R
      buf[xorOff + 3] = rgba[src + 3]; // A
      xorOff += 4;
    }
  }

  // Bottom-up 1-bpp AND mask (bit=1 for transparent alpha < 128)
  const andBase = 40 + xorBytes;
  for (let y = size - 1; y >= 0; y--) {
    const dstRow = andBase + (size - 1 - y) * andStride;
    for (let x = 0; x < size; x++) {
      const a = rgba[(y * size + x) * 4 + 3];
      if (a < 128) {
        buf[dstRow + (x >> 3)] |= 0x80 >> (x & 7);
      }
    }
  }

  return buf;
}

function buildIco(frames) {
  const count = frames.length;
  const header = Buffer.alloc(6 + count * 16);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2); // type 1 = ICO
  header.writeUInt16LE(count, 4);
  let offset = header.length;
  const parts = [header];
  for (let i = 0; i < count; i++) {
    const { size, png, rgba } = frames[i];
    const payload = size >= 256 ? png : buildIcoDibFrame(size, rgba);
    const off = 6 + i * 16;
    header[off] = size >= 256 ? 0 : size;
    header[off + 1] = size >= 256 ? 0 : size;
    header[off + 2] = 0;
    header[off + 3] = 0;
    header.writeUInt16LE(1, off + 4);
    header.writeUInt16LE(32, off + 6);
    header.writeUInt32LE(payload.length, off + 8);
    header.writeUInt32LE(offset, off + 12);
    offset += payload.length;
    parts.push(payload);
  }
  return Buffer.concat(parts);
}

function buildIcns(entries) {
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
  if (a <= 0) return;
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

function sampleInkWave(px, py, boost = 0) {
  let minDist = Infinity;
  let bestT = 0;
  for (let i = 0; i < FULL_INK_WAVE_PTS.length - 1; i++) {
    const [ax, ay, ta] = FULL_INK_WAVE_PTS[i];
    const [bx, by, tb] = FULL_INK_WAVE_PTS[i + 1];
    const seg = sdSegment(px, py, ax, ay, bx, by);
    const t = lerp(ta, tb, seg.t);
    const r =
      (t < 0.6 ? lerp(0.02, 0.034, t / 0.6) : lerp(0.034, 0.013, (t - 0.6) / 0.4)) + boost;
    const d = seg.dist - r;
    if (d < minDist) {
      minDist = d;
      bestT = t;
    }
  }
  return { dist: minDist, t: bestT };
}

// Stylus body polygon (exact 45 deg diagonal: (0.735,0.165)-(0.355,0.545) == (+0.38,-0.38))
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
          const px = sampleFn(u, v, aa, size);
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

function sampleCapInkSquircle(u, v, aa, size = 256) {
  const px = [0, 0, 0, 0];
  const smallBoost = size <= 24 ? 0.008 : 0;
  const dCard = sdRoundRect(u, v, 0.5, 0.5, 0.445, 0.445, 0.215);
  const cardAlpha = 1 - smoothstep(-aa, aa, dCard);
  if (cardAlpha <= 0) return px;

  const gradT = clamp01(0.55 * u + 0.45 * v);
  let bg = lerpRgb([11 / 255, 17 / 255, 32 / 255], [20 / 255, 32 / 255, 58 / 255], gradT);
  const glow = Math.exp(-((u - 0.34) ** 2 + (v - 0.28) ** 2) * 5.2) * 0.28;
  bg = [
    bg[0] + glow * (79 / 255),
    bg[1] + glow * (145 / 255),
    bg[2] + glow * 1.0,
  ];
  overPremul(px, bg[0], bg[1], bg[2], cardAlpha);

  const rimThick = size <= 24 ? 0.012 : 0.008;
  const borderMask = (1 - smoothstep(0, aa * 1.4, Math.abs(dCard + rimThick))) * cardAlpha;
  if (borderMask > 0) {
    const rim = lerpRgb([79 / 255, 124 / 255, 1.0], [148 / 255, 163 / 255, 184 / 255], v);
    overPremul(px, rim[0], rim[1], rim[2], borderMask * (size <= 24 ? 0.62 : 0.48));
  }

  const wave = sampleInkWave(u, v, smallBoost);
  const waveAlpha = (1 - smoothstep(-aa, aa, wave.dist)) * cardAlpha;
  if (waveAlpha > 0) {
    const col =
      wave.t < 0.55
        ? lerpRgb([16 / 255, 185 / 255, 129 / 255], [34 / 255, 211 / 255, 238 / 255], wave.t / 0.55)
        : lerpRgb([34 / 255, 211 / 255, 238 / 255], [79 / 255, 124 / 255, 1.0], (wave.t - 0.55) / 0.45);
    overPremul(px, col[0], col[1], col[2], waveAlpha);
  }

  const dBarrel = sdPolygon(u, v, STYLUS_BARREL) - (0.018 + smallBoost * 0.6);
  const barrelAlpha = (1 - smoothstep(-aa, aa, dBarrel)) * cardAlpha;
  if (barrelAlpha > 0) {
    const bt = clamp01((0.78 - u + v - 0.22) * 0.9);
    const bodyCol = lerpRgb([79 / 255, 124 / 255, 1.0], [56 / 255, 189 / 255, 248 / 255], bt);
    overPremul(px, bodyCol[0], bodyCol[1], bodyCol[2], barrelAlpha);

    if (size > 20) {
      const flute = sdSegment(u, v, 0.72, 0.28, 0.44, 0.56);
      const fluteAlpha = (1 - smoothstep(0.012 - aa, 0.012 + aa, flute.dist)) * barrelAlpha;
      if (fluteAlpha > 0) {
        overPremul(px, 224 / 255, 242 / 255, 1.0, fluteAlpha * 0.55);
      }
    }
  }

  const collar = sdSegment(u, v, 0.365, 0.535, 0.465, 0.635);
  const collarAlpha = (1 - smoothstep(0.013 + smallBoost * 0.5 - aa, 0.013 + smallBoost * 0.5 + aa, collar.dist)) * cardAlpha;
  if (collarAlpha > 0) {
    overPremul(px, 248 / 255, 250 / 255, 252 / 255, collarAlpha);
  }

  const dTip = sdPolygon(u, v, STYLUS_TIP) - (0.008 + smallBoost * 0.4);
  const tipAlpha = (1 - smoothstep(-aa, aa, dTip)) * cardAlpha;
  if (tipAlpha > 0) {
    const tipCol = lerpRgb([241 / 255, 245 / 255, 249 / 255], [34 / 255, 211 / 255, 238 / 255], smoothstep(0.29, 0.42, u));
    overPremul(px, tipCol[0], tipCol[1], tipCol[2], tipAlpha);
  }

  const dotD = Math.hypot(u - 0.278, v - 0.722) - (0.025 + smallBoost);
  const dotAlpha = (1 - smoothstep(-aa, aa, dotD)) * cardAlpha;
  if (dotAlpha > 0) {
    overPremul(px, 16 / 255, 185 / 255, 129 / 255, dotAlpha);
  }

  return px;
}

// ---------------------------------------------------------------------------
// Stream Deck Tile & Action Icon Glyphs (Consistent with Native Toolbar)
// ---------------------------------------------------------------------------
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

function drawSeg(px, u, v, aa, mask, ax, ay, bx, by, r, rgb) {
  const d = sdSegment(u, v, ax, ay, bx, by).dist - r;
  const a = (1 - smoothstep(-aa, aa, d)) * mask;
  if (a > 0) overPremul(px, rgb[0], rgb[1], rgb[2], a);
}

const COL_WHITE = [248 / 255, 250 / 255, 252 / 255];
const COL_SLATE = [148 / 255, 163 / 255, 184 / 255];
const COL_COBALT = [79 / 255, 124 / 255, 1.0];
const COL_CYAN = [34 / 255, 211 / 255, 238 / 255];
const COL_EMERALD = [16 / 255, 185 / 255, 129 / 255];
const COL_AMBER = [245 / 255, 158 / 255, 11 / 255];
const COL_ROSE = [244 / 255, 63 / 255, 94 / 255];
const COL_SKY = [56 / 255, 189 / 255, 248 / 255];

function glyphPen(px, u, v, aa, mask) {
  const dB = sdPolygon(u, v, STYLUS_BARREL) - 0.016;
  const dT = sdPolygon(u, v, STYLUS_TIP) - 0.008;
  const aB = (1 - smoothstep(-aa, aa, dB)) * mask;
  const aT = (1 - smoothstep(-aa, aa, dT)) * mask;
  if (aB > 0) overPremul(px, ...COL_COBALT, aB);
  if (aT > 0) overPremul(px, ...COL_WHITE, aT);
  const sw = sampleInkWave(u, v);
  const aS = (1 - smoothstep(-aa, aa, sw.dist)) * mask;
  if (aS > 0) overPremul(px, ...COL_EMERALD, aS);
}

function glyphHighlighter(px, u, v, aa, mask) {
  drawSeg(px, u, v, aa, mask, 0.22, 0.74, 0.78, 0.74, 0.032, [250 / 255, 204 / 255, 21 / 255]);
  const chisel = [
    [0.54, 0.24],
    [0.69, 0.39],
    [0.45, 0.63],
    [0.30, 0.48],
  ];
  const d = sdPolygon(u, v, chisel) - 0.01;
  const a = (1 - smoothstep(-aa, aa, d)) * mask;
  if (a > 0) overPremul(px, ...COL_AMBER, a);
  drawSeg(px, u, v, aa, mask, 0.30, 0.48, 0.45, 0.63, 0.015, COL_WHITE);
}

function glyphEraser(px, u, v, aa, mask) {
  drawSeg(px, u, v, aa, mask, 0.22, 0.74, 0.78, 0.74, 0.02, COL_SLATE);
  const body = [
    [0.52, 0.25],
    [0.72, 0.45],
    [0.50, 0.67],
    [0.30, 0.47],
  ];
  const d = Math.abs(sdPolygon(u, v, body)) - 0.022;
  const a = (1 - smoothstep(-aa, aa, d)) * mask;
  if (a > 0) overPremul(px, ...COL_WHITE, a);
  drawSeg(px, u, v, aa, mask, 0.38, 0.39, 0.58, 0.59, 0.018, COL_ROSE);
}

function glyphArrow(px, u, v, aa, mask) {
  drawSeg(px, u, v, aa, mask, 0.24, 0.76, 0.74, 0.26, 0.028, COL_WHITE);
  drawSeg(px, u, v, aa, mask, 0.48, 0.26, 0.74, 0.26, 0.028, COL_COBALT);
  drawSeg(px, u, v, aa, mask, 0.74, 0.26, 0.74, 0.52, 0.028, COL_COBALT);
}

function glyphLaser(px, u, v, aa, mask) {
  const dc = Math.hypot(u - 0.5, v - 0.5) - 0.11;
  const ac = (1 - smoothstep(-aa, aa, dc)) * mask;
  if (ac > 0) overPremul(px, ...COL_ROSE, ac);
  const rays = [
    [0.5, 0.16, 0.5, 0.30],
    [0.5, 0.70, 0.5, 0.84],
    [0.16, 0.5, 0.30, 0.5],
    [0.70, 0.5, 0.84, 0.5],
    [0.26, 0.26, 0.36, 0.36],
    [0.64, 0.64, 0.74, 0.74],
    [0.74, 0.26, 0.64, 0.36],
    [0.36, 0.64, 0.26, 0.74],
  ];
  for (const [ax, ay, bx, by] of rays) {
    drawSeg(px, u, v, aa, mask, ax, ay, bx, by, 0.022, COL_WHITE);
  }
}

function glyphSpotlight(px, u, v, aa, mask) {
  const outer = Math.abs(Math.hypot(u - 0.5, v - 0.5) - 0.29) - 0.024;
  const aO = (1 - smoothstep(-aa, aa, outer)) * mask;
  if (aO > 0) overPremul(px, ...COL_SKY, aO);
  const inner = Math.hypot(u - 0.5, v - 0.5) - 0.14;
  const aI = (1 - smoothstep(-aa, aa, inner)) * mask;
  if (aI > 0) overPremul(px, ...COL_AMBER, aI * 0.85);
}

function glyphClear(px, u, v, aa, mask) {
  // Minimalist Trash Can matching native toolbar ClearBoard
  drawSeg(px, u, v, aa, mask, 0.42, 0.24, 0.58, 0.24, 0.022, COL_ROSE);
  drawSeg(px, u, v, aa, mask, 0.28, 0.31, 0.72, 0.31, 0.024, COL_WHITE);
  const dBin = Math.abs(sdRoundRect(u, v, 0.5, 0.56, 0.17, 0.21, 0.04)) - 0.022;
  const aB = (1 - smoothstep(-aa, aa, dBin)) * mask;
  if (aB > 0) overPremul(px, ...COL_WHITE, aB);
  drawSeg(px, u, v, aa, mask, 0.43, 0.44, 0.43, 0.68, 0.018, COL_ROSE);
  drawSeg(px, u, v, aa, mask, 0.57, 0.44, 0.57, 0.68, 0.018, COL_ROSE);
}

function glyphUndo(px, u, v, aa, mask) {
  const arcPts = sdCubicSamples(0.72, 0.66, 0.74, 0.38, 0.44, 0.32, 0.28, 0.48, 28);
  const d = sdPolylineUniform(u, v, arcPts, 0.026);
  const a = (1 - smoothstep(-aa, aa, d)) * mask;
  if (a > 0) overPremul(px, ...COL_WHITE, a);
  drawSeg(px, u, v, aa, mask, 0.26, 0.34, 0.26, 0.50, 0.025, COL_COBALT);
  drawSeg(px, u, v, aa, mask, 0.26, 0.50, 0.42, 0.50, 0.025, COL_COBALT);
}

function glyphRedo(px, u, v, aa, mask) {
  const arcPts = sdCubicSamples(0.28, 0.66, 0.26, 0.38, 0.56, 0.32, 0.72, 0.48, 28);
  const d = sdPolylineUniform(u, v, arcPts, 0.026);
  const a = (1 - smoothstep(-aa, aa, d)) * mask;
  if (a > 0) overPremul(px, ...COL_WHITE, a);
  drawSeg(px, u, v, aa, mask, 0.74, 0.34, 0.74, 0.50, 0.025, COL_COBALT);
  drawSeg(px, u, v, aa, mask, 0.58, 0.50, 0.74, 0.50, 0.025, COL_COBALT);
}

function glyphWhiteboard(px, u, v, aa, mask) {
  const outer = sdRoundRect(u, v, 0.5, 0.46, 0.3, 0.21, 0.055);
  const aFill = (1 - smoothstep(-aa, aa, outer)) * mask;
  if (aFill > 0) overPremul(px, 241 / 255, 245 / 255, 249 / 255, aFill);
  const frame = (1 - smoothstep(-aa, aa, Math.abs(outer) - 0.022)) * mask;
  if (frame > 0) overPremul(px, ...COL_COBALT, frame);
  drawSeg(px, u, v, aa, mask, 0.33, 0.44, 0.62, 0.44, 0.02, [15 / 255, 23 / 255, 42 / 255]);
  drawSeg(px, u, v, aa, mask, 0.38, 0.67, 0.31, 0.81, 0.022, COL_SLATE);
  drawSeg(px, u, v, aa, mask, 0.62, 0.67, 0.69, 0.81, 0.022, COL_SLATE);
}

function glyphBlackboard(px, u, v, aa, mask) {
  const outer = sdRoundRect(u, v, 0.5, 0.46, 0.3, 0.21, 0.055);
  const aFill = (1 - smoothstep(-aa, aa, outer)) * mask;
  if (aFill > 0) overPremul(px, 18 / 255, 26 / 255, 42 / 255, aFill);
  const aFrame = (1 - smoothstep(-aa, aa, Math.abs(outer) - 0.025)) * mask;
  if (aFrame > 0) overPremul(px, ...COL_COBALT, aFrame);
  drawSeg(px, u, v, aa, mask, 0.32, 0.44, 0.58, 0.44, 0.02, COL_WHITE);
  drawSeg(px, u, v, aa, mask, 0.38, 0.67, 0.31, 0.81, 0.022, COL_SLATE);
  drawSeg(px, u, v, aa, mask, 0.62, 0.67, 0.69, 0.81, 0.022, COL_SLATE);
}

function glyphFreeze(px, u, v, aa, mask) {
  drawSeg(px, u, v, aa, mask, 0.5, 0.22, 0.5, 0.78, 0.024, COL_AMBER);
  drawSeg(px, u, v, aa, mask, 0.26, 0.36, 0.74, 0.64, 0.024, COL_AMBER);
  drawSeg(px, u, v, aa, mask, 0.74, 0.36, 0.26, 0.64, 0.024, COL_AMBER);
  const c = (1 - smoothstep(-aa, aa, Math.hypot(u - 0.5, v - 0.5) - 0.08)) * mask;
  if (c > 0) overPremul(px, ...COL_WHITE, c);
}

function glyphWidthDown(px, u, v, aa, mask) {
  const c = (1 - smoothstep(-aa, aa, Math.hypot(u - 0.36, v - 0.5) - 0.14)) * mask;
  if (c > 0) overPremul(px, ...COL_WHITE, c);
  drawSeg(px, u, v, aa, mask, 0.58, 0.5, 0.78, 0.5, 0.036, COL_SKY);
}

function glyphWidthUp(px, u, v, aa, mask) {
  const c = (1 - smoothstep(-aa, aa, Math.hypot(u - 0.34, v - 0.5) - 0.21)) * mask;
  if (c > 0) overPremul(px, ...COL_COBALT, c);
  drawSeg(px, u, v, aa, mask, 0.60, 0.5, 0.80, 0.5, 0.036, COL_WHITE);
  drawSeg(px, u, v, aa, mask, 0.70, 0.40, 0.70, 0.60, 0.036, COL_WHITE);
}

function glyphStealth(px, u, v, aa, mask) {
  const arcPtsTop = sdCubicSamples(0.2, 0.5, 0.35, 0.3, 0.65, 0.3, 0.8, 0.5, 28);
  const arcPtsBot = sdCubicSamples(0.2, 0.5, 0.35, 0.7, 0.65, 0.7, 0.8, 0.5, 28);
  const dEye = Math.min(sdPolylineUniform(u, v, arcPtsTop, 0.026), sdPolylineUniform(u, v, arcPtsBot, 0.026));
  const aEye = (1 - smoothstep(-aa, aa, dEye)) * mask;
  if (aEye > 0) overPremul(px, 147 / 255, 180 / 255, 1.0, aEye);
  const aP = (1 - smoothstep(-aa, aa, Math.hypot(u - 0.5, v - 0.5) - 0.075)) * mask;
  if (aP > 0) overPremul(px, ...COL_CYAN, aP);
  drawSeg(px, u, v, aa, mask, 0.25, 0.75, 0.75, 0.25, 0.028, COL_EMERALD);
}

function glyphClickThrough(px, u, v, aa, mask) {
  const ptr = [
    [0.34, 0.24],
    [0.34, 0.70],
    [0.46, 0.58],
    [0.64, 0.56],
  ];
  const d = sdPolygon(u, v, ptr) - 0.01;
  const a = (1 - smoothstep(-aa, aa, d)) * mask;
  if (a > 0) overPremul(px, ...COL_SKY, a);
  drawSeg(px, u, v, aa, mask, 0.48, 0.57, 0.60, 0.77, 0.028, COL_WHITE);
}

function glyphToggleFill(px, u, v, aa, mask) {
  const r1 = sdRoundRect(u, v, 0.44, 0.44, 0.16, 0.16, 0.03);
  const r2 = sdRoundRect(u, v, 0.56, 0.56, 0.16, 0.16, 0.03);
  const a1 = (1 - smoothstep(-aa, aa, r1)) * mask;
  if (a1 > 0) overPremul(px, ...COL_COBALT, a1);
  const a2 = (1 - smoothstep(-aa, aa, Math.abs(r2) - 0.022)) * mask;
  if (a2 > 0) overPremul(px, ...COL_WHITE, a2);
}

function glyphStrokeStyle(px, u, v, aa, mask) {
  drawSeg(px, u, v, aa, mask, 0.24, 0.34, 0.76, 0.34, 0.024, COL_WHITE);
  drawSeg(px, u, v, aa, mask, 0.24, 0.50, 0.44, 0.50, 0.024, COL_CYAN);
  drawSeg(px, u, v, aa, mask, 0.56, 0.50, 0.76, 0.50, 0.024, COL_CYAN);
  for (const x of [0.26, 0.42, 0.58, 0.74]) {
    const a = (1 - smoothstep(-aa, aa, Math.hypot(u - x, v - 0.66) - 0.03)) * mask;
    if (a > 0) overPremul(px, ...COL_EMERALD, a);
  }
}

function glyphSavePng(px, u, v, aa, mask) {
  const dCard = Math.abs(sdRoundRect(u, v, 0.5, 0.52, 0.26, 0.24, 0.05)) - 0.024;
  const aCard = (1 - smoothstep(-aa, aa, dCard)) * mask;
  if (aCard > 0) overPremul(px, ...COL_WHITE, aCard);
  drawSeg(px, u, v, aa, mask, 0.5, 0.26, 0.5, 0.58, 0.025, COL_EMERALD);
  drawSeg(px, u, v, aa, mask, 0.39, 0.47, 0.5, 0.58, 0.025, COL_EMERALD);
  drawSeg(px, u, v, aa, mask, 0.61, 0.47, 0.5, 0.58, 0.025, COL_EMERALD);
}

function glyphRedact(px, u, v, aa, mask) {
  const outer = sdRoundRect(u, v, 0.5, 0.5, 0.28, 0.22, 0.04);
  const aFill = (1 - smoothstep(-aa, aa, outer)) * mask;
  if (aFill > 0) overPremul(px, 30 / 255, 41 / 255, 59 / 255, aFill);
  const cells = [
    [0.34, 0.41, COL_SLATE],
    [0.50, 0.41, COL_COBALT],
    [0.66, 0.41, COL_SLATE],
    [0.34, 0.59, COL_COBALT],
    [0.50, 0.59, COL_WHITE],
    [0.66, 0.59, COL_COBALT],
  ];
  for (const [cx, cy, col] of cells) {
    const dc = sdRoundRect(u, v, cx, cy, 0.068, 0.068, 0.015);
    const ac = (1 - smoothstep(-aa, aa, dc)) * mask;
    if (ac > 0) overPremul(px, col[0], col[1], col[2], ac);
  }
  const aBorder = (1 - smoothstep(-aa, aa, Math.abs(outer) - 0.02)) * mask;
  if (aBorder > 0) overPremul(px, ...COL_WHITE, aBorder);
}

function glyphTimer(px, u, v, aa, mask) {
  const ring = Math.abs(Math.hypot(u - 0.5, v - 0.54) - 0.26) - 0.026;
  const aRing = (1 - smoothstep(-aa, aa, ring)) * mask;
  if (aRing > 0) overPremul(px, ...COL_CYAN, aRing);
  drawSeg(px, u, v, aa, mask, 0.41, 0.21, 0.59, 0.21, 0.026, COL_WHITE);
  drawSeg(px, u, v, aa, mask, 0.5, 0.54, 0.5, 0.37, 0.026, COL_WHITE);
  drawSeg(px, u, v, aa, mask, 0.5, 0.54, 0.64, 0.61, 0.026, COL_EMERALD);
}

function glyphLoupe(px, u, v, aa, mask) {
  const ring = Math.abs(Math.hypot(u - 0.43, v - 0.43) - 0.21) - 0.028;
  const aRing = (1 - smoothstep(-aa, aa, ring)) * mask;
  if (aRing > 0) overPremul(px, ...COL_SKY, aRing);
  drawSeg(px, u, v, aa, mask, 0.35, 0.43, 0.51, 0.43, 0.022, COL_WHITE);
  drawSeg(px, u, v, aa, mask, 0.43, 0.35, 0.43, 0.51, 0.022, COL_WHITE);
  drawSeg(px, u, v, aa, mask, 0.58, 0.58, 0.77, 0.77, 0.038, COL_COBALT);
}

function glyphRainbow(px, u, v, aa, mask) {
  const cx = 0.5;
  const cy = 0.66;
  const bands = [
    [0.34, COL_ROSE],
    [0.25, COL_AMBER],
    [0.16, COL_EMERALD],
    [0.08, COL_SKY],
  ];
  for (const [r, col] of bands) {
    if (v <= cy + 0.02) {
      const d = Math.abs(Math.hypot(u - cx, v - cy) - r) - 0.028;
      const a = (1 - smoothstep(-aa, aa, d)) * mask;
      if (a > 0) overPremul(px, col[0], col[1], col[2], a);
    }
  }
}

// ---------------------------------------------------------------------------
// Raster 1200x630 Open Graph Preview Generator (Zero External Deps)
// ---------------------------------------------------------------------------
const FONT_5X7 = {
  A: [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
  B: [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
  C: [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
  D: [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
  E: [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
  F: [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
  G: [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
  H: [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
  I: [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
  J: [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
  K: [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
  L: [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
  M: [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
  N: [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
  O: [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
  P: [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
  Q: [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
  R: [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
  S: [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
  T: [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
  U: [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
  V: [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
  W: [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
  X: [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
  Y: [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
  Z: [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
  a: [0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111],
  b: [0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b11110],
  c: [0b00000, 0b00000, 0b01110, 0b10000, 0b10000, 0b10000, 0b01110],
  d: [0b00001, 0b00001, 0b01111, 0b10001, 0b10001, 0b10001, 0b01111],
  e: [0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110],
  f: [0b00110, 0b01001, 0b01000, 0b11100, 0b01000, 0b01000, 0b01000],
  g: [0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
  h: [0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001],
  i: [0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110],
  j: [0b00010, 0b00000, 0b00110, 0b00010, 0b00010, 0b10010, 0b01100],
  k: [0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010],
  l: [0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
  m: [0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10001, 0b10001],
  n: [0b00000, 0b00000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001],
  o: [0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110],
  p: [0b00000, 0b00000, 0b11110, 0b10001, 0b11110, 0b10000, 0b10000],
  q: [0b00000, 0b00000, 0b01111, 0b10001, 0b01111, 0b00001, 0b00001],
  r: [0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000],
  s: [0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110],
  t: [0b01000, 0b01000, 0b11100, 0b01000, 0b01000, 0b01001, 0b00110],
  u: [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10001, 0b01111],
  v: [0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
  w: [0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010],
  x: [0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001],
  y: [0b00000, 0b00000, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110],
  z: [0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111],
  0: [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
  1: [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
  2: [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
  3: [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
  4: [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
  5: [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
  6: [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
  7: [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
  8: [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
  9: [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
  " ": [0, 0, 0, 0, 0, 0, 0],
  ".": [0, 0, 0, 0, 0, 0b00100, 0b00100],
  ",": [0, 0, 0, 0, 0, 0b00100, 0b01000],
  ":": [0, 0, 0b00100, 0, 0b00100, 0, 0],
  "%": [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
  "+": [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
  "-": [0, 0, 0, 0b11111, 0, 0, 0],
  "/": [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
  "<": [0, 0b00010, 0b00100, 0b01000, 0b00100, 0b00010, 0],
  "&": [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101],
  "(": [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
  ")": [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
  "|": [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
};

function drawTextRaster(buf, w, h, str, x0, y0, scale, rgb) {
  let cursor = x0;
  for (const ch of str) {
    const g = FONT_5X7[ch] || FONT_5X7[" "];
    for (let r = 0; r < 7; r++) {
      const bits = g[r];
      if (!bits) continue;
      for (let c = 0; c < 5; c++) {
        if ((bits >> (4 - c)) & 1) {
          for (let dy = 0; dy < scale; dy++) {
            const py = y0 + r * scale + dy;
            if (py < 0 || py >= h) continue;
            for (let dx = 0; dx < scale; dx++) {
              const px = cursor + c * scale + dx;
              if (px < 0 || px >= w) continue;
              const idx = (py * w + px) * 4;
              buf[idx] = rgb[0];
              buf[idx + 1] = rgb[1];
              buf[idx + 2] = rgb[2];
              buf[idx + 3] = 255;
            }
          }
        }
      }
    }
    cursor += scale * 6;
  }
}

function renderOgPreviewPng() {
  const W = 1200;
  const H = 630;
  const rgba = Buffer.alloc(W * H * 4);
  const ogWave = [
    ...sdCubicSamples(844, 472, 890, 422, 930, 492, 982, 438, 32).map((p, idx, arr) => [
      p[0],
      p[1],
      (idx / arr.length) * 0.55,
    ]),
    ...sdCubicSamples(982, 438, 1018, 400, 1052, 440, 1084, 398, 28).map((p, idx, arr) => [
      p[0],
      p[1],
      0.55 + (idx / arr.length) * 0.45,
    ]),
  ];

  for (let y = 0; y < H; y++) {
    for (let x = 0; x < W; x++) {
      const u = x / W;
      const v = y / H;
      const t = clamp01(0.5 * u + 0.5 * v);
      let r = lerp(7, 15, t);
      let g = lerp(11, 23, t);
      let b = lerp(20, 42, t);
      const glow = Math.exp(-((u - 0.24) ** 2 + (v - 0.22) ** 2) * 5.0) * 0.22;
      r += glow * 79;
      g += glow * 124;
      b += glow * 255;

      // Subtle 256/128px grid
      if (x % 256 === 0 || y % 128 === 0) {
        r = lerp(r, 79, 0.14);
        g = lerp(g, 124, 0.14);
        b = lerp(b, 255, 0.14);
      }

      // Main obsidian card (64..1136, 64..566)
      const dCard = sdRoundRect(x, y, 600, 315, 536, 251, 28);
      if (dCard <= 1.2) {
        const ca = 1 - smoothstep(-0.8, 0.8, dCard);
        r = lerp(r, 11, ca * 0.92);
        g = lerp(g, 17, ca * 0.92);
        b = lerp(b, 32, ca * 0.92);
        if (Math.abs(dCard) <= 1.5) {
          const rim = (1 - smoothstep(0, 1.5, Math.abs(dCard))) * 0.24;
          r = lerp(r, 96, rim);
          g = lerp(g, 165, rim);
          b = lerp(b, 250, rim);
        }
      }

      // Metric pills at y=[432..504]
      for (const pxCenter of [218, 451, 690]) {
        const dp = sdRoundRect(x, y, pxCenter, 468, 106, 36, 14);
        if (dp <= 1.2) {
          const pa = 1 - smoothstep(-0.8, 0.8, dp);
          r = lerp(r, 15, pa * 0.95);
          g = lerp(g, 23, pa * 0.95);
          b = lerp(b, 42, pa * 0.95);
          if (Math.abs(dp) <= 1.2) {
            r = lerp(r, 255, 0.14);
            g = lerp(g, 255, 0.14);
            b = lerp(b, 255, 0.14);
          }
        }
      }

      // Decorative emerald->cyan->cobalt swoosh (bottom-right)
      if (x >= 830 && x <= 1100 && y >= 380 && y <= 510) {
        let minD = Infinity;
        let bestT = 0;
        for (let i = 0; i < ogWave.length - 1; i++) {
          const seg = sdSegment(x, y, ogWave[i][0], ogWave[i][1], ogWave[i + 1][0], ogWave[i + 1][1]);
          if (seg.dist < minD) {
            minD = seg.dist;
            bestT = lerp(ogWave[i][2], ogWave[i + 1][2], seg.t);
          }
        }
        const sa = 1 - smoothstep(3.2, 5.0, minD);
        if (sa > 0) {
          const wc =
            bestT < 0.5
              ? lerpRgb([16, 185, 129], [34, 211, 238], bestT * 2)
              : lerpRgb([34, 211, 238], [79, 124, 255], (bestT - 0.5) * 2);
          r = lerp(r, wc[0], sa);
          g = lerp(g, wc[1], sa);
          b = lerp(b, wc[2], sa);
        }
        const dotA = 1 - smoothstep(8.5, 10.5, Math.hypot(x - 1084, y - 398));
        if (dotA > 0) {
          r = lerp(r, 16, dotA);
          g = lerp(g, 185, dotA);
          b = lerp(b, 129, dotA);
        }
      }

      const idx = (y * W + x) * 4;
      rgba[idx] = Math.min(255, Math.round(r));
      rgba[idx + 1] = Math.min(255, Math.round(g));
      rgba[idx + 2] = Math.min(255, Math.round(b));
      rgba[idx + 3] = 255;
    }
  }

  // Stamp supersampled 68x68 CapInk squircle mark at (108, 104)
  const logoSize = 68;
  const logoRgba = renderSupersampled(logoSize, sampleCapInkSquircle);
  for (let ly = 0; ly < logoSize; ly++) {
    for (let lx = 0; lx < logoSize; lx++) {
      const si = (ly * logoSize + lx) * 4;
      const a = logoRgba[si + 3] / 255;
      if (a <= 0) continue;
      const di = ((104 + ly) * W + (108 + lx)) * 4;
      rgba[di] = Math.round(lerp(rgba[di], logoRgba[si], a));
      rgba[di + 1] = Math.round(lerp(rgba[di + 1], logoRgba[si + 1], a));
      rgba[di + 2] = Math.round(lerp(rgba[di + 2], logoRgba[si + 2], a));
    }
  }

  // Crisp bitmap typography on OG card
  drawTextRaster(rgba, W, H, "CapInk", 196, 118, 5, [248, 250, 252]);
  drawTextRaster(rgba, W, H, "capink.pro", 412, 128, 3, [147, 180, 255]);
  drawTextRaster(rgba, W, H, "Annotate your screen at 240Hz+.", 112, 214, 5, [248, 250, 252]);
  drawTextRaster(rgba, W, H, "Zero WebView overhead.", 112, 274, 5, [147, 180, 255]);
  drawTextRaster(
    rgba,
    W,
    H,
    "Direct2D GPU | Stealth OBS Toolbar | Win macOS Linux",
    112,
    348,
    3,
    [203, 213, 225]
  );

  drawTextRaster(rgba, W, H, "< 1 ms p95", 132, 444, 3, [248, 250, 252]);
  drawTextRaster(rgba, W, H, "10k Seg Bench", 132, 476, 2, [148, 163, 184]);

  drawTextRaster(rgba, W, H, "0 Idle CPU", 366, 444, 3, [16, 185, 129]);
  drawTextRaster(rgba, W, H, "256px Dirty Tiles", 366, 476, 2, [148, 163, 184]);

  drawTextRaster(rgba, W, H, "< 2.5 MiB", 604, 444, 3, [34, 211, 238]);
  drawTextRaster(rgba, W, H, "MIT / Apache-2.0", 604, 476, 2, [148, 163, 184]);

  return encodePng(W, H, rgba);
}

// ---------------------------------------------------------------------------
// Master SVGs (Exact 45 deg parallel geometry, zero skew)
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
  <path d="M182 279L233 330L427 136C434 129 434 117 427 110L402 85C395 78 383 78 376 85L182 279Z" fill="url(#capinkNib)"/>
  <path d="M368 144L225 287" stroke="#E0F2FE" stroke-opacity="0.58" stroke-width="11" stroke-linecap="round"/>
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
  <text x="112" y="248" fill="#F8FAFC" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="54" font-weight="800">Annotate your screen at 240Hz+.</text>
  <text x="112" y="314" fill="#93B4FF" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="54" font-weight="800">Zero WebView overhead.</text>
  <text x="112" y="376" fill="#CBD5E1" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="23">Direct2D + DirectWrite + DirectComposition • Stealth OBS Toolbar • x86_64 &amp; ARM64</text>
  <rect x="112" y="432" width="212" height="72" rx="14" fill="#0F172A" stroke="#FFFFFF" stroke-opacity="0.12"/>
  <text x="136" y="466" fill="#F8FAFC" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="24" font-weight="700">&lt; 1 ms p95</text>
  <text x="136" y="490" fill="#94A3B8" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="15">10k Segments Ink Bench</text>
  <rect x="344" y="432" width="214" height="72" rx="14" fill="#0F172A" stroke="#FFFFFF" stroke-opacity="0.12"/>
  <text x="368" y="466" fill="#10B981" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="24" font-weight="700">0 Repaints</text>
  <text x="368" y="490" fill="#94A3B8" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="15">0% Idle CPU (256px Tiles)</text>
  <rect x="578" y="432" width="224" height="72" rx="14" fill="#0F172A" stroke="#FFFFFF" stroke-opacity="0.12"/>
  <text x="602" y="466" fill="#22D3EE" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="24" font-weight="700">&lt; 2.5 MiB</text>
  <text x="602" y="490" fill="#94A3B8" font-family="Inter, system-ui, -apple-system, sans-serif" font-size="15">Win Live GPU • Mac/Linux Core</text>
  <path d="M844 472C890 422 930 492 982 438C1018 400 1052 440 1084 398" stroke="url(#accent)" stroke-width="8" stroke-linecap="round"/>
  <circle cx="1084" cy="398" r="10" fill="#10B981"/>
</svg>
`;

const SD_SVGS = {
  capink: CAPINK_ICON_SVG,
  category: CAPINK_ICON_SVG,
  pen: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M26 112C45 125 63 98 89 109" stroke="#10B981" stroke-width="8" stroke-linecap="round"/><path d="M51 78L66 93L113 46L98 31L51 78Z" fill="#4F7CFF"/><path d="M51 78L66 93L41 103L51 78Z" fill="#F8FAFC"/></svg>`,
  highlighter: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M32 106H112" stroke="#FACC15" stroke-width="9" stroke-linecap="round"/><path d="M78 34L100 56L65 91L43 69L78 34Z" fill="#F59E0B"/><path d="M43 69L65 91" stroke="#F8FAFC" stroke-width="5" stroke-linecap="round"/></svg>`,
  eraser: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M32 106H112" stroke="#94A3B8" stroke-width="6" stroke-linecap="round"/><path d="M75 36L104 65L72 97L43 68L75 36Z" stroke="#F8FAFC" stroke-width="7" stroke-linejoin="round"/><path d="M55 56L84 85" stroke="#F43F5E" stroke-width="6"/></svg>`,
  arrow: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M35 109L107 37" stroke="#F8FAFC" stroke-width="8" stroke-linecap="round"/><path d="M69 37H107V75" stroke="#4F7CFF" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/></svg>`,
  laser: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><circle cx="72" cy="72" r="16" fill="#F43F5E"/><path d="M72 23V43M72 101V121M23 72H43M101 72H121M37 37L52 52M92 92L107 107M107 37L92 52M52 92L37 107" stroke="#F8FAFC" stroke-width="6" stroke-linecap="round"/></svg>`,
  spotlight: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><circle cx="72" cy="72" r="42" stroke="#38BDF8" stroke-width="7"/><circle cx="72" cy="72" r="20" fill="#F59E0B"/></svg>`,
  clear: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M60 34H84" stroke="#F43F5E" stroke-width="7" stroke-linecap="round"/><path d="M40 45H104" stroke="#F8FAFC" stroke-width="7" stroke-linecap="round"/><rect x="48" y="49" width="48" height="60" rx="8" stroke="#F8FAFC" stroke-width="6"/><path d="M62 63V98M82 63V98" stroke="#F43F5E" stroke-width="6" stroke-linecap="round"/></svg>`,
  undo: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M104 95C106 55 64 46 40 69" stroke="#F8FAFC" stroke-width="8" stroke-linecap="round"/><path d="M38 49V72H61" stroke="#4F7CFF" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/></svg>`,
  redo: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M40 95C38 55 80 46 104 69" stroke="#F8FAFC" stroke-width="8" stroke-linecap="round"/><path d="M106 49V72H83" stroke="#4F7CFF" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/></svg>`,
  whiteboard: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><rect x="28" y="36" width="88" height="60" rx="8" fill="#F1F5F9" stroke="#4F7CFF" stroke-width="7"/><path d="M46 63H89" stroke="#0F172A" stroke-width="7" stroke-linecap="round"/><path d="M55 96L45 117M89 96L99 117" stroke="#94A3B8" stroke-width="7" stroke-linecap="round"/></svg>`,
  blackboard: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><rect x="28" y="36" width="88" height="60" rx="8" fill="#121A2A" stroke="#4F7CFF" stroke-width="7"/><path d="M46 63H84" stroke="#F8FAFC" stroke-width="7" stroke-linecap="round"/><path d="M55 96L45 117M89 96L99 117" stroke="#94A3B8" stroke-width="7" stroke-linecap="round"/></svg>`,
  freeze: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M72 32V112M37 52L107 92M107 52L37 92" stroke="#F59E0B" stroke-width="7" stroke-linecap="round"/><circle cx="72" cy="72" r="12" fill="#F8FAFC"/></svg>`,
  stealth: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M28 72C42 46 102 46 116 72C102 98 42 98 28 72Z" stroke="#93B4FF" stroke-width="7" stroke-linejoin="round"/><circle cx="72" cy="72" r="11" fill="#22D3EE"/><path d="M36 108L108 36" stroke="#10B981" stroke-width="8" stroke-linecap="round"/></svg>`,
  clickthrough: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M49 35V101L66 84L92 81L49 35Z" fill="#38BDF8"/><path d="M69 82L86 111" stroke="#F8FAFC" stroke-width="8" stroke-linecap="round"/></svg>`,
  togglefill: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><rect x="40" y="40" width="46" height="46" rx="6" fill="#4F7CFF"/><rect x="58" y="58" width="46" height="46" rx="6" stroke="#F8FAFC" stroke-width="6"/></svg>`,
  strokestyle: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M34 49H110" stroke="#F8FAFC" stroke-width="7" stroke-linecap="round"/><path d="M34 72H63M81 72H110" stroke="#22D3EE" stroke-width="7" stroke-linecap="round"/><circle cx="37" cy="95" r="5" fill="#10B981"/><circle cx="60" cy="95" r="5" fill="#10B981"/><circle cx="84" cy="95" r="5" fill="#10B981"/><circle cx="107" cy="95" r="5" fill="#10B981"/></svg>`,
  savepng: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><rect x="34" y="40" width="76" height="69" rx="10" stroke="#F8FAFC" stroke-width="7"/><path d="M72 37V84M56 68L72 84L88 68" stroke="#10B981" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/></svg>`,
  redact: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><rect x="32" y="40" width="80" height="64" rx="8" fill="#1E293B" stroke="#F8FAFC" stroke-width="6"/><rect x="42" y="50" width="18" height="18" rx="3" fill="#94A3B8"/><rect x="63" y="50" width="18" height="18" rx="3" fill="#4F7CFF"/><rect x="84" y="50" width="18" height="18" rx="3" fill="#94A3B8"/><rect x="42" y="72" width="18" height="18" rx="3" fill="#4F7CFF"/><rect x="63" y="72" width="18" height="18" rx="3" fill="#F8FAFC"/><rect x="84" y="72" width="18" height="18" rx="3" fill="#4F7CFF"/></svg>`,
  timer: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M58 30H86" stroke="#F8FAFC" stroke-width="8" stroke-linecap="round"/><circle cx="72" cy="78" r="38" stroke="#22D3EE" stroke-width="8"/><path d="M72 54V78L92 88" stroke="#10B981" stroke-width="8" stroke-linecap="round" stroke-linejoin="round"/></svg>`,
  loupe: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><circle cx="62" cy="62" r="30" stroke="#38BDF8" stroke-width="8"/><path d="M50 62H74M62 50V74" stroke="#F8FAFC" stroke-width="7" stroke-linecap="round"/><path d="M84 84L110 110" stroke="#4F7CFF" stroke-width="11" stroke-linecap="round"/></svg>`,
  rainbow: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><path d="M26 94A46 46 0 0 1 118 94" stroke="#F43F5E" stroke-width="8" stroke-linecap="round"/><path d="M38 94A34 34 0 0 1 106 94" stroke="#F59E0B" stroke-width="8" stroke-linecap="round"/><path d="M50 94A22 22 0 0 1 94 94" stroke="#10B981" stroke-width="8" stroke-linecap="round"/><path d="M62 94A10 10 0 0 1 82 94" stroke="#38BDF8" stroke-width="8" stroke-linecap="round"/></svg>`,
  widthdown: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><circle cx="52" cy="72" r="20" fill="#F8FAFC"/><path d="M84 72H112" stroke="#38BDF8" stroke-width="10" stroke-linecap="round"/></svg>`,
  widthup: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 144 144" fill="none"><rect width="144" height="144" rx="26" fill="#0B1120"/><circle cx="49" cy="72" r="30" fill="#4F7CFF"/><path d="M86 72H116M101 57V87" stroke="#F8FAFC" stroke-width="10" stroke-linecap="round"/></svg>`,
};

// ---------------------------------------------------------------------------
// Generate & Verify All Assets
// ---------------------------------------------------------------------------
const PNG_MAGIC = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

function sha256(buf) {
  return crypto.createHash("sha256").update(buf).digest("hex");
}

function pngCanonicalDigest(buf) {
  if (buf.length < 8 || !buf.subarray(0, 8).equals(PNG_MAGIC)) {
    throw new Error("invalid PNG signature");
  }
  let off = 8;
  let ihdr = null;
  const idats = [];
  while (off + 8 <= buf.length) {
    const len = buf.readUInt32BE(off);
    const type = buf.subarray(off + 4, off + 8).toString("ascii");
    if (off + 12 + len > buf.length) {
      throw new Error(`truncated PNG chunk ${type}`);
    }
    const data = buf.subarray(off + 8, off + 8 + len);
    const storedCrc = buf.readUInt32BE(off + 8 + len);
    const computedCrc = crc32(buf.subarray(off + 4, off + 8 + len));
    if (storedCrc !== computedCrc) {
      throw new Error(`bad CRC32 in PNG chunk ${type}`);
    }
    if (type === "IHDR") ihdr = data;
    if (type === "IDAT") idats.push(data);
    off += 12 + len;
    if (type === "IEND") {
      const scanlines = zlib.inflateSync(Buffer.concat(idats));
      if (!ihdr || idats.length === 0) {
        throw new Error("PNG missing IHDR or IDAT");
      }
      return crypto.createHash("sha256").update("png:").update(ihdr).update(scanlines).digest("hex");
    }
  }
  throw new Error("PNG missing IEND");
}

function icoCanonicalDigest(buf) {
  if (buf.length < 6) {
    throw new Error("invalid ICO header");
  }
  const count = buf.readUInt16LE(4);
  if (buf.length < 6 + count * 16) {
    throw new Error("truncated ICO directory");
  }
  const h = crypto.createHash("sha256").update("ico:").update(String(count));
  for (let i = 0; i < count; i++) {
    const entryOff = 6 + i * 16;
    const width = buf[entryOff];
    const height = buf[entryOff + 1];
    const size = buf.readUInt32LE(entryOff + 8);
    const offset = buf.readUInt32LE(entryOff + 12);
    if (offset + size > buf.length) {
      throw new Error(`truncated ICO frame ${i}`);
    }
    const frame = buf.subarray(offset, offset + size);
    const frameDigest =
      frame.length >= 8 && frame.subarray(0, 8).equals(PNG_MAGIC)
        ? pngCanonicalDigest(frame)
        : sha256(frame);
    h.update(`|${width}x${height}:${frameDigest}`);
  }
  return h.digest("hex");
}

function icnsCanonicalDigest(buf) {
  if (buf.length < 8 || buf.subarray(0, 4).toString("ascii") !== "icns") {
    throw new Error("invalid ICNS header");
  }
  const totalLen = buf.readUInt32BE(4);
  if (totalLen > buf.length) {
    throw new Error("truncated ICNS payload");
  }
  const h = crypto.createHash("sha256").update("icns:");
  let off = 8;
  while (off + 8 <= totalLen) {
    const type = buf.subarray(off, off + 4).toString("ascii");
    const size = buf.readUInt32BE(off + 4);
    if (size < 8 || off + size > totalLen) {
      throw new Error(`truncated ICNS block ${type}`);
    }
    const payload = buf.subarray(off + 8, off + size);
    const blockDigest =
      payload.length >= 8 && payload.subarray(0, 8).equals(PNG_MAGIC)
        ? pngCanonicalDigest(payload)
        : sha256(payload);
    h.update(`|${type}:${blockDigest}`);
    off += size;
  }
  return h.digest("hex");
}

function assetDigest(relPath, buf) {
  if (relPath.endsWith(".png")) return pngCanonicalDigest(buf);
  if (relPath.endsWith(".ico")) return icoCanonicalDigest(buf);
  if (relPath.endsWith(".icns")) return icnsCanonicalDigest(buf);
  return sha256(buf);
}

function buildIconAssets() {
  const assets = new Map();
  const emitAsset = (relPath, content) => {
    assets.set(
      relPath,
      Buffer.isBuffer(content) ? content : Buffer.from(content, "utf8")
    );
  };

  emitAsset("assets/icons/capink-icon.svg", CAPINK_ICON_SVG);
  emitAsset("web/site/public/favicon.svg", CAPINK_ICON_SVG);
  emitAsset("web/site/public/og-preview.svg", OG_PREVIEW_SVG);
  emitAsset("web/site/public/og-preview.png", renderOgPreviewPng());

  const APP_SIZES = [16, 24, 32, 48, 64, 128, 180, 256, 512, 1024];
  const pngBySize = new Map();
  const rgbaBySize = new Map();
  for (const size of APP_SIZES) {
    const rgba = renderSupersampled(size, sampleCapInkSquircle);
    const png = encodePng(size, size, rgba);
    rgbaBySize.set(size, rgba);
    pngBySize.set(size, png);
    if (size !== 180) {
      emitAsset(`assets/icons/capink-${size}.png`, png);
    }
  }
  emitAsset("web/site/public/apple-touch-icon.png", pngBySize.get(180));

  const icoSizes = [16, 24, 32, 48, 64, 256];
  const icoBuf = buildIco(
    icoSizes.map((size) => ({
      size,
      png: pngBySize.get(size),
      rgba: rgbaBySize.get(size),
    }))
  );
  emitAsset("assets/icons/capink.ico", icoBuf);
  // The site favicon only needs the small browser frames; shipping the full 256px app ICO made it
  // ~32x the SVG already served and a byte-identical duplicate of assets/icons/capink.ico.
  const faviconBuf = buildIco(
    [16, 32, 48].map((size) => ({
      size,
      png: pngBySize.get(size),
      rgba: rgbaBySize.get(size),
    }))
  );
  emitAsset("web/site/public/favicon.ico", faviconBuf);

  emitAsset(
    "assets/icons/capink.icns",
    buildIcns([
      { type: "icp4", png: pngBySize.get(16) },
      { type: "icp5", png: pngBySize.get(32) },
      { type: "ic11", png: pngBySize.get(32) },
      { type: "ic12", png: pngBySize.get(64) },
      { type: "ic07", png: pngBySize.get(128) },
      { type: "ic13", png: pngBySize.get(256) },
      { type: "ic08", png: pngBySize.get(256) },
      { type: "ic14", png: pngBySize.get(512) },
      { type: "ic09", png: pngBySize.get(512) },
      { type: "ic10", png: pngBySize.get(1024) },
    ])
  );

  const sdGlyphs = {
    capink: (px, u, v, aa, mask) => {
      const c = sampleCapInkSquircle(u, v, aa, 144);
      overPremul(px, c[0], c[1], c[2], c[3] * mask);
    },
    category: (px, u, v, aa, mask) => {
      const c = sampleCapInkSquircle(u, v, aa, 56);
      overPremul(px, c[0], c[1], c[2], c[3] * mask);
    },
    pen: glyphPen,
    highlighter: glyphHighlighter,
    eraser: glyphEraser,
    arrow: glyphArrow,
    laser: glyphLaser,
    spotlight: glyphSpotlight,
    clear: glyphClear,
    undo: glyphUndo,
    redo: glyphRedo,
    whiteboard: glyphWhiteboard,
    blackboard: glyphBlackboard,
    freeze: glyphFreeze,
    stealth: glyphStealth,
    clickthrough: glyphClickThrough,
    togglefill: glyphToggleFill,
    strokestyle: glyphStrokeStyle,
    savepng: glyphSavePng,
    redact: glyphRedact,
    timer: glyphTimer,
    loupe: glyphLoupe,
    rainbow: glyphRainbow,
    widthdown: glyphWidthDown,
    widthup: glyphWidthUp,
  };

  for (const [name, fn] of Object.entries(sdGlyphs)) {
    emitAsset(`${STREAMDECK_REL}/${name}.svg`, SD_SVGS[name]);
    if (name === "capink") {
      emitAsset(`${STREAMDECK_REL}/capink.png`, pngBySize.get(256));
      emitAsset(`${STREAMDECK_REL}/capink@2x.png`, pngBySize.get(512));
      continue;
    }
    if (name === "category") {
      const png28 = encodePng(
        28,
        28,
        renderSupersampled(28, (u, v, aa) => sampleCapInkSquircle(u, v, aa, 28))
      );
      const png56 = encodePng(
        56,
        56,
        renderSupersampled(56, (u, v, aa) => sampleCapInkSquircle(u, v, aa, 56))
      );
      emitAsset(`${STREAMDECK_REL}/category.png`, png28);
      emitAsset(`${STREAMDECK_REL}/category@2x.png`, png56);
      continue;
    }

    const key72 = encodePng(
      72,
      72,
      renderSupersampled(72, (u, v, aa) => sampleStreamDeckTile(u, v, aa, fn))
    );
    const key144 = encodePng(
      144,
      144,
      renderSupersampled(144, (u, v, aa) => sampleStreamDeckTile(u, v, aa, fn))
    );
    const act20 = encodePng(
      20,
      20,
      renderSupersampled(20, (u, v, aa) => sampleStreamDeckTile(u, v, aa, fn))
    );
    const act40 = encodePng(
      40,
      40,
      renderSupersampled(40, (u, v, aa) => sampleStreamDeckTile(u, v, aa, fn))
    );
    emitAsset(`${STREAMDECK_REL}/${name}.png`, key72);
    emitAsset(`${STREAMDECK_REL}/${name}@2x.png`, key144);
    emitAsset(`${STREAMDECK_REL}/${name}-action.png`, act20);
    emitAsset(`${STREAMDECK_REL}/${name}-action@2x.png`, act40);
  }

  return assets;
}

function generateIconAssets(rootDir = ROOT, assets = buildIconAssets()) {
  for (const [relPath, buf] of assets) {
    const absPath = path.join(rootDir, relPath);
    fs.mkdirSync(path.dirname(absPath), { recursive: true });
    fs.writeFileSync(absPath, buf);
  }
  return assets.size;
}

function checkIconAssets(rootDir = ROOT, assets = buildIconAssets()) {
  const mismatches = [];

  for (const [relPath, expectedBuf] of assets) {
    const absPath = path.join(rootDir, relPath);
    const expectedHash = assetDigest(relPath, expectedBuf);
    if (!fs.existsSync(absPath)) {
      mismatches.push({ path: relPath, reason: "missing", expected: expectedHash, actual: null });
      continue;
    }
    let actualHash;
    try {
      actualHash = assetDigest(relPath, fs.readFileSync(absPath));
    } catch (err) {
      mismatches.push({
        path: relPath,
        reason: `invalid_asset: ${err.message}`,
        expected: expectedHash,
        actual: "INVALID",
      });
      continue;
    }
    if (actualHash !== expectedHash) {
      mismatches.push({ path: relPath, reason: "diverged", expected: expectedHash, actual: actualHash });
    }
  }

  for (const [srcRel, dstRel] of MIRRORED_PAIRS) {
    const srcAbs = path.join(rootDir, srcRel);
    const dstAbs = path.join(rootDir, dstRel);
    if (!fs.existsSync(srcAbs) || !fs.existsSync(dstAbs)) {
      mismatches.push({
        path: `${srcRel} != ${dstRel}`,
        reason: "mirror_missing",
        expected: fs.existsSync(srcAbs) ? sha256(fs.readFileSync(srcAbs)) : null,
        actual: fs.existsSync(dstAbs) ? sha256(fs.readFileSync(dstAbs)) : null,
      });
      continue;
    }
    const srcHash = sha256(fs.readFileSync(srcAbs));
    const dstHash = sha256(fs.readFileSync(dstAbs));
    if (srcHash !== dstHash) {
      mismatches.push({
        path: `${srcRel} != ${dstRel}`,
        reason: "mirror_diverged",
        expected: srcHash,
        actual: dstHash,
      });
    }
  }

  return { ok: mismatches.length === 0, count: assets.size, mismatches };
}

function main() {
  const args = new Set(process.argv.slice(2));
  if (args.has("--check")) {
    const result = checkIconAssets(ROOT);
    if (!result.ok) {
      for (const m of result.mismatches) {
        console.error(
          `ERROR: ${m.path} (${m.reason}) expected=${m.expected} actual=${m.actual ?? "MISSING"}`
        );
      }
      process.exit(1);
    }
    console.log(
      `ICONS_CHECK_OK: ${result.count} generated assets verified (pixel/SVG parity + ${MIRRORED_PAIRS.length} byte-identical mirrors)`
    );
    return;
  }

  const count = generateIconAssets(ROOT);
  console.log(
    `Generated ${count} CapInk icons cleanly in assets/icons, Stream Deck plugin, and web/site/public.`
  );
}

const isDirectRun =
  process.argv[1] !== undefined && path.resolve(process.argv[1]) === __filename;

if (isDirectRun) {
  main();
}

export { MIRRORED_PAIRS, assetDigest, buildIconAssets, checkIconAssets, generateIconAssets };
