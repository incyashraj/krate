// Reading a proof's screenshot: an 8-bit PNG as Playwright writes it, and
// how many colours a box of it holds -- a drawn picture has many, a window
// showing only its background has one (scene3d-proof.mjs, gpu-proof.mjs).
import { inflateSync } from 'node:zlib';

/// An 8-bit RGB or RGBA PNG, as Playwright writes them: [width, height,
/// channels, pixels].
export function readPng(buf) {
  let at = 8;
  let width = 0, height = 0, type = 0;
  const idat = [];
  while (at < buf.length) {
    const len = buf.readUInt32BE(at);
    const kind = buf.toString('latin1', at + 4, at + 8);
    const data = buf.subarray(at + 8, at + 8 + len);
    if (kind === 'IHDR') { width = data.readUInt32BE(0); height = data.readUInt32BE(4); type = data[9]; }
    if (kind === 'IDAT') idat.push(data);
    at += 12 + len;
  }
  const ch = type === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * ch;
  const px = Buffer.alloc(height * stride);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)];
    const row = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const a = x >= ch ? px[y * stride + x - ch] : 0;
      const b = y > 0 ? px[(y - 1) * stride + x] : 0;
      const c = x >= ch && y > 0 ? px[(y - 1) * stride + x - ch] : 0;
      let v = row[x];
      if (f === 1) v += a;
      else if (f === 2) v += b;
      else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) { const p = a + b - c; const pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c); v += pa <= pb && pa <= pc ? a : pb <= pc ? b : c; }
      px[y * stride + x] = v & 255;
    }
  }
  return { width, height, ch, px };
}

/// Distinct colours (to 4 bits a channel) in a box, in CSS pixels.
export function colours(png, box, dpr) {
  const seen = new Set();
  const x0 = Math.round(box.x * dpr), y0 = Math.round(box.y * dpr);
  const x1 = Math.round((box.x + box.width) * dpr), y1 = Math.round((box.y + box.height) * dpr);
  for (let y = y0; y < y1; y += 3) {
    for (let x = x0; x < x1; x += 3) {
      const i = (y * png.width + x) * png.ch;
      seen.add(((png.px[i] >> 4) << 8) | ((png.px[i + 1] >> 4) << 4) | (png.px[i + 2] >> 4));
    }
  }
  return seen.size;
}

