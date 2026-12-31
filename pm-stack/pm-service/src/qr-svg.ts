// Pure TypeScript, zero-dependency helper for CSP-safe UI pages (/settings/hosts,
// /settings/pools, /settings/enroll) and genuine ISO/IEC 18004 Byte-mode QR encoder
// (Versions 1-15, Error Correction Level M, GF(256) 0x11D Reed-Solomon, all 8 ISO
// mask patterns with N1-N4 penalties, BCH(15,5) format bits XOR 0x5412, BCH(18,6)
// version bits for V>=7, and 4-module quiet zone SVG output).

export function generatePageNonce(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(18));
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function cspHeaders(nonce: string): Record<string, string> {
  return {
    "content-type": "text/html; charset=utf-8",
    "cache-control": "no-store",
    "x-content-type-options": "nosniff",
    "content-security-policy": `default-src 'none'; script-src 'nonce-${nonce}'; style-src 'nonce-${nonce}'; img-src 'self' data:; media-src 'self' mediastream:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'`,
  };
}

export interface QrMatrix {
  size: number;
  modules: boolean[][];
}

// ISO/IEC 18004 Table 9 — Error Correction Level M (index = version, 1..15):
// [ecCodewordsPerBlock, group1Blocks, group1DataCodewords, group2Blocks, group2DataCodewords]
const EC_M_TABLE: ReadonlyArray<readonly [number, number, number, number, number]> = [
  [0, 0, 0, 0, 0], // unused version 0
  [10, 1, 16, 0, 0], // V1  (21x21, 16 data cw, 14 byte cap)
  [16, 1, 28, 0, 0], // V2  (25x25, 28 data cw, 26 byte cap)
  [26, 1, 44, 0, 0], // V3  (29x29, 44 data cw, 42 byte cap)
  [18, 2, 32, 0, 0], // V4  (33x33, 64 data cw, 62 byte cap)
  [24, 2, 43, 0, 0], // V5  (37x37, 86 data cw, 84 byte cap)
  [16, 4, 27, 0, 0], // V6  (41x41, 108 data cw, 106 byte cap)
  [18, 4, 31, 0, 0], // V7  (45x45, 124 data cw, 122 byte cap)
  [22, 2, 38, 2, 39], // V8  (49x49, 154 data cw, 152 byte cap)
  [22, 3, 36, 2, 37], // V9  (53x53, 182 data cw, 180 byte cap)
  [26, 4, 43, 1, 44], // V10 (57x57, 216 data cw, 213 byte cap; 16-bit char count)
  [30, 1, 50, 4, 51], // V11 (61x61, 254 data cw, 251 byte cap)
  [22, 6, 36, 2, 37], // V12 (65x65, 290 data cw, 287 byte cap)
  [22, 8, 37, 1, 38], // V13 (69x69, 334 data cw, 331 byte cap)
  [24, 4, 40, 5, 41], // V14 (73x73, 365 data cw, 362 byte cap)
  [24, 5, 41, 5, 42], // V15 (77x77, 415 data cw, 412 byte cap)
];

// ISO/IEC 18004 Annex E Table E.1 — Alignment pattern center coordinates (V1..V15)
const ALIGNMENT_CENTERS: ReadonlyArray<readonly number[]> = [
  [], // unused version 0
  [],
  [6, 18],
  [6, 22],
  [6, 26],
  [6, 30],
  [6, 34],
  [6, 22, 38],
  [6, 24, 42],
  [6, 26, 46],
  [6, 28, 50],
  [6, 30, 54],
  [6, 32, 58],
  [6, 34, 62],
  [6, 26, 46, 66],
  [6, 26, 48, 70],
];

// GF(256) with primitive polynomial x^8 + x^4 + x^3 + x^2 + 1 (0x11D).
const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);
{
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if (x & 0x100) x ^= 0x11d;
  }
  for (let i = 255; i < 512; i++) {
    GF_EXP[i] = GF_EXP[i - 255]!;
  }
}

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a]! + GF_LOG[b]!]!;
}

function rsGeneratorPoly(degree: number): Uint8Array {
  // Computes ∏_{i=0}^{degree-1} (x - α^i) with leading coefficient 1 at index 0.
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i++) {
    const next = new Uint8Array(poly.length + 1);
    const root = GF_EXP[i]!;
    for (let j = 0; j < poly.length; j++) {
      next[j] = next[j]! ^ poly[j]!;
      next[j + 1] = next[j + 1]! ^ gfMul(poly[j]!, root);
    }
    poly = next;
  }
  return poly;
}

function rsComputeRemainder(data: Uint8Array, ecCount: number): Uint8Array {
  const gen = rsGeneratorPoly(ecCount);
  const rem = new Uint8Array(ecCount);
  for (let i = 0; i < data.length; i++) {
    const factor = data[i]! ^ rem[0]!;
    rem.copyWithin(0, 1);
    rem[ecCount - 1] = 0;
    if (factor !== 0) {
      for (let j = 0; j < ecCount; j++) {
        rem[j] = rem[j]! ^ gfMul(gen[j + 1]!, factor);
      }
    }
  }
  return rem;
}

function selectVersionForBytes(byteLen: number): number {
  for (let v = 1; v < EC_M_TABLE.length; v++) {
    const [, g1Blocks, g1Data, g2Blocks, g2Data] = EC_M_TABLE[v]!;
    const totalDataCodewords = g1Blocks * g1Data + g2Blocks * g2Data;
    const ccBits = v <= 9 ? 8 : 16;
    const neededBits = 4 + ccBits + byteLen * 8;
    if (neededBits <= totalDataCodewords * 8) {
      return v;
    }
  }
  throw new RangeError(
    `QR payload (${byteLen} UTF-8 bytes) exceeds maximum ISO 18004 Version 15 EC-M byte capacity (412 bytes)`,
  );
}

function buildDataCodewords(bytes: Uint8Array, version: number): Uint8Array {
  const [, g1Blocks, g1Data, g2Blocks, g2Data] = EC_M_TABLE[version]!;
  const totalDataCodewords = g1Blocks * g1Data + g2Blocks * g2Data;
  const totalDataBits = totalDataCodewords * 8;
  const bits: number[] = [];
  const pushBits = (val: number, count: number) => {
    for (let i = count - 1; i >= 0; i--) {
      bits.push((val >>> i) & 1);
    }
  };

  // Byte mode indicator (0100) + 8-bit (V1-V9) or 16-bit (V10-V15) character count.
  pushBits(0b0100, 4);
  pushBits(bytes.length, version <= 9 ? 8 : 16);
  for (let i = 0; i < bytes.length; i++) {
    pushBits(bytes[i]!, 8);
  }

  // Up to 4 zero terminator bits, then pad to byte boundary.
  const termBits = Math.min(4, totalDataBits - bits.length);
  for (let i = 0; i < termBits; i++) bits.push(0);
  while (bits.length % 8 !== 0) bits.push(0);

  // Pack bits into data codewords and fill remaining capacity with 0xEC / 0x11.
  const codewords = new Uint8Array(totalDataCodewords);
  let cwIndex = 0;
  for (let i = 0; i < bits.length; i += 8) {
    let b = 0;
    for (let k = 0; k < 8; k++) {
      b = (b << 1) | bits[i + k]!;
    }
    codewords[cwIndex++] = b;
  }
  const padBytes = [0xec, 0x11];
  let padIdx = 0;
  while (cwIndex < totalDataCodewords) {
    codewords[cwIndex++] = padBytes[padIdx]! & 0xff;
    padIdx ^= 1;
  }
  return codewords;
}

function interleaveBlocks(dataCodewords: Uint8Array, version: number): Uint8Array {
  const [ecPerBlock, g1Blocks, g1Data, g2Blocks, g2Data] = EC_M_TABLE[version]!;
  const dataBlocks: Uint8Array[] = [];
  const ecBlocks: Uint8Array[] = [];
  let offset = 0;

  for (let i = 0; i < g1Blocks; i++) {
    const block = dataCodewords.slice(offset, offset + g1Data);
    offset += g1Data;
    dataBlocks.push(block);
    ecBlocks.push(rsComputeRemainder(block, ecPerBlock));
  }
  for (let i = 0; i < g2Blocks; i++) {
    const block = dataCodewords.slice(offset, offset + g2Data);
    offset += g2Data;
    dataBlocks.push(block);
    ecBlocks.push(rsComputeRemainder(block, ecPerBlock));
  }

  const maxDataLen = Math.max(g1Data, g2Data);
  const totalBlocks = g1Blocks + g2Blocks;
  const out = new Uint8Array(dataCodewords.length + totalBlocks * ecPerBlock);
  let pos = 0;
  for (let i = 0; i < maxDataLen; i++) {
    for (let b = 0; b < totalBlocks; b++) {
      const blk = dataBlocks[b]!;
      if (i < blk.length) out[pos++] = blk[i]!;
    }
  }
  for (let i = 0; i < ecPerBlock; i++) {
    for (let b = 0; b < totalBlocks; b++) {
      out[pos++] = ecBlocks[b]![i]!;
    }
  }
  return out;
}

function computeFormatBits(mask: number): number {
  // EC Level M = 00, mask = 3-bit pattern ID (0..7)
  const data = (0b00 << 3) | (mask & 0x7);
  let rem = data << 10;
  for (let i = 14; i >= 10; i--) {
    if ((rem >>> i) & 1) rem ^= 0x537 << (i - 10);
  }
  return ((data << 10) | rem) ^ 0x5412;
}

function computeVersionBits(version: number): number {
  let rem = version << 12;
  for (let i = 17; i >= 12; i--) {
    if ((rem >>> i) & 1) rem ^= 0x1f25 << (i - 12);
  }
  return (version << 12) | rem;
}

function maskMatches(mask: number, row: number, col: number): boolean {
  switch (mask) {
    case 0:
      return (row + col) % 2 === 0;
    case 1:
      return row % 2 === 0;
    case 2:
      return col % 3 === 0;
    case 3:
      return (row + col) % 3 === 0;
    case 4:
      return (Math.floor(row / 2) + Math.floor(col / 3)) % 2 === 0;
    case 5:
      return ((row * col) % 2) + ((row * col) % 3) === 0;
    case 6:
      return (((row * col) % 2) + ((row * col) % 3)) % 2 === 0;
    case 7:
      return (((row + col) % 2) + ((row * col) % 3)) % 2 === 0;
    default:
      return false;
  }
}

function drawFormatInfo(modules: boolean[][], size: number, mask: number): void {
  const bits = computeFormatBits(mask);
  const bit = (i: number) => Boolean((bits >>> i) & 1);

  // Strip 1 (around top-left finder): bits 0..5 vertical (x=8, y=0..5),
  // bit 6 at (8,7), bit 7 at (8,8), bit 8 at (7,8), bits 9..14 horizontal (x=5..0, y=8).
  for (let i = 0; i <= 5; i++) modules[i]![8] = bit(i);
  modules[7]![8] = bit(6);
  modules[8]![8] = bit(7);
  modules[8]![7] = bit(8);
  for (let i = 9; i <= 14; i++) modules[8]![14 - i] = bit(i);

  // Strip 2 (top-right horizontal + bottom-left vertical):
  // bits 0..7 at (x=size-1..size-8, y=8), bits 8..14 at (x=8, y=size-7..size-1).
  for (let i = 0; i <= 7; i++) modules[8]![size - 1 - i] = bit(i);
  for (let i = 8; i <= 14; i++) modules[size - 15 + i]![8] = bit(i);

  // Fixed dark module at (col=8, row=4*V+9 = size-8).
  modules[size - 8]![8] = true;
}

function drawVersionInfo(modules: boolean[][], size: number, version: number): void {
  if (version < 7) return;
  const bits = computeVersionBits(version);
  for (let i = 0; i < 18; i++) {
    const dark = Boolean((bits >>> i) & 1);
    const a = size - 11 + (i % 3);
    const b = Math.floor(i / 3);
    // Top-right 3x6 block (col=a, row=b) and bottom-left 6x3 block (col=b, row=a).
    modules[b]![a] = dark;
    modules[a]![b] = dark;
  }
}

function penaltyLine(line: boolean[]): number {
  let score = 0;
  // Rule N1: adjacent runs of >= 5 modules in the same color.
  let runColor = line[0]!;
  let runLen = 1;
  for (let i = 1; i < line.length; i++) {
    if (line[i] === runColor) {
      runLen++;
    } else {
      if (runLen >= 5) score += 3 + (runLen - 5);
      runColor = line[i]!;
      runLen = 1;
    }
  }
  if (runLen >= 5) score += 3 + (runLen - 5);

  // Rule N3: finder-like 1:1:3:1:1 ratio preceded or followed by 4 light modules.
  for (let i = 0; i <= line.length - 11; i++) {
    const matchA =
      line[i] === true &&
      line[i + 1] === false &&
      line[i + 2] === true &&
      line[i + 3] === true &&
      line[i + 4] === true &&
      line[i + 5] === false &&
      line[i + 6] === true &&
      line[i + 7] === false &&
      line[i + 8] === false &&
      line[i + 9] === false &&
      line[i + 10] === false;
    const matchB =
      line[i] === false &&
      line[i + 1] === false &&
      line[i + 2] === false &&
      line[i + 3] === false &&
      line[i + 4] === true &&
      line[i + 5] === false &&
      line[i + 6] === true &&
      line[i + 7] === true &&
      line[i + 8] === true &&
      line[i + 9] === false &&
      line[i + 10] === true;
    if (matchA || matchB) score += 40;
  }
  return score;
}

function evaluatePenalty(modules: boolean[][], size: number): number {
  let score = 0;

  // N1 & N3 across all rows and columns.
  for (let r = 0; r < size; r++) {
    score += penaltyLine(modules[r]!);
  }
  const col = new Array<boolean>(size);
  for (let c = 0; c < size; c++) {
    for (let r = 0; r < size; r++) col[r] = modules[r]![c]!;
    score += penaltyLine(col);
  }

  // N2: 2x2 blocks of identical color (+3 each).
  for (let r = 0; r < size - 1; r++) {
    const row0 = modules[r]!;
    const row1 = modules[r + 1]!;
    for (let c = 0; c < size - 1; c++) {
      const v = row0[c]!;
      if (v === row0[c + 1] && v === row1[c] && v === row1[c + 1]) {
        score += 3;
      }
    }
  }

  // N4: dark module balance deviation from 50% in 5% steps (+10 each).
  let darkCount = 0;
  for (let r = 0; r < size; r++) {
    const row = modules[r]!;
    for (let c = 0; c < size; c++) {
      if (row[c]) darkCount++;
    }
  }
  const darkPercent = (darkCount * 100) / (size * size);
  score += Math.floor(Math.abs(darkPercent - 50) / 5) * 10;

  return score;
}

/**
 * Genuine ISO/IEC 18004 Byte-mode QR matrix encoder (Versions 1-15, EC Level M).
 */
export function encodeQrMatrix(payload: string): QrMatrix {
  const utf8 = new TextEncoder().encode(payload);
  const version = selectVersionForBytes(utf8.length);
  const size = 4 * version + 17;

  const base: boolean[][] = Array.from({ length: size }, () => new Array<boolean>(size).fill(false));
  const isFunction: boolean[][] = Array.from({ length: size }, () => new Array<boolean>(size).fill(false));

  const setFunc = (row: number, col: number, dark: boolean) => {
    if (row < 0 || row >= size || col < 0 || col >= size) return;
    base[row]![col] = dark;
    isFunction[row]![col] = true;
  };

  // 1. Finder patterns (7x7) + 1-module white separators around each.
  const drawFinder = (topRow: number, leftCol: number) => {
    for (let dy = -1; dy <= 7; dy++) {
      for (let dx = -1; dx <= 7; dx++) {
        const inBox = dx >= 0 && dx <= 6 && dy >= 0 && dy <= 6;
        const dark =
          inBox &&
          (dx === 0 || dx === 6 || dy === 0 || dy === 6 || (dx >= 2 && dx <= 4 && dy >= 2 && dy <= 4));
        setFunc(topRow + dy, leftCol + dx, dark);
      }
    }
  };
  drawFinder(0, 0);
  drawFinder(0, size - 7);
  drawFinder(size - 7, 0);

  // 2. Alignment patterns (5x5), skipping overlaps with the 3 finder patterns.
  const centers = ALIGNMENT_CENTERS[version]!;
  for (const cy of centers) {
    for (const cx of centers) {
      const overlapsFinder =
        (cx <= 8 && cy <= 8) || (cx >= size - 9 && cy <= 8) || (cx <= 8 && cy >= size - 9);
      if (overlapsFinder) continue;
      for (let dy = -2; dy <= 2; dy++) {
        for (let dx = -2; dx <= 2; dx++) {
          const dist = Math.max(Math.abs(dx), Math.abs(dy));
          setFunc(cy + dy, cx + dx, dist !== 1);
        }
      }
    }
  }

  // 3. Timing patterns (row 6 and col 6, alternating starting dark at 8).
  for (let i = 8; i < size - 8; i++) {
    setFunc(6, i, i % 2 === 0);
    setFunc(i, 6, i % 2 === 0);
  }

  // 4. Reserve format info strips + fixed dark module (values filled per mask).
  for (let i = 0; i <= 8; i++) {
    if (i !== 6) {
      setFunc(8, i, false);
      setFunc(i, 8, false);
    }
  }
  for (let i = size - 8; i < size; i++) {
    setFunc(8, i, false);
    setFunc(i, 8, false);
  }
  setFunc(size - 8, 8, true);

  // 5. Draw and reserve version info blocks for V >= 7.
  if (version >= 7) {
    for (let i = 0; i < 18; i++) {
      const a = size - 11 + (i % 3);
      const b = Math.floor(i / 3);
      isFunction[b]![a] = true;
      isFunction[a]![b] = true;
    }
    drawVersionInfo(base, size, version);
  }

  // 6. Encode data + Reed-Solomon EC codewords, interleave, and zig-zag place bits.
  const dataCodewords = buildDataCodewords(utf8, version);
  const finalCodewords = interleaveBlocks(dataCodewords, version);
  const totalBits = finalCodewords.length * 8;
  let bitIdx = 0;
  let upward = true;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let step = 0; step < size; step++) {
      const row = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx++) {
        const col = right - dx;
        if (isFunction[row]![col]) continue;
        let dark = false;
        if (bitIdx < totalBits) {
          const byte = finalCodewords[bitIdx >>> 3]!;
          dark = Boolean((byte >>> (7 - (bitIdx & 7))) & 1);
          bitIdx++;
        }
        base[row]![col] = dark;
      }
    }
    upward = !upward;
  }

  // 7. Evaluate all 8 ISO mask patterns and choose the lowest-penalty matrix.
  let bestMask = 0;
  let bestPenalty = Number.POSITIVE_INFINITY;
  let bestModules: boolean[][] = base;

  for (let mask = 0; mask < 8; mask++) {
    const candidate: boolean[][] = base.map((row, r) =>
      row.map((val, c) => (isFunction[r]![c] ? val : val !== maskMatches(mask, r, c))),
    );
    drawFormatInfo(candidate, size, mask);
    if (version >= 7) drawVersionInfo(candidate, size, version);
    const penalty = evaluatePenalty(candidate, size);
    if (penalty < bestPenalty) {
      bestPenalty = penalty;
      bestMask = mask;
      bestModules = candidate;
    }
  }
  void bestMask;

  return { size, modules: bestModules };
}

/**
 * Render a genuine ISO/IEC 18004 QR SVG with a 4-module quiet zone on every side.
 */
export function renderQrSvg(payload: string): string {
  const { size, modules } = encodeQrMatrix(payload);
  const quiet = 4;
  const total = size + quiet * 2;
  const commands: string[] = [];
  for (let r = 0; r < size; r++) {
    const row = modules[r]!;
    for (let c = 0; c < size; c++) {
      if (row[c]) {
        commands.push(`M${c + quiet} ${r + quiet}h1v1h-1z`);
      }
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${total} ${total}" width="200" height="200" shape-rendering="crispEdges" role="img" aria-label="Enrollment QR code"><rect width="${total}" height="${total}" fill="#fff"/><path d="${commands.join("")}" fill="#111"/></svg>`;
}

export const renderSimpleQrMatrixSvg = renderQrSvg;
