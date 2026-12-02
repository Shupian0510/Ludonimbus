#!/usr/bin/env node
// Ludonimbus's brand files from one definition (docs/ui-design.md §1): the
// 16 × 16 pixel cloud with its star, on the dark tile for the large icon and
// alone (with its dark outline) for the small one, plus a pixel wordmark for
// Steam's images. PNG, ICO and ICNS are encoded here with Node's zlib only,
// and the pixels are drawn by exact area coverage, so every size stays
// crisp; nothing is resampled.
//
//   node scripts/brand-assets.mjs
//
// Writes:
//   app/public/app-icon.svg, app-icon-small.svg     the large and the small icon (UI)
//   website/public/app-icon.svg, favicon.ico
//   app/src-tauri/icons/*                           the app's icons (ICO: 16–32 small, 48+ large), tray
//   app/src-tauri/steam-art/*                       Ludonimbus's own Steam images (cover, wide, hero, logo, icon)
//   app/src/brand/wordmark.ts                       the wordmark as an SVG path, for the app's pages (Wordmark.tsx)
//   website/public/logo-light.svg, logo-dark.svg    the site's logo: the small icon and the wordmark
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { deflateSync } from "node:zlib";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const out = (rel, data) => {
  const p = join(root, rel);
  mkdirSync(dirname(p), { recursive: true });
  writeFileSync(p, data);
  console.log("  " + rel);
};

// --- The mark -----------------------------------------------------------------

const COLORS = { o: "#0b2f4e", w: "#e0f2fe", l: "#7dd3fc", b: "#38bdf8", d: "#0284c7", y: "#fbbf24", s: "#fffbeb" };

/** The 16 × 16 grid: three round puffs, a dark outline, a four-point star. */
function grid() {
  const top = { 1: 7, 2: 6, 3: 6, 4: 7, 5: 4, 6: 3, 7: 3, 8: 3, 9: 3, 10: 4, 11: 6, 12: 5, 13: 5, 14: 6 };
  const bottom = { 1: 10, 14: 10 };
  const shine = new Set(["6,4", "7,4", "2,7", "12,6"]);
  const g = Array.from({ length: 16 }, () => Array(16).fill("."));
  const inside = (c, r) => top[c] !== undefined && r >= top[c] && r <= (bottom[c] ?? 11);
  for (let c = 0; c < 16; c++)
    for (let r = 0; r < 16; r++) {
      if (!inside(c, r)) continue;
      let k = "b";
      if (r === top[c]) k = "l";
      if (shine.has(`${c},${r}`)) k = "w";
      if (r === (bottom[c] ?? 11) || c === 14) k = "d";
      g[r][c] = k;
    }
  for (let r = 0; r < 16; r++)
    for (let c = 0; c < 16; c++) {
      if (g[r][c] !== ".") continue;
      if ([[1, 0], [-1, 0], [0, 1], [0, -1]].some(([dc, dr]) => inside(c + dc, r + dr))) g[r][c] = "o";
    }
  for (const [c, r, k] of [[14, 1, "y"], [13, 2, "y"], [14, 2, "s"], [15, 2, "y"], [14, 3, "y"]]) g[r][c] = k;
  return [g[15], ...g.slice(0, 15)]; // one row down: centred vertically
}
const GRID = grid();

/** Runs of one color per row, as rectangles in grid units. */
function runs() {
  const rects = [];
  for (let r = 0; r < 16; r++) {
    let c = 0;
    while (c < 16) {
      const k = GRID[r][c];
      if (k === ".") {
        c++;
        continue;
      }
      let e = c;
      while (e + 1 < 16 && GRID[r][e + 1] === k) e++;
      rects.push({ x: c, y: r, w: e - c + 1, h: 1, color: COLORS[k] });
      c = e + 1;
    }
  }
  return rects;
}
const RUNS = runs();

// --- The wordmark: a 5 × 7 pixel font for the letters it needs ------------------

const FONT = {
  L: ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
  u: [".....", ".....", "#...#", "#...#", "#...#", "#..##", ".##.#"],
  d: ["....#", "....#", ".####", "#...#", "#...#", "#..##", ".##.#"],
  o: [".....", ".....", ".###.", "#...#", "#...#", "#...#", ".###."],
  n: [".....", ".....", "#.##.", "##..#", "#...#", "#...#", "#...#"],
  i: ["#", ".", "#", "#", "#", "#", "#"],
  m: [".....", ".....", "##.#.", "#.#.#", "#.#.#", "#.#.#", "#.#.#"],
  b: ["#....", "#....", "#.##.", "##..#", "#...#", "#...#", "####."],
  s: [".....", ".....", ".####", "#....", ".###.", "....#", "####."],
};
const WORD = "Ludonimbus";
/** The wordmark's cells, and its width in cells (7 high). */
function wordCells() {
  const cells = [];
  let x = 0;
  for (const ch of WORD) {
    const rows = FONT[ch];
    rows.forEach((row, y) => [...row].forEach((v, dx) => v === "#" && cells.push([x + dx, y])));
    x += rows[0].length + 1;
  }
  return { cells, width: x - 1 };
}
const WORDMARK = wordCells();

// --- Drawing ------------------------------------------------------------------

const hex = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);

function canvas(w, h) {
  return { w, h, px: new Float64Array(w * h * 4) };
}

/** Source-over one color with coverage `a` at pixel (x, y). */
function blend(c, x, y, rgb, a) {
  if (a <= 0 || x < 0 || y < 0 || x >= c.w || y >= c.h) return;
  const i = (y * c.w + x) * 4;
  const da = c.px[i + 3];
  const oa = a + da * (1 - a);
  for (let k = 0; k < 3; k++) c.px[i + k] = oa > 0 ? (rgb[k] * a + c.px[i + k] * da * (1 - a)) / oa : 0;
  c.px[i + 3] = oa;
}

/** An axis-aligned rectangle by exact area coverage. */
function rect(c, x0, y0, w, h, rgb, alpha = 1) {
  const x1 = x0 + w,
    y1 = y0 + h;
  for (let y = Math.max(0, Math.floor(y0)); y < Math.min(c.h, Math.ceil(y1)); y++) {
    const cy = Math.min(y + 1, y1) - Math.max(y, y0);
    for (let x = Math.max(0, Math.floor(x0)); x < Math.min(c.w, Math.ceil(x1)); x++) {
      const cx = Math.min(x + 1, x1) - Math.max(x, x0);
      if (cx > 0 && cy > 0) blend(c, x, y, rgb, cx * cy * alpha);
    }
  }
}

/** Fill where `inside(x, y)` holds (4 × 4 samples a pixel), colored by `color(x, y)`. */
function shape(c, inside, color, box = [0, 0, c.w, c.h]) {
  const [bx, by, bw, bh] = box.map(Math.round);
  for (let y = Math.max(0, by); y < Math.min(c.h, by + bh); y++)
    for (let x = Math.max(0, bx); x < Math.min(c.w, bx + bw); x++) {
      let n = 0;
      for (let sy = 0; sy < 4; sy++) for (let sx = 0; sx < 4; sx++) if (inside(x + (sx + 0.5) / 4, y + (sy + 0.5) / 4)) n++;
      if (n) {
        const [rgb, a] = color(x + 0.5, y + 0.5);
        blend(c, x, y, rgb, (n / 16) * a);
      }
    }
}

const inRoundRect = (x0, y0, size, r) => (x, y) => {
  if (x < x0 || y < y0 || x > x0 + size || y > y0 + size) return false;
  const cx = Math.min(Math.max(x, x0 + r), x0 + size - r);
  const cy = Math.min(Math.max(y, y0 + r), y0 + size - r);
  return (x - cx) ** 2 + (y - cy) ** 2 <= r * r;
};

/** The dark tile of the large icon, in a square of side `s` at (ox, oy). */
function tile(c, ox, oy, s) {
  const k = s / 512;
  const stops = [
    [0, hex("#1c2638")],
    [0.55, hex("#111621")],
    [1, hex("#0a0c12")],
  ];
  const radial = (x, y) => {
    const t = Math.min(1, Math.hypot((x - ox) / s - 0.34, (y - oy) / s - 0.16) / 0.92);
    const j = t <= 0.55 ? 0 : 1;
    return [mix(stops[j][1], stops[j + 1][1], (t - stops[j][0]) / (stops[j + 1][0] - stops[j][0])), 1];
  };
  const outer = inRoundRect(ox + 16 * k, oy + 16 * k, 480 * k, 112 * k);
  shape(c, outer, radial, [ox, oy, s, s]);
  // The rim: a 4-unit band inside the edge, sky blue to amber along the diagonal.
  const inner = inRoundRect(ox + 20 * k, oy + 20 * k, 472 * k, 108 * k);
  const rim = [
    [0, hex("#7dd3fc"), 0.3],
    [0.5, hex("#38bdf8"), 0.06],
    [1, hex("#f59e0b"), 0.16],
  ];
  shape(
    c,
    (x, y) => outer(x, y) && !inner(x, y),
    (x, y) => {
      const t = Math.min(1, Math.max(0, ((x - ox) / s + (y - oy) / s) / 2));
      const j = t <= 0.5 ? 0 : 1;
      const u = (t - rim[j][0]) / 0.5;
      return [mix(rim[j][1], rim[j + 1][1], u), rim[j][2] + (rim[j + 1][2] - rim[j][2]) * u];
    },
    [ox, oy, s, s],
  );
}

/** The mark with cells of `cell` pixels, its grid's corner at (ox, oy). */
function mark(c, ox, oy, cell, rows = [0, 16]) {
  for (const r of RUNS) if (r.y >= rows[0] && r.y < rows[1]) rect(c, ox + r.x * cell, oy + (r.y - rows[0]) * cell, r.w * cell, r.h * cell, hex(r.color));
}

/** The wordmark with cells of `cell` pixels at (ox, oy). */
function word(c, ox, oy, cell, color = "#e0f2fe", shadow = "#0b2f4e") {
  const off = Math.max(1, Math.round(cell / 3));
  for (const [x, y] of WORDMARK.cells) rect(c, ox + x * cell + off, oy + y * cell + off, cell, cell, hex(shadow), 0.9);
  for (const [x, y] of WORDMARK.cells) rect(c, ox + x * cell, oy + y * cell, cell, cell, hex(color));
}

/** The night sky of Steam's images: a vertical gradient with pixel stars. */
function sky(c, stars = true) {
  const a = hex("#0a1222"),
    b = hex("#101b33");
  for (let y = 0; y < c.h; y++) {
    const rgb = mix(a, b, y / Math.max(1, c.h - 1));
    for (let x = 0; x < c.w; x++) blend(c, x, y, rgb, 1);
  }
  if (!stars) return;
  // Fixed places (as fractions), so every image has the same sky.
  const STARS = [[0.61, 0.19], [0.74, 0.15], [0.885, 0.26], [0.81, 0.48], [0.96, 0.42], [0.53, 0.35], [0.68, 0.76], [0.92, 0.84], [0.49, 0.84], [0.84, 0.1], [0.12, 0.12], [0.27, 0.07], [0.06, 0.55], [0.2, 0.9], [0.35, 0.62]];
  const unit = Math.max(2, Math.round(Math.min(c.w, c.h) / 120));
  STARS.forEach(([fx, fy], i) => rect(c, Math.round(fx * c.w), Math.round(fy * c.h), unit * (i % 3 ? 1 : 2), unit * (i % 3 ? 1 : 2), hex("#e0f2fe"), i % 2 ? 0.45 : 0.8));
}

// --- Encoding -----------------------------------------------------------------

const CRC = new Uint32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (buf) => {
  let c = 0xffffffff;
  for (const b of buf) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};

function png(c) {
  const raw = Buffer.alloc((c.w * 4 + 1) * c.h);
  for (let y = 0; y < c.h; y++) {
    raw[y * (c.w * 4 + 1)] = 0;
    for (let x = 0; x < c.w; x++) {
      const i = (y * c.w + x) * 4;
      const o = y * (c.w * 4 + 1) + 1 + x * 4;
      for (let k = 0; k < 4; k++) raw[o + k] = Math.round(Math.min(1, Math.max(0, c.px[i + k])) * 255);
    }
  }
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body));
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(c.w, 0);
  ihdr.writeUInt32BE(c.h, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
}

/** An ICO of PNG images (Windows Vista and later read them at every size). */
function ico(images) {
  const head = Buffer.alloc(6 + 16 * images.length);
  head.writeUInt16LE(0, 0);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(images.length, 4);
  let offset = head.length;
  images.forEach(({ size, data }, i) => {
    const e = 6 + 16 * i;
    head[e] = size >= 256 ? 0 : size;
    head[e + 1] = size >= 256 ? 0 : size;
    head.writeUInt16LE(1, e + 4); // planes
    head.writeUInt16LE(32, e + 6); // bits per pixel
    head.writeUInt32LE(data.length, e + 8);
    head.writeUInt32LE(offset, e + 12);
    offset += data.length;
  });
  return Buffer.concat([head, ...images.map((i) => i.data)]);
}

/** An ICNS of PNG images (`ic07` 128 … `ic10` 1024). */
function icns(images) {
  const parts = images.map(({ type, data }) => {
    const h = Buffer.alloc(8);
    h.write(type, 0, "ascii");
    h.writeUInt32BE(data.length + 8, 4);
    return Buffer.concat([h, data]);
  });
  const h = Buffer.alloc(8);
  h.write("icns", 0, "ascii");
  h.writeUInt32BE(8 + parts.reduce((n, p) => n + p.length, 0), 4);
  return Buffer.concat([h, ...parts]);
}

// --- The images ---------------------------------------------------------------

/** The large icon: the tile and the mark (cells of 24 in 512). */
function large(s) {
  const c = canvas(s, s);
  tile(c, 0, 0, s);
  mark(c, (64 * s) / 512, (64 * s) / 512, (24 * s) / 512);
  return c;
}

/** The small icon: the mark alone, filling the square (16 to 32 px). */
function small(s) {
  const c = canvas(s, s);
  mark(c, 0, 0, s / 16);
  return c;
}

/** Steam's capsules: sky, the mark and the wordmark under it. */
function capsule(w, h) {
  const c = canvas(w, h);
  sky(c);
  const cell = Math.floor(Math.min(w / 16 / 1.6, (h * 0.5) / 12));
  const markW = 16 * cell,
    markH = 12 * cell; // the mark's visible rows: 2 to 13
  const wcell = Math.max(2, Math.floor((w * 0.62) / WORDMARK.width));
  const wordW = WORDMARK.width * wcell,
    wordH = 7 * wcell;
  const gap = Math.round(cell * 1.2);
  const top = Math.round((h - markH - gap - wordH) / 2);
  mark(c, Math.round((w - markW) / 2), top, cell, [2, 14]);
  word(c, Math.round((w - wordW) / 2), top + markH + gap, wcell);
  return c;
}

/** Steam's hero: the sky with two faint clouds, no text (Steam lays the logo on it). */
function hero(w, h) {
  const c = canvas(w, h);
  sky(c);
  const faint = (ox, oy, cell, alpha) => {
    for (const r of RUNS) rect(c, ox + r.x * cell, oy + r.y * cell, r.w * cell, cell, hex(r.color), alpha);
  };
  faint(Math.round(w * 0.645), Math.round(h * 0.24), Math.round(h / 28), 0.18);
  faint(Math.round(w * 0.82), Math.round(h * 0.53), Math.round(h / 44), 0.12);
  return c;
}

/** Steam's logo: the mark and the wordmark side by side, on nothing. */
function logo() {
  const cell = 10,
    wcell = 12;
  const markW = 16 * cell,
    markH = 12 * cell,
    wordW = WORDMARK.width * wcell,
    wordH = 7 * wcell;
  const gap = 36;
  const c = canvas(markW + gap + wordW + 8, markH + 8);
  mark(c, 0, 0, cell, [2, 14]);
  word(c, markW + gap, Math.round((markH - wordH) / 2), wcell);
  return c;
}

// --- SVG versions for the UI --------------------------------------------------

const svgRects = (cell, ox, oy) => RUNS.map((r) => `<rect x="${ox + r.x * cell}" y="${oy + r.y * cell}" width="${r.w * cell}" height="${cell}" fill="${r.color}"/>`).join("");
const LARGE_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" shape-rendering="crispEdges"><defs>
  <radialGradient id="tile" cx="34%" cy="16%" r="92%"><stop offset="0" stop-color="#1c2638"/><stop offset="0.55" stop-color="#111621"/><stop offset="1" stop-color="#0a0c12"/></radialGradient>
  <linearGradient id="rim" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#7dd3fc" stop-opacity="0.30"/><stop offset="0.5" stop-color="#38bdf8" stop-opacity="0.06"/><stop offset="1" stop-color="#f59e0b" stop-opacity="0.16"/></linearGradient>
</defs><g shape-rendering="geometricPrecision"><rect x="16" y="16" width="480" height="480" rx="112" fill="url(#tile)"/><rect x="18" y="18" width="476" height="476" rx="110" fill="none" stroke="url(#rim)" stroke-width="4"/></g>${svgRects(24, 64, 64)}</svg>
`;
const SMALL_SVG = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" shape-rendering="crispEdges">${svgRects(1, 0, 0)}</svg>
`;

/** The wordmark's cells as one SVG path, a cell a unit, each row's runs merged. */
function wordmarkPath() {
  const rows = new Map();
  for (const [x, y] of WORDMARK.cells) {
    if (!rows.has(y)) rows.set(y, []);
    rows.get(y).push(x);
  }
  let d = "";
  for (const [y, xs] of [...rows].sort((a, b) => a[0] - b[0])) {
    xs.sort((a, b) => a - b);
    for (let i = 0; i < xs.length; ) {
      let j = i;
      while (j + 1 < xs.length && xs[j + 1] === xs[j] + 1) j++;
      d += `M${xs[i]} ${y}h${j - i + 1}v1h-${j - i + 1}z`;
      i = j + 1;
    }
  }
  return d;
}
const WORDMARK_PATH = wordmarkPath();
const WORDMARK_TS = `// Generated by scripts/brand-assets.mjs from its 5 × 7 pixel font: don't edit.
/** Ludonimbus's wordmark, a cell a unit (Wordmark.tsx draws it). */
export const WORDMARK = { width: ${WORDMARK.width}, height: 7, path: "${WORDMARK_PATH}" } as const;
`;

/** The site's logo: the small icon and the wordmark beside it, as Steam's logo has them (light letters with their shadow on the dark theme, dark ones on the light). */
function siteLogo(color, shadow) {
  const cell = 2,
    icon = 24,
    gap = 9,
    w = icon + gap + WORDMARK.width * cell + 1,
    oy = (icon - 7 * cell) / 2;
  const word = (fill, dx) => `<path transform="translate(${icon + gap + dx} ${oy + dx}) scale(${cell})" d="${WORDMARK_PATH}" fill="${fill}"/>`;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${icon}" viewBox="0 0 ${w} ${icon}" shape-rendering="crispEdges"><svg width="${icon}" height="${icon}" viewBox="0 0 16 16">${svgRects(1, 0, 0)}</svg>${shadow ? word(shadow, 1) : ""}${word(color, 0)}</svg>
`;
}

// --- Write --------------------------------------------------------------------

console.log("Ludonimbus brand files:");
out("app/public/app-icon.svg", LARGE_SVG);
out("app/public/app-icon-small.svg", SMALL_SVG);
out("website/public/app-icon.svg", LARGE_SVG);
out("app/src/brand/wordmark.ts", WORDMARK_TS);
out("website/public/logo-dark.svg", siteLogo(COLORS.w, COLORS.o));
out("website/public/logo-light.svg", siteLogo(COLORS.o, null));
out("website/public/favicon.ico", ico([16, 32].map((s) => ({ size: s, data: png(small(s)) })).concat([{ size: 48, data: png(large(48)) }])));

const icons = "app/src-tauri/icons/";
for (const s of [32]) out(`${icons}${s}x${s}.png`, png(small(s)));
for (const s of [64, 128]) out(`${icons}${s}x${s}.png`, png(large(s)));
out(`${icons}128x128@2x.png`, png(large(256)));
out(`${icons}icon.png`, png(large(512)));
out(`${icons}tray.png`, png(small(32)));
out(`${icons}icon.ico`, ico([16, 24, 32].map((s) => ({ size: s, data: png(small(s)) })).concat([48, 64, 128, 256].map((s) => ({ size: s, data: png(large(s)) })))));
out(
  `${icons}icon.icns`,
  icns([
    ["ic07", 128],
    ["ic08", 256],
    ["ic09", 512],
    ["ic10", 1024],
  ].map(([type, s]) => ({ type, data: png(large(s)) }))),
);
for (const s of [30, 44, 71, 89, 107, 142, 150, 284, 310]) out(`${icons}Square${s}x${s}Logo.png`, png(s <= 32 ? small(s) : large(s)));
out(`${icons}StoreLogo.png`, png(large(50)));

const steam = "app/src-tauri/steam-art/";
out(`${steam}portrait.png`, png(capsule(600, 900)));
out(`${steam}landscape.png`, png(capsule(920, 430)));
out(`${steam}hero.png`, png(hero(1920, 620)));
out(`${steam}logo.png`, png(logo()));
out(`${steam}icon.png`, png(large(256)));
