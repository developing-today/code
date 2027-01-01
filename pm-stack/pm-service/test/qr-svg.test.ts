/**
 * Independent ISO/IEC 18004 QR decoder oracle tests for `pm-stack/pm-service/src/qr-svg.ts` (P1-1).
 *
 * Oracle: An independent ISO/IEC 18004:2015 decoder implemented from the specification
 * that verifies EVERY structural and cryptographic invariant on the output matrix:
 *   1. Finder patterns (7x7) + 1-module white separators at all 3 corners
 *   2. Alternating timing patterns along row 6 and column 6
 *   3. Alignment patterns (5x5) at all non-overlapping Annex E centers
 *   4. Fixed dark module at (col=8, row=4*V+9)
 *   5. Format information on BOTH strips matches identically, passes BCH(15,5)
 *      syndrome === 0 after XOR 0x5412, and carries EC Level M (0b00)
 *   6. Version information on BOTH 6x3 / 3x6 blocks for V>=7 matches identically,
 *      passes BCH(18,6) syndrome === 0, and decodes to the exact matrix version
 *   7. Unmasked zig-zag bitstream de-interleaves into exact ISO Table 9 blocks whose
 *      GF(256) (poly 0x11D) Reed-Solomon syndromes C(alpha^i) === 0 for EVERY root i
 *      of EVERY block
 *   8. Byte-mode stream (8-bit count for V1-V9, 16-bit count for V10-V15) decodes
 *      back to the exact original UTF-8 string across version boundaries and Unicode
 *   9. `renderQrSvg` / `renderSimpleQrMatrixSvg` wraps the matrix with a strict
 *      4-module quiet zone and crispEdges SVG geometry.
 */
import { describe, expect, test } from "bun:test";
import { encodeQrMatrix, renderQrSvg, renderSimpleQrMatrixSvg, type QrMatrix } from "../src/qr-svg.ts";

// Independent ISO/IEC 18004 Table 9 EC Level M spec table [ecPerBlock, g1Blocks, g1Data, g2Blocks, g2Data]
const SPEC_EC_M: ReadonlyArray<readonly [number, number, number, number, number]> = [
  [0, 0, 0, 0, 0],
  [10, 1, 16, 0, 0],
  [16, 1, 28, 0, 0],
  [26, 1, 44, 0, 0],
  [18, 2, 32, 0, 0],
  [24, 2, 43, 0, 0],
  [16, 4, 27, 0, 0],
  [18, 4, 31, 0, 0],
  [22, 2, 38, 2, 39],
  [22, 3, 36, 2, 37],
  [26, 4, 43, 1, 44],
  [30, 1, 50, 4, 51],
  [22, 6, 36, 2, 37],
  [22, 8, 37, 1, 38],
  [24, 4, 40, 5, 41],
  [24, 5, 41, 5, 42],
];

// Independent ISO/IEC 18004 Annex E Table E.1 alignment centers
const SPEC_ALIGN: ReadonlyArray<readonly number[]> = [
  [],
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

function gfMulDirect(a: number, b: number): number {
  let acc = 0;
  let x = a;
  let y = b;
  for (let i = 0; i < 8; i++) {
    if (y & 1) acc ^= x;
    const carry = x & 0x80;
    x = (x << 1) & 0xff;
    if (carry) x ^= 0x1d; // 0x11D low 8 bits
    y >>>= 1;
  }
  return acc;
}

function gfPowAlpha(exp: number): number {
  let v = 1;
  for (let i = 0; i < exp; i++) v = gfMulDirect(v, 2);
  return v;
}

function bchSyndrome(codeword: number, poly: number, polyDegree: number, totalBits: number): number {
  let rem = codeword;
  for (let i = totalBits - 1; i >= polyDegree; i--) {
    if ((rem >>> i) & 1) rem ^= poly << (i - polyDegree);
  }
  return rem;
}

function maskBit(mask: number, r: number, c: number): boolean {
  switch (mask) {
    case 0:
      return (r + c) % 2 === 0;
    case 1:
      return r % 2 === 0;
    case 2:
      return c % 3 === 0;
    case 3:
      return (r + c) % 3 === 0;
    case 4:
      return (Math.floor(r / 2) + Math.floor(c / 3)) % 2 === 0;
    case 5:
      return ((r * c) % 2) + ((r * c) % 3) === 0;
    case 6:
      return (((r * c) % 2) + ((r * c) % 3)) % 2 === 0;
    case 7:
      return (((r + c) % 2) + ((r * c) % 3)) % 2 === 0;
    default:
      throw new Error(`invalid mask ${mask}`);
  }
}

/**
 * Independent ISO 18004 decoder oracle: verifies all function patterns, BCH codes,
 * Reed-Solomon block syndromes, and recovers the exact Byte-mode UTF-8 payload.
 */
function decodeAndVerifyQrOracle(qr: QrMatrix): { version: number; mask: number; ecLevel: number; payload: string } {
  const { size, modules } = qr;
  expect(modules.length).toBe(size);
  for (const row of modules) expect(row.length).toBe(size);
  expect((size - 17) % 4).toBe(0);
  const version = (size - 17) / 4;
  expect(version).toBeGreaterThanOrEqual(1);
  expect(version).toBeLessThanOrEqual(15);

  const reserved: boolean[][] = Array.from({ length: size }, () => new Array<boolean>(size).fill(false));

  // 1. Verify all 3 finder patterns + separators
  const verifyFinder = (top: number, left: number) => {
    for (let dy = -1; dy <= 7; dy++) {
      for (let dx = -1; dx <= 7; dx++) {
        const r = top + dy;
        const c = left + dx;
        if (r < 0 || r >= size || c < 0 || c >= size) continue;
        const inBox = dx >= 0 && dx <= 6 && dy >= 0 && dy <= 6;
        const expectedDark =
          inBox && (dx === 0 || dx === 6 || dy === 0 || dy === 6 || (dx >= 2 && dx <= 4 && dy >= 2 && dy <= 4));
        expect(modules[r]![c], `finder(${top},${left}) at (${r},${c})`).toBe(expectedDark);
        reserved[r]![c] = true;
      }
    }
  };
  verifyFinder(0, 0);
  verifyFinder(0, size - 7);
  verifyFinder(size - 7, 0);

  // 2. Verify alignment patterns
  const centers = SPEC_ALIGN[version]!;
  for (const cy of centers) {
    for (const cx of centers) {
      const overlapsFinder =
        (cx <= 8 && cy <= 8) || (cx >= size - 9 && cy <= 8) || (cx <= 8 && cy >= size - 9);
      if (overlapsFinder) continue;
      for (let dy = -2; dy <= 2; dy++) {
        for (let dx = -2; dx <= 2; dx++) {
          const expectedDark = Math.max(Math.abs(dx), Math.abs(dy)) !== 1;
          expect(modules[cy + dy]![cx + dx], `align(${cx},${cy}) at (${dx},${dy})`).toBe(expectedDark);
          reserved[cy + dy]![cx + dx] = true;
        }
      }
    }
  }

  // 3. Verify timing patterns
  for (let i = 8; i < size - 8; i++) {
    expect(modules[6]![i], `row timing col ${i}`).toBe(i % 2 === 0);
    expect(modules[i]![6], `col timing row ${i}`).toBe(i % 2 === 0);
    reserved[6]![i] = true;
    reserved[i]![6] = true;
  }

  // 4. Verify fixed dark module
  expect(modules[4 * version + 9]![8], "fixed dark module").toBe(true);
  reserved[4 * version + 9]![8] = true;

  // 5. Read & verify BOTH BCH(15,5) format strips
  let fmt1 = 0;
  for (let i = 0; i <= 5; i++) if (modules[i]![8]) fmt1 |= 1 << i;
  if (modules[7]![8]) fmt1 |= 1 << 6;
  if (modules[8]![8]) fmt1 |= 1 << 7;
  if (modules[8]![7]) fmt1 |= 1 << 8;
  for (let i = 9; i <= 14; i++) if (modules[8]![14 - i]) fmt1 |= 1 << i;

  let fmt2 = 0;
  for (let i = 0; i <= 7; i++) if (modules[8]![size - 1 - i]) fmt2 |= 1 << i;
  for (let i = 8; i <= 14; i++) if (modules[size - 15 + i]![8]) fmt2 |= 1 << i;

  expect(fmt1, "format info strip 1 and strip 2 must match").toBe(fmt2);
  const unmaskedFmt = fmt1 ^ 0x5412;
  expect(bchSyndrome(unmaskedFmt, 0x537, 10, 15), "BCH(15,5) format syndrome").toBe(0);
  const ecLevel = (unmaskedFmt >>> 13) & 0x3;
  const mask = (unmaskedFmt >>> 10) & 0x7;
  expect(ecLevel, "EC level must be M (0b00)").toBe(0b00);

  for (let i = 0; i <= 8; i++) {
    if (i !== 6) {
      reserved[8]![i] = true;
      reserved[i]![8] = true;
    }
  }
  for (let i = size - 8; i < size; i++) {
    reserved[8]![i] = true;
    reserved[i]![8] = true;
  }

  // 6. Read & verify BOTH BCH(18,6) version info blocks for V >= 7
  if (version >= 7) {
    let vTopRight = 0;
    let vBottomLeft = 0;
    for (let i = 0; i < 18; i++) {
      const a = size - 11 + (i % 3);
      const b = Math.floor(i / 3);
      if (modules[b]![a]) vTopRight |= 1 << i;
      if (modules[a]![b]) vBottomLeft |= 1 << i;
      reserved[b]![a] = true;
      reserved[a]![b] = true;
    }
    expect(vTopRight, "version info blocks must match").toBe(vBottomLeft);
    expect(bchSyndrome(vTopRight, 0x1f25, 12, 18), "BCH(18,6) version syndrome").toBe(0);
    expect(vTopRight >>> 12, "decoded version must match matrix size").toBe(version);
  }

  // 7. Read & unmask zig-zag data + EC bitstream
  const rawBits: number[] = [];
  let upward = true;
  for (let right = size - 1; right >= 1; right -= 2) {
    if (right === 6) right = 5;
    for (let step = 0; step < size; step++) {
      const r = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx++) {
        const c = right - dx;
        if (reserved[r]![c]) continue;
        const dark = modules[r]![c]! !== maskBit(mask, r, c);
        rawBits.push(dark ? 1 : 0);
      }
    }
    upward = !upward;
  }

  const [ecPerBlock, g1Blocks, g1Data, g2Blocks, g2Data] = SPEC_EC_M[version]!;
  const totalBlocks = g1Blocks + g2Blocks;
  const totalDataCw = g1Blocks * g1Data + g2Blocks * g2Data;
  const totalCw = totalDataCw + totalBlocks * ecPerBlock;
  expect(Math.floor(rawBits.length / 8), "total codewords").toBe(totalCw);

  const codewords = new Uint8Array(totalCw);
  for (let i = 0; i < totalCw; i++) {
    let b = 0;
    for (let k = 0; k < 8; k++) b = (b << 1) | rawBits[i * 8 + k]!;
    codewords[i] = b;
  }

  // Verify remainder bits are all zero per ISO 18004
  for (let i = totalCw * 8; i < rawBits.length; i++) {
    expect(rawBits[i], `remainder bit ${i}`).toBe(0);
  }

  // 8. De-interleave data & EC blocks and verify EVERY GF(256) RS syndrome === 0
  const dataBlocks: Uint8Array[] = [];
  for (let i = 0; i < g1Blocks; i++) dataBlocks.push(new Uint8Array(g1Data));
  for (let i = 0; i < g2Blocks; i++) dataBlocks.push(new Uint8Array(g2Data));
  const ecBlocks: Uint8Array[] = Array.from({ length: totalBlocks }, () => new Uint8Array(ecPerBlock));

  let cwPos = 0;
  const maxDataLen = Math.max(g1Data, g2Data);
  for (let i = 0; i < maxDataLen; i++) {
    for (let b = 0; b < totalBlocks; b++) {
      if (i < dataBlocks[b]!.length) dataBlocks[b]![i] = codewords[cwPos++]!;
    }
  }
  for (let i = 0; i < ecPerBlock; i++) {
    for (let b = 0; b < totalBlocks; b++) {
      ecBlocks[b]![i] = codewords[cwPos++]!;
    }
  }
  expect(cwPos).toBe(totalCw);

  for (let b = 0; b < totalBlocks; b++) {
    const fullBlock = new Uint8Array(dataBlocks[b]!.length + ecPerBlock);
    fullBlock.set(dataBlocks[b]!, 0);
    fullBlock.set(ecBlocks[b]!, dataBlocks[b]!.length);
    for (let rootIdx = 0; rootIdx < ecPerBlock; rootIdx++) {
      const alpha = gfPowAlpha(rootIdx);
      let evalVal = 0;
      for (let j = 0; j < fullBlock.length; j++) {
        evalVal = gfMulDirect(evalVal, alpha) ^ fullBlock[j]!;
      }
      expect(evalVal, `V${version} block ${b} RS syndrome at alpha^${rootIdx}`).toBe(0);
    }
  }

  // 9. Reassemble data bitstream and decode ISO Byte-mode segment
  const dataStream = new Uint8Array(totalDataCw);
  let off = 0;
  for (const blk of dataBlocks) {
    dataStream.set(blk, off);
    off += blk.length;
  }
  let bitCursor = 0;
  const readBits = (n: number): number => {
    let v = 0;
    for (let i = 0; i < n; i++) {
      const byte = dataStream[bitCursor >>> 3]!;
      v = (v << 1) | ((byte >>> (7 - (bitCursor & 7))) & 1);
      bitCursor++;
    }
    return v;
  };

  const mode = readBits(4);
  expect(mode, "Byte mode indicator 0100").toBe(0b0100);
  const charCount = readBits(version <= 9 ? 8 : 16);
  const outBytes = new Uint8Array(charCount);
  for (let i = 0; i < charCount; i++) {
    outBytes[i] = readBits(8);
  }
  const payload = new TextDecoder("utf-8", { fatal: true }).decode(outBytes);
  return { version, mask, ecLevel, payload };
}

describe("ISO/IEC 18004 pure-TS QR encoder (P1-1)", () => {
  test("oracle: round-trips exact UTF-8 payloads across V1-V15 including V7 version info and V9->V10 16-bit length boundary", () => {
    const cases: Array<{ label: string; payload: string; expectedVersion: number }> = [
      { label: "empty payload (V1)", payload: "", expectedVersion: 1 },
      { label: "short ASCII (V1, 14 bytes max)", payload: "https://pm.cab", expectedVersion: 1 },
      { label: "typical shortlink URL (V2/V3)", payload: "https://pm.security.cab/e/gpu-box-01", expectedVersion: 3 },
      {
        label: "device approval URL (V4)",
        payload: "https://pm.security.cab/settings/enroll?user_code=ABCD-EFGH",
        expectedVersion: 4,
      },
      {
        label: "V6 boundary (106 bytes)",
        payload: "https://pm.security.cab/e/" + "a".repeat(80),
        expectedVersion: 6,
      },
      {
        label: "V7 version info boundary (122 bytes)",
        payload: "https://pm.security.cab/e/" + "b".repeat(96),
        expectedVersion: 7,
      },
      {
        label: "V9 upper boundary (180 bytes, 8-bit char count)",
        payload: "https://pm.security.cab/e/" + "c".repeat(154),
        expectedVersion: 9,
      },
      {
        label: "V10 lower boundary (181 bytes, switches to 16-bit char count!)",
        payload: "https://pm.security.cab/e/" + "d".repeat(155),
        expectedVersion: 10,
      },
      {
        label: "V11 multi-block Group 1 + Group 2 (240 bytes)",
        payload: "https://pm.security.cab/settings/enroll?slug=prod-fleet&data=" + "e".repeat(179),
        expectedVersion: 11,
      },
      {
        label: "V15 maximum capacity (412 bytes)",
        payload: "https://pm.security.cab/e/" + "z".repeat(386),
        expectedVersion: 15,
      },
      {
        label: "multi-byte UTF-8 (37 JS chars = 43 UTF-8 bytes > V3 cap 42 -> V4)",
        payload: "https://pm.security.cab/e/café-東京-🚀",
        expectedVersion: 4,
      },
    ];

    for (const c of cases) {
      const matrix = encodeQrMatrix(c.payload);
      const decoded = decodeAndVerifyQrOracle(matrix);
      expect(decoded.version, c.label).toBe(c.expectedVersion);
      expect(decoded.payload, c.label).toBe(c.payload);
    }
  });

  test("oracle: rejects payloads exceeding Version 15 EC-M capacity (412 UTF-8 bytes) fail-closed", () => {
    expect(() => encodeQrMatrix("x".repeat(413))).toThrow(RangeError);
    // Multi-byte UTF-8: 104 4-byte emoji = 416 UTF-8 bytes > 412
    expect(() => encodeQrMatrix("🚀".repeat(104))).toThrow(RangeError);
  });

  test("oracle: renderQrSvg and renderSimpleQrMatrixSvg emit crispEdges SVG with 4-module quiet zone matching encodeQrMatrix", () => {
    expect(renderSimpleQrMatrixSvg).toBe(renderQrSvg);
    const payload = "https://pm.security.cab/e/amd-host-1";
    const matrix = encodeQrMatrix(payload);
    const svg = renderQrSvg(payload);
    const total = matrix.size + 8;

    expect(svg).toContain(`viewBox="0 0 ${total} ${total}"`);
    expect(svg).toContain('shape-rendering="crispEdges"');
    expect(svg).toContain(`<rect width="${total}" height="${total}" fill="#fff"/>`);

    // Reconstruct the matrix directly from SVG <path> M(c+4) (r+4)h1v1h-1z commands and verify via oracle!
    const pathMatch = /<path d="([^"]+)" fill="#111"\/>/.exec(svg);
    expect(pathMatch).not.toBeNull();
    const reconstructed: boolean[][] = Array.from({ length: matrix.size }, () =>
      new Array<boolean>(matrix.size).fill(false),
    );
    for (const m of pathMatch![1]!.matchAll(/M(\d+) (\d+)h1v1h-1z/g)) {
      const x = Number(m[1]);
      const y = Number(m[2]);
      // Strict 4-module quiet zone check: no dark module may intrude into [0..3] or [size+4..size+7]
      expect(x).toBeGreaterThanOrEqual(4);
      expect(x).toBeLessThan(matrix.size + 4);
      expect(y).toBeGreaterThanOrEqual(4);
      expect(y).toBeLessThan(matrix.size + 4);
      reconstructed[y - 4]![x - 4] = true;
    }
    const decodedFromSvg = decodeAndVerifyQrOracle({ size: matrix.size, modules: reconstructed });
    expect(decodedFromSvg.payload).toBe(payload);
  });
});
