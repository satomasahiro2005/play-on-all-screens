// A QR code for one short address. Version 3, level L, one mask: 53 bytes is
// more than any "http://<ip>:<port>/" needs, and that keeps this to a page.
"use strict";

const SIZE = 29, DATA = 55, EC = 15;

const EXP = new Uint8Array(512), LOG = new Uint8Array(256);
for (let i = 0, x = 1; i < 255; i++) { EXP[i] = EXP[i + 255] = x; LOG[x] = i; x <<= 1; if (x > 255) x ^= 0x11d; }
const mul = (a, b) => (a && b ? EXP[LOG[a] + LOG[b]] : 0);

function correction(data) {
  let g = [1];
  for (let i = 0; i < EC; i++) {
    const n = new Array(g.length + 1).fill(0);
    g.forEach((c, k) => { n[k] ^= c; n[k + 1] ^= mul(c, EXP[i]); });
    g = n;
  }
  const r = data.concat(new Array(EC).fill(0));
  for (let i = 0; i < data.length; i++) if (r[i]) { const f = r[i]; g.forEach((c, k) => { r[i + k] ^= mul(c, f); }); }
  return r.slice(data.length);
}

function matrix(text) {
  const bytes = [...Buffer.from(text, "utf8")];
  if (bytes.length > DATA - 2) throw new Error("too long");
  let bits = "0100" + bytes.length.toString(2).padStart(8, "0") + bytes.map((b) => b.toString(2).padStart(8, "0")).join("") + "0000";
  const words = bits.match(/.{8}/g).map((b) => parseInt(b, 2));
  for (let i = 0; words.length < DATA; i++) words.push(i % 2 ? 0x11 : 0xec);
  bits = words.concat(correction(words)).map((b) => b.toString(2).padStart(8, "0")).join("");

  const m = Array.from({ length: SIZE }, () => new Array(SIZE).fill(null));
  const square = (r, c, n, on) => {
    for (let y = -1; y <= n; y++) for (let x = -1; x <= n; x++) if (m[r + y] && m[r + y][c + x] !== undefined) m[r + y][c + x] = on(y, x) ? 1 : 0;
  };
  const finder = (y, x) => y >= 0 && y < 7 && x >= 0 && x < 7 && (y % 6 === 0 || x % 6 === 0 || (y > 1 && y < 5 && x > 1 && x < 5));
  square(0, 0, 7, finder); square(0, SIZE - 7, 7, finder); square(SIZE - 7, 0, 7, finder);
  for (let y = -2; y <= 2; y++) for (let x = -2; x <= 2; x++) m[22 + y][22 + x] = Math.max(Math.abs(y), Math.abs(x)) !== 1 ? 1 : 0;
  for (let i = 8; i < SIZE - 8; i++) m[6][i] = m[i][6] = (i + 1) % 2;
  m[SIZE - 8][8] = 1;
  const format = "111011111000100";          // level L, mask 0
  for (let i = 0; i < 15; i++) {
    const b = +format[i];
    m[8][i < 6 ? i : i < 8 ? i + 1 : SIZE - 15 + i] = b;
    m[i < 7 ? SIZE - 1 - i : i < 9 ? 15 - i : 14 - i][8] = b;
    if (i === 7) m[8][SIZE - 8] = b;         // the one bit both runs share
  }

  let n = 0;
  for (let c = SIZE - 1, up = true; c > 0; c -= 2, up = !up) {
    if (c === 6) c--;
    for (let k = 0; k < SIZE; k++) {
      const r = up ? SIZE - 1 - k : k;
      for (const x of [c, c - 1]) if (m[r][x] === null) m[r][x] = (n < bits.length ? +bits[n++] : 0) ^ ((r + x) % 2 === 0 ? 1 : 0);
    }
  }
  return m;
}

function svg(text) {
  let d = "";
  matrix(text).forEach((row, y) => row.forEach((v, x) => { if (v) d += "M" + (x + 4) + " " + (y + 4) + "h1v1h-1z"; }));
  const s = SIZE + 8;
  return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ' + s + " " + s + '" shape-rendering="crispEdges"><path fill="#fff" d="M0 0h' + s + "v" + s + "H0z" + '"/><path d="' + d + '"/></svg>';
}

module.exports = { matrix, svg };
