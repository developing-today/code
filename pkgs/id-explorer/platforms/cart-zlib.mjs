// Synchronous RFC 1950/1951 decoder for bounded cartridge sections.
// No ambient I/O or platform codecs. The caller supplies the exact upper
// bound before any output is allocated. Reject dictionaries and extra streams.
const invalid = () => { throw new Error("invalid cartridge zlib stream"); };

function tree(lengths, kind) {
  const counts = new Uint16Array(16);
  let width = 0;
  for (const n of lengths) {
    if (n > 15) invalid();
    if (n > 0) { counts[n]++; width = Math.max(width, n); }
  }
  if (!width && kind === "distance") return null;
  const codes = new Map();
  let first = 0;
  for (let n = 1; n <= width; n++) {
    first = (first + counts[n - 1]) * 2;
    if (first + counts[n] > 1 << n) invalid();
    let key = (1 << n) + first;
    for (let i = 0; i < lengths.length; i++) if (lengths[i] === n) codes.set(key++, i);
  }
  if (first + counts[width] !== 1 << width && !(kind !== "length" && width === 1)) invalid();
  return { codes, width };
}

const fixed = [
  tree(Array.from({ length: 288 }, (_, i) => i < 144 ? 8 : i < 256 ? 9 : i < 280 ? 7 : 8), "literal"),
  tree(Array(32).fill(5), "distance"),
];
const order = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
const bases = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
  35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];

export function inflateCart(bytes, limit) {
  if (!(bytes instanceof Uint8Array) || bytes.length < 8 || bytes.length > 262144 ||
      !Number.isInteger(limit) || limit < 1 || limit > 262144) invalid();
  const [cmf, flags] = bytes;
  if ((cmf & 15) !== 8 || cmf > 120 || (flags & 32) || (cmf * 256 + flags) % 31 !== 0) invalid();
  const windowSize = 1 << (8 + (cmf >> 4));
  const data = new Uint8Array(limit);
  const end = bytes.length - 4;
  let bit = 16;
  let used = 0;
  const take = n => {
    if (bit + n > end * 8) invalid();
    const pos = bit >>> 3;
    const word = bytes[pos] | bytes[pos + 1] << 8 | bytes[pos + 2] << 16;
    const result = (word >>> (bit & 7)) & ((1 << n) - 1);
    bit += n;
    return result;
  };
  const symbol = table => {
    if (!table) invalid();
    let code = 1;
    for (let n = 1; n <= table.width; n++) {
      code = code * 2 + take(1);
      const value = table.codes.get(code);
      if (value !== undefined) return value;
    }
    invalid();
  };
  const dynamic = () => {
    const literals = take(5) + 257;
    const distances = take(5) + 1;
    const count = take(4) + 4;
    if (literals > 286 || distances > 30) invalid();
    const sizes = Array(19).fill(0);
    for (let i = 0; i < count; i++) sizes[order[i]] = take(3);
    const header = tree(sizes, "length");
    const lengths = [];
    while (lengths.length < literals + distances) {
      const index = symbol(header);
      if (index < 16) lengths.push(index);
      else {
        if (index === 16 && !lengths.length) invalid();
        const copies = index === 16 ? 3 + take(2) : index === 17 ? 3 + take(3) : 11 + take(7);
        const value = index === 16 ? lengths[lengths.length - 1] : 0;
        if (lengths.length + copies > literals + distances) invalid();
        for (let i = 0; i < copies; i++) lengths.push(value);
      }
    }
    if (!lengths[256]) invalid();
    return [tree(lengths.slice(0, literals), "literal"), tree(lengths.slice(literals), "distance")];
  };

  let blocks = 0;
  let last;
  do {
    if (++blocks > 1024) invalid();
    last = take(1);
    const kind = take(2);
    if (kind === 3) invalid();
    if (kind === 0) {
      bit = (bit + 7) & ~7;
      const n = take(16);
      if (take(16) !== (n ^ 65535) || used + n > limit || bit / 8 + n > end) invalid();
      data.set(bytes.subarray(bit / 8, bit / 8 + n), used);
      used += n;
      bit += n * 8;
      continue;
    }
    const [lit, dist] = kind === 1 ? fixed : dynamic();
    for (;;) {
      const s = symbol(lit);
      if (s === 256) break;
      if (used >= limit || s > 285) invalid();
      if (s < 256) { data[used++] = s; continue; }
      const idx = s - 257;
      const length = bases[idx] + (idx < 8 || idx === 28 ? 0 : take((idx >> 2) - 1));
      const d = symbol(dist);
      if (d > 29 || used + length > limit) invalid();
      const extra = (d >> 1) - 1;
      const back = d < 4 ? d + 1 : 1 + ((2 + (d & 1)) << extra) + take(extra);
      if (back > used || back > windowSize) invalid();
      for (let i = 0; i < length; i++) { data[used] = data[used - back]; used++; }
    }
  } while (!last);
  if (Math.ceil(bit / 8) !== end) invalid();
  let a = 1, b = 0;
  for (let i = 0; i < used; i++) { a = (a + data[i]) % 65521; b = (b + a) % 65521; }
  const checksum = new DataView(bytes.buffer, bytes.byteOffset + end, 4).getUint32(0);
  if (checksum !== b * 65536 + a) invalid();
  return data.subarray(0, used);
}
