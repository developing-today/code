// Inspect bytes, never a guest's filename, MIME hint, or URL. These checks
// bound the raster surface; pixel decoding is left to the browser.
export const MAX_IMAGE = 512 * 1024;
const bounded = (width, height) => width > 0 && height > 0 &&
  width <= 4096 && height <= 4096 && width * height <= 12_000_000;

function png(view) {
  if (view.byteLength < 57 || view.getUint32(0) !== 0x89504e47 ||
      view.getUint32(4) !== 0x0d0a1a0a || view.getUint32(8) !== 13 ||
      view.getUint32(12) !== 0x49484452 || !bounded(view.getUint32(16),view.getUint32(20))) return false;
  let data = false;
  for (let i = 33; i + 12 <= view.byteLength;) {
    const size = view.getUint32(i), kind = view.getUint32(i+4);
    i += 12 + size;
    if (kind === 0x49454e44) return data && size === 0 && i === view.byteLength; // IEND
    if (kind === 0x49444154 && size > 0) data = true; // IDAT
    // No second header or animated image control/data chunks.
    if ([0x49484452,0x6163544c,0x6663544c,0x66644154].includes(kind)) return false;
  }
  return false;
}

function jpeg(view) {
  const end = view.byteLength;
  if (end < 16 || view.getUint16(0) !== 0xffd8 || view.getUint16(end-2) !== 0xffd9) return false;
  let frame = false;
  for (let i = 2; i + 4 <= end;) {
    if (view.getUint8(i++) !== 0xff) return false;
    while (i < end && view.getUint8(i) === 0xff) i++;
    if (i + 3 > end) return false;
    const marker = view.getUint8(i++), length = view.getUint16(i);
    if (length < 2 || i + length > end - 2) return false;
    if (marker === 0xda) return frame && length >= 8 && i + length < end - 2; // scan
    if (marker === 0xc0 || marker === 0xc2) { // baseline or progressive
      if (frame || length < 11 || !bounded(view.getUint16(i+5),view.getUint16(i+3))) return false;
      frame = true;
    } else if (!(marker >= 0xe0 && marker <= 0xef) &&
        ![0xc4,0xdb,0xdd,0xfe].includes(marker)) return false;
    i += length;
  }
  return false;
}

export function rasterType(bytes) {
  if (bytes.byteLength > MAX_IMAGE) return null;
  const view = new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
  return png(view) ? "image/png" : jpeg(view) ? "image/jpeg" : null;
}

export function decodeRaster(data) {
  if (typeof data !== "string") return null;
  const prefix = /^data:(image\/(?:png|jpeg));base64,/.exec(data);
  if (!prefix) return null;
  const payload = data.slice(prefix[0].length);
  if (payload.length > 4 * Math.ceil(MAX_IMAGE/3)) return null;
  let raw;
  try { raw = atob(payload); } catch { return null; }
  if (raw.length > MAX_IMAGE || btoa(raw) !== payload) return null;
  const bytes = Uint8Array.from(raw,c => c.charCodeAt(0));
  return rasterType(bytes) === prefix[1] ? bytes : null;
}
