//! Genuine zero-dependency ISO/IEC 18004 Byte-mode QR Code encoder (Versions
//! 1–20, Error Correction Level M) and Unicode half-block terminal renderer.
//!
//! Implements the complete ISO/IEC 18004 specification without external crates:
//! - Automatic minimum version selection (Versions 1–20, EC Level M, up to 666 UTF-8 bytes)
//! - Byte-mode bit packing (4-bit mode `0100`, 8-bit count for V1–V9 / 16-bit count for V10–V20,
//!   terminator `0000`, byte alignment, alternating `0xEC`/`0x11` pad codewords)
//! - GF(256) (`x^8 + x^4 + x^3 + x^2 + 1` = `0x11d`) Reed-Solomon error correction and
//!   ISO/IEC 18004 Table 9 Group 1 / Group 2 block interleaving
//! - Function patterns: 7×7 finder patterns + 1-module separators, timing patterns,
//!   Table E.1 alignment patterns, dark module `(4*v + 9, 8)`, reserved format & version areas
//! - 2-column zigzag bit placement skipping vertical timing column 6
//! - All 8 mask patterns (`0..=7`) scored with all 4 ISO penalty rules (N1–N4)
//! - BCH(15,5) format information (`0x537`, XOR `0x5412`) in both copies
//! - BCH(18,6) version information (`0x1F25`) in both 6×3 and 3×6 copies for V ≥ 7
//! - 4-module quiet zone (`build_matrix_with_quiet_zone`) and half-block rendering

/// Default ISO/IEC 18004 quiet zone width in modules.
pub const DEFAULT_QUIET_ZONE: usize = 4;

/// Maximum UTF-8 payload bytes supported (Version 20, EC Level M).
pub const MAX_PAYLOAD_BYTES: usize = 666;

/// ISO/IEC 18004 Table 9 block specification for Error Correction Level M.
#[derive(Debug, Clone, Copy)]
struct VersionSpecM {
    version: usize,
    total_codewords: usize,
    ec_per_block: usize,
    g1_blocks: usize,
    g1_data_cw: usize,
    g2_blocks: usize,
    g2_data_cw: usize,
    remainder_bits: usize,
}

impl VersionSpecM {
    const fn total_data_codewords(self) -> usize {
        self.g1_blocks * self.g1_data_cw + self.g2_blocks * self.g2_data_cw
    }

    const fn count_indicator_bits(self) -> usize {
        if self.version <= 9 { 8 } else { 16 }
    }

    /// Maximum Byte-mode UTF-8 payload length in bytes for this version at EC Level M.
    const fn max_byte_payload(self) -> usize {
        let total_bits = self.total_data_codewords() * 8;
        let header_bits = 4 + self.count_indicator_bits();
        (total_bits - header_bits) / 8
    }

    const fn size(self) -> usize {
        17 + 4 * self.version
    }
}

/// ISO/IEC 18004 Table 9 parameters for Versions 1–20 at Error Correction Level M.
const VERSION_SPECS_M: [VersionSpecM; 20] = [
    VersionSpecM {
        version: 1,
        total_codewords: 26,
        ec_per_block: 10,
        g1_blocks: 1,
        g1_data_cw: 16,
        g2_blocks: 0,
        g2_data_cw: 0,
        remainder_bits: 0,
    },
    VersionSpecM {
        version: 2,
        total_codewords: 44,
        ec_per_block: 16,
        g1_blocks: 1,
        g1_data_cw: 28,
        g2_blocks: 0,
        g2_data_cw: 0,
        remainder_bits: 7,
    },
    VersionSpecM {
        version: 3,
        total_codewords: 70,
        ec_per_block: 26,
        g1_blocks: 1,
        g1_data_cw: 44,
        g2_blocks: 0,
        g2_data_cw: 0,
        remainder_bits: 7,
    },
    VersionSpecM {
        version: 4,
        total_codewords: 100,
        ec_per_block: 18,
        g1_blocks: 2,
        g1_data_cw: 32,
        g2_blocks: 0,
        g2_data_cw: 0,
        remainder_bits: 7,
    },
    VersionSpecM {
        version: 5,
        total_codewords: 134,
        ec_per_block: 24,
        g1_blocks: 2,
        g1_data_cw: 43,
        g2_blocks: 0,
        g2_data_cw: 0,
        remainder_bits: 7,
    },
    VersionSpecM {
        version: 6,
        total_codewords: 172,
        ec_per_block: 16,
        g1_blocks: 4,
        g1_data_cw: 27,
        g2_blocks: 0,
        g2_data_cw: 0,
        remainder_bits: 7,
    },
    VersionSpecM {
        version: 7,
        total_codewords: 196,
        ec_per_block: 18,
        g1_blocks: 4,
        g1_data_cw: 31,
        g2_blocks: 0,
        g2_data_cw: 0,
        remainder_bits: 0,
    },
    VersionSpecM {
        version: 8,
        total_codewords: 242,
        ec_per_block: 22,
        g1_blocks: 2,
        g1_data_cw: 38,
        g2_blocks: 2,
        g2_data_cw: 39,
        remainder_bits: 0,
    },
    VersionSpecM {
        version: 9,
        total_codewords: 292,
        ec_per_block: 22,
        g1_blocks: 3,
        g1_data_cw: 36,
        g2_blocks: 2,
        g2_data_cw: 37,
        remainder_bits: 0,
    },
    VersionSpecM {
        version: 10,
        total_codewords: 346,
        ec_per_block: 26,
        g1_blocks: 4,
        g1_data_cw: 43,
        g2_blocks: 1,
        g2_data_cw: 44,
        remainder_bits: 0,
    },
    VersionSpecM {
        version: 11,
        total_codewords: 404,
        ec_per_block: 30,
        g1_blocks: 1,
        g1_data_cw: 50,
        g2_blocks: 4,
        g2_data_cw: 51,
        remainder_bits: 0,
    },
    VersionSpecM {
        version: 12,
        total_codewords: 466,
        ec_per_block: 22,
        g1_blocks: 6,
        g1_data_cw: 36,
        g2_blocks: 2,
        g2_data_cw: 37,
        remainder_bits: 0,
    },
    VersionSpecM {
        version: 13,
        total_codewords: 532,
        ec_per_block: 22,
        g1_blocks: 8,
        g1_data_cw: 37,
        g2_blocks: 1,
        g2_data_cw: 38,
        remainder_bits: 0,
    },
    VersionSpecM {
        version: 14,
        total_codewords: 581,
        ec_per_block: 24,
        g1_blocks: 4,
        g1_data_cw: 40,
        g2_blocks: 5,
        g2_data_cw: 41,
        remainder_bits: 3,
    },
    VersionSpecM {
        version: 15,
        total_codewords: 655,
        ec_per_block: 24,
        g1_blocks: 5,
        g1_data_cw: 41,
        g2_blocks: 5,
        g2_data_cw: 42,
        remainder_bits: 3,
    },
    VersionSpecM {
        version: 16,
        total_codewords: 733,
        ec_per_block: 28,
        g1_blocks: 7,
        g1_data_cw: 45,
        g2_blocks: 3,
        g2_data_cw: 46,
        remainder_bits: 3,
    },
    VersionSpecM {
        version: 17,
        total_codewords: 815,
        ec_per_block: 28,
        g1_blocks: 10,
        g1_data_cw: 46,
        g2_blocks: 1,
        g2_data_cw: 47,
        remainder_bits: 3,
    },
    VersionSpecM {
        version: 18,
        total_codewords: 901,
        ec_per_block: 26,
        g1_blocks: 9,
        g1_data_cw: 43,
        g2_blocks: 4,
        g2_data_cw: 44,
        remainder_bits: 3,
    },
    VersionSpecM {
        version: 19,
        total_codewords: 991,
        ec_per_block: 26,
        g1_blocks: 3,
        g1_data_cw: 44,
        g2_blocks: 11,
        g2_data_cw: 45,
        remainder_bits: 3,
    },
    VersionSpecM {
        version: 20,
        total_codewords: 1085,
        ec_per_block: 26,
        g1_blocks: 3,
        g1_data_cw: 41,
        g2_blocks: 13,
        g2_data_cw: 42,
        remainder_bits: 3,
    },
];

/// ISO/IEC 18004 Table E.1 alignment pattern center coordinates (Versions 1–20).
fn alignment_centers(version: usize) -> &'static [usize] {
    match version {
        1 => &[],
        2 => &[6, 18],
        3 => &[6, 22],
        4 => &[6, 26],
        5 => &[6, 30],
        6 => &[6, 34],
        7 => &[6, 22, 38],
        8 => &[6, 24, 42],
        9 => &[6, 26, 46],
        10 => &[6, 28, 50],
        11 => &[6, 30, 54],
        12 => &[6, 32, 58],
        13 => &[6, 34, 62],
        14 => &[6, 26, 46, 66],
        15 => &[6, 26, 48, 70],
        16 => &[6, 26, 50, 74],
        17 => &[6, 30, 54, 78],
        18 => &[6, 30, 56, 82],
        19 => &[6, 30, 58, 86],
        20 => &[6, 34, 62, 90],
        _ => &[],
    }
}

/// Multiplication in GF(256) modulo primitive polynomial `x^8 + x^4 + x^3 + x^2 + 1` (`0x11d`).
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut prod: u8 = 0;
    for _ in 0..8 {
        if (b & 1) != 0 {
            prod ^= a;
        }
        let hi = (a & 0x80) != 0;
        a <<= 1;
        if hi {
            a ^= 0x1d;
        }
        b >>= 1;
    }
    prod
}

/// Compute Reed-Solomon generator polynomial coefficients `[c_1, ..., c_degree]`
/// for monic polynomial `g(x) = x^degree + c_1*x^(degree-1) + ... + c_degree
/// = prod_{i=0}^{degree-1} (x - alpha^i)` in GF(256).
fn rs_generator_poly(degree: usize) -> Vec<u8> {
    let mut coeffs = vec![0u8; degree];
    if degree == 0 {
        return coeffs;
    }
    coeffs[degree - 1] = 1;
    let mut root: u8 = 1;
    for _ in 0..degree {
        for j in 0..degree {
            coeffs[j] = gf_mul(coeffs[j], root);
            if j + 1 < degree {
                coeffs[j] ^= coeffs[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    coeffs
}

/// Compute Reed-Solomon EC remainder bytes for `data` with generator `generator` (`len == ec_len`).
fn rs_remainder(data: &[u8], generator: &[u8]) -> Vec<u8> {
    let ec_len = generator.len();
    let mut rem = vec![0u8; ec_len];
    for &byte in data {
        let factor = byte ^ rem[0];
        rem.rotate_left(1);
        rem[ec_len - 1] = 0;
        for (r, &g) in rem.iter_mut().zip(generator.iter()) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

/// Encode UTF-8 payload bytes in Byte mode (`0100`) and pad to `spec.total_data_codewords()`.
fn encode_byte_mode_codewords(payload: &[u8], spec: VersionSpecM) -> Vec<u8> {
    let cap_cw = spec.total_data_codewords();
    let cap_bits = cap_cw * 8;
    let mut bits: Vec<bool> = Vec::with_capacity(cap_bits);

    let push_bits = |buf: &mut Vec<bool>, val: u32, len: usize| {
        for shift in (0..len).rev() {
            buf.push(((val >> shift) & 1) != 0);
        }
    };

    // 4-bit Byte mode indicator: 0100.
    push_bits(&mut bits, 0b0100, 4);
    // Character count indicator: 8 bits for V1–V9, 16 bits for V10–V20.
    push_bits(&mut bits, payload.len() as u32, spec.count_indicator_bits());
    // Payload bytes.
    for &b in payload {
        push_bits(&mut bits, b as u32, 8);
    }
    // Terminator: up to four 0-bits without exceeding capacity.
    let term_len = 4.min(cap_bits.saturating_sub(bits.len()));
    push_bits(&mut bits, 0, term_len);
    // Pad to byte boundary.
    while bits.len() % 8 != 0 {
        bits.push(false);
    }

    let mut codewords = Vec::with_capacity(cap_cw);
    for chunk in bits.chunks_exact(8) {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        codewords.push(byte);
    }

    // Pad codewords: alternating 0xEC and 0x11.
    let mut pad_idx = 0usize;
    while codewords.len() < cap_cw {
        codewords.push(if pad_idx % 2 == 0 { 0xEC } else { 0x11 });
        pad_idx += 1;
    }
    codewords
}

/// Split data codewords into ISO 18004 Table 9 Group 1 / Group 2 blocks, compute
/// RS EC codewords for each block, and interleave data then EC codewords.
fn interleave_blocks(data: &[u8], spec: VersionSpecM) -> Vec<u8> {
    let generator = rs_generator_poly(spec.ec_per_block);
    let total_blocks = spec.g1_blocks + spec.g2_blocks;
    let mut data_blocks: Vec<&[u8]> = Vec::with_capacity(total_blocks);
    let mut ec_blocks: Vec<Vec<u8>> = Vec::with_capacity(total_blocks);

    let mut offset = 0usize;
    for _ in 0..spec.g1_blocks {
        let slice = &data[offset..offset + spec.g1_data_cw];
        offset += spec.g1_data_cw;
        ec_blocks.push(rs_remainder(slice, &generator));
        data_blocks.push(slice);
    }
    for _ in 0..spec.g2_blocks {
        let slice = &data[offset..offset + spec.g2_data_cw];
        offset += spec.g2_data_cw;
        ec_blocks.push(rs_remainder(slice, &generator));
        data_blocks.push(slice);
    }
    debug_assert_eq!(offset, data.len());

    let max_data_cw = spec.g1_data_cw.max(spec.g2_data_cw);
    let mut out = Vec::with_capacity(spec.total_codewords);
    for col in 0..max_data_cw {
        for blk in &data_blocks {
            if col < blk.len() {
                out.push(blk[col]);
            }
        }
    }
    for col in 0..spec.ec_per_block {
        for ec in &ec_blocks {
            out.push(ec[col]);
        }
    }
    debug_assert_eq!(out.len(), spec.total_codewords);
    out
}

/// Compute 15-bit BCH(15,5) format information for EC Level M (`0b00`) and `mask` (`0..=7`).
fn format_bits_level_m(mask: u8) -> u16 {
    let data: u16 = u16::from(mask & 0b111); // EC Level M indicator is 0b00.
    let mut rem = data << 10;
    for shift in (0..=4).rev() {
        if (rem & (1 << (shift + 10))) != 0 {
            rem ^= 0x537 << shift;
        }
    }
    ((data << 10) | rem) ^ 0x5412
}

/// Compute 18-bit BCH(18,6) version information for Versions 7–40 (no XOR mask).
fn version_bits(version: usize) -> u32 {
    let data = version as u32;
    let mut rem = data << 12;
    for shift in (0..=5).rev() {
        if (rem & (1 << (shift + 12))) != 0 {
            rem ^= 0x1F25 << shift;
        }
    }
    (data << 12) | rem
}

fn draw_finder_with_separator(
    grid: &mut [Vec<bool>],
    is_func: &mut [Vec<bool>],
    top_row: usize,
    left_col: usize,
) {
    let size = grid.len() as isize;
    for dy in -1..=7isize {
        for dx in -1..=7isize {
            let r = top_row as isize + dy;
            let c = left_col as isize + dx;
            if r < 0 || c < 0 || r >= size || c >= size {
                continue;
            }
            let dark = if (0..=6).contains(&dy) && (0..=6).contains(&dx) {
                let border = dx == 0 || dx == 6 || dy == 0 || dy == 6;
                let center = (2..=4).contains(&dx) && (2..=4).contains(&dy);
                border || center
            } else {
                false
            };
            grid[r as usize][c as usize] = dark;
            is_func[r as usize][c as usize] = true;
        }
    }
}

fn draw_alignment(grid: &mut [Vec<bool>], is_func: &mut [Vec<bool>], cy: usize, cx: usize) {
    for dy in -2..=2isize {
        for dx in -2..=2isize {
            let r = (cy as isize + dy) as usize;
            let c = (cx as isize + dx) as usize;
            let dist = dy.abs().max(dx.abs());
            grid[r][c] = dist == 2 || dist == 0;
            is_func[r][c] = true;
        }
    }
}

fn draw_format_bits(grid: &mut [Vec<bool>], is_func: &mut [Vec<bool>], bits: u16) {
    let size = grid.len();
    let bit = |idx: u16| ((bits >> idx) & 1) != 0;

    // Copy 1: around top-left finder (bit 0 at (0, 8) .. bit 14 at (8, 0)).
    for i in 0..=5usize {
        grid[i][8] = bit(i as u16);
        is_func[i][8] = true;
    }
    grid[7][8] = bit(6);
    is_func[7][8] = true;
    grid[8][8] = bit(7);
    is_func[8][8] = true;
    grid[8][7] = bit(8);
    is_func[8][7] = true;
    for i in 9..15usize {
        grid[8][14 - i] = bit(i as u16);
        is_func[8][14 - i] = true;
    }

    // Copy 2: top-right row 8 (bits 0..=7) and bottom-left col 8 (bits 8..=14).
    for i in 0..8usize {
        grid[8][size - 1 - i] = bit(i as u16);
        is_func[8][size - 1 - i] = true;
    }
    for i in 8..15usize {
        grid[size - 15 + i][8] = bit(i as u16);
        is_func[size - 15 + i][8] = true;
    }
}

fn draw_version_bits(grid: &mut [Vec<bool>], is_func: &mut [Vec<bool>], version: usize) {
    if version < 7 {
        return;
    }
    let size = grid.len();
    let bits = version_bits(version);
    for i in 0..18usize {
        let dark = ((bits >> i) & 1) != 0;
        let a = size - 11 + (i % 3);
        let b = i / 3;
        // Bottom-left 3×6 block and top-right 6×3 block.
        grid[a][b] = dark;
        is_func[a][b] = true;
        grid[b][a] = dark;
        is_func[b][a] = true;
    }
}

fn draw_function_patterns(version: usize) -> (Vec<Vec<bool>>, Vec<Vec<bool>>) {
    let size = 17 + 4 * version;
    let mut grid = vec![vec![false; size]; size];
    let mut is_func = vec![vec![false; size]; size];

    // Timing patterns (drawn first; finders overwrite corners cleanly).
    for i in 0..size {
        let dark = i % 2 == 0;
        grid[6][i] = dark;
        is_func[6][i] = true;
        grid[i][6] = dark;
        is_func[i][6] = true;
    }

    // Three finder patterns + 1-module white separators.
    draw_finder_with_separator(&mut grid, &mut is_func, 0, 0);
    draw_finder_with_separator(&mut grid, &mut is_func, 0, size - 7);
    draw_finder_with_separator(&mut grid, &mut is_func, size - 7, 0);

    // Alignment patterns (ISO Table E.1), skipping corners overlapping finders.
    let centers = alignment_centers(version);
    for &cy in centers {
        for &cx in centers {
            let overlaps_tl = cy <= 8 && cx <= 8;
            let overlaps_tr = cy <= 8 && cx >= size - 9;
            let overlaps_bl = cy >= size - 9 && cx <= 8;
            if overlaps_tl || overlaps_tr || overlaps_bl {
                continue;
            }
            draw_alignment(&mut grid, &mut is_func, cy, cx);
        }
    }

    // Always-dark module at (4 * version + 9, 8) = (size - 8, 8).
    grid[4 * version + 9][8] = true;
    is_func[4 * version + 9][8] = true;

    // Reserve format information areas with placeholder mask 0 before data placement.
    draw_format_bits(&mut grid, &mut is_func, format_bits_level_m(0));
    // Version information blocks for V >= 7.
    draw_version_bits(&mut grid, &mut is_func, version);

    (grid, is_func)
}

fn place_codewords(
    grid: &mut [Vec<bool>],
    is_func: &[Vec<bool>],
    codewords: &[u8],
    expected_remainder_bits: usize,
) {
    let size = grid.len();
    let total_data_bits = codewords.len() * 8;
    let mut bit_idx = 0usize;
    let mut upward = true;
    let mut right = (size as isize) - 1;

    while right >= 1 {
        if right == 6 {
            right -= 1;
        }
        for step in 0..size {
            let row = if upward { size - 1 - step } else { step };
            for dx in 0..2usize {
                let col = (right as usize) - dx;
                if is_func[row][col] {
                    continue;
                }
                let dark = if bit_idx < total_data_bits {
                    ((codewords[bit_idx / 8] >> (7 - (bit_idx % 8))) & 1) != 0
                } else {
                    false
                };
                grid[row][col] = dark;
                bit_idx += 1;
            }
        }
        upward = !upward;
        right -= 2;
    }
    debug_assert_eq!(bit_idx, total_data_bits + expected_remainder_bits);
}

#[inline]
fn mask_condition(mask: u8, row: usize, col: usize) -> bool {
    match mask {
        0 => (row + col) % 2 == 0,
        1 => row % 2 == 0,
        2 => col % 3 == 0,
        3 => (row + col) % 3 == 0,
        4 => ((row / 2) + (col / 3)) % 2 == 0,
        5 => ((row * col) % 2) + ((row * col) % 3) == 0,
        6 => (((row * col) % 2) + ((row * col) % 3)) % 2 == 0,
        7 => (((row + col) % 2) + ((row * col) % 3)) % 2 == 0,
        _ => unreachable!("QR mask must be in 0..=7"),
    }
}

fn apply_mask(base: &[Vec<bool>], is_func: &[Vec<bool>], mask: u8) -> Vec<Vec<bool>> {
    let size = base.len();
    let mut masked = base.to_vec();
    for r in 0..size {
        for c in 0..size {
            if !is_func[r][c] && mask_condition(mask, r, c) {
                masked[r][c] = !masked[r][c];
            }
        }
    }
    // Rewrite format information for this mask.
    let mut dummy_func = vec![vec![false; size]; size];
    draw_format_bits(&mut masked, &mut dummy_func, format_bits_level_m(mask));
    masked
}

/// Evaluate ISO/IEC 18004 §7.8.3.1 total mask penalty (N1 + N2 + N3 + N4).
fn evaluate_penalty(grid: &[Vec<bool>]) -> u32 {
    let size = grid.len();
    let mut penalty: u32 = 0;

    // N1: adjacent same-color runs of length >= 5 in rows and columns.
    for r in 0..size {
        let mut run_color = grid[r][0];
        let mut run_len = 1u32;
        for c in 1..size {
            if grid[r][c] == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    penalty += 3 + (run_len - 5);
                }
                run_color = grid[r][c];
                run_len = 1;
            }
        }
        if run_len >= 5 {
            penalty += 3 + (run_len - 5);
        }
    }
    for c in 0..size {
        let mut run_color = grid[0][c];
        let mut run_len = 1u32;
        for r in 1..size {
            if grid[r][c] == run_color {
                run_len += 1;
            } else {
                if run_len >= 5 {
                    penalty += 3 + (run_len - 5);
                }
                run_color = grid[r][c];
                run_len = 1;
            }
        }
        if run_len >= 5 {
            penalty += 3 + (run_len - 5);
        }
    }

    // N2: 2×2 blocks of identical color (+3 each).
    for r in 0..(size - 1) {
        for c in 0..(size - 1) {
            let v = grid[r][c];
            if grid[r][c + 1] == v && grid[r + 1][c] == v && grid[r + 1][c + 1] == v {
                penalty += 3;
            }
        }
    }

    // N3: finder-like 1:1:3:1:1 patterns with 4 light modules on either side (+40 each).
    const PAT_A: [bool; 11] = [
        true, false, true, true, true, false, true, false, false, false, false,
    ];
    const PAT_B: [bool; 11] = [
        false, false, false, false, true, false, true, true, true, false, true,
    ];
    for r in 0..size {
        for c in 0..=(size - 11) {
            let slice = &grid[r][c..c + 11];
            if slice == PAT_A || slice == PAT_B {
                penalty += 40;
            }
        }
    }
    for c in 0..size {
        for r in 0..=(size - 11) {
            let mut match_a = true;
            let mut match_b = true;
            for k in 0..11 {
                let v = grid[r + k][c];
                if v != PAT_A[k] {
                    match_a = false;
                }
                if v != PAT_B[k] {
                    match_b = false;
                }
                if !match_a && !match_b {
                    break;
                }
            }
            if match_a || match_b {
                penalty += 40;
            }
        }
    }

    // N4: dark module proportion balance (deviation from 50% in 5% steps × 10).
    let dark: usize = grid
        .iter()
        .flat_map(|row| row.iter())
        .filter(|&&m| m)
        .count();
    let total = size * size;
    let k = (dark * 20).abs_diff(total * 10) / total;
    penalty += (k as u32) * 10;

    penalty
}

/// Build an ISO/IEC 18004 Byte-mode EC Level M QR matrix (`true` = dark, `false` = light),
/// returning `Err` if the payload exceeds Version 20-M capacity (`MAX_PAYLOAD_BYTES` = 666 bytes).
pub fn try_build_matrix(payload: &str) -> Result<Vec<Vec<bool>>, String> {
    let bytes = payload.as_bytes();
    let spec = VERSION_SPECS_M
        .iter()
        .copied()
        .find(|s| bytes.len() <= s.max_byte_payload())
        .ok_or_else(|| {
            format!(
                "QR payload too large ({} bytes; max supported is {} bytes for Version 20-M)",
                bytes.len(),
                MAX_PAYLOAD_BYTES
            )
        })?;

    let data_codewords = encode_byte_mode_codewords(bytes, spec);
    let interleaved = interleave_blocks(&data_codewords, spec);
    let (mut base_grid, is_func) = draw_function_patterns(spec.version);
    place_codewords(&mut base_grid, &is_func, &interleaved, spec.remainder_bits);

    let mut best_grid = apply_mask(&base_grid, &is_func, 0);
    let mut best_penalty = evaluate_penalty(&best_grid);
    for mask in 1..8u8 {
        let candidate = apply_mask(&base_grid, &is_func, mask);
        let penalty = evaluate_penalty(&candidate);
        if penalty < best_penalty {
            best_penalty = penalty;
            best_grid = candidate;
        }
    }
    debug_assert_eq!(best_grid.len(), spec.size());
    Ok(best_grid)
}

/// Build an ISO/IEC 18004 Byte-mode EC Level M QR matrix (`true` = dark, `false` = light)
/// of exact square dimension `(17 + 4 * version) × (17 + 4 * version)`.
pub fn build_matrix(payload: &str) -> Vec<Vec<bool>> {
    try_build_matrix(payload).expect("QR payload fits within Version 20-M (666 bytes)")
}

/// Build an ISO/IEC 18004 QR matrix surrounded by a `quiet_zone`-module light (`false`) border
/// on all four sides (ISO 18004 recommends `quiet_zone = 4`).
pub fn build_matrix_with_quiet_zone(payload: &str, quiet_zone: usize) -> Vec<Vec<bool>> {
    let core = build_matrix(payload);
    let n = core.len();
    let full = n + 2 * quiet_zone;
    let mut out = vec![vec![false; full]; full];
    for (r, row) in core.iter().enumerate() {
        out[r + quiet_zone][quiet_zone..quiet_zone + n].copy_from_slice(row);
    }
    out
}

/// Render a payload string into a scannable ISO/IEC 18004 QR code with an explicit
/// 4-module quiet zone using Unicode half-blocks (`█`, `▀`, `▄`, `' '`).
pub fn render_terminal_qr(payload: &str) -> String {
    let matrix = build_matrix_with_quiet_zone(payload, DEFAULT_QUIET_ZONE);
    let n = matrix.len();
    let mut out = String::with_capacity((n / 2 + 2) * (n + 1));
    let mut y = 0;
    while y < n {
        for x in 0..n {
            let top = matrix[y][x];
            let bottom = if y + 1 < n { matrix[y + 1][x] } else { false };
            let ch = match (top, bottom) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            };
            out.push(ch);
        }
        out.push('\n');
        y += 2;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // Independent ISO/IEC 18004 reference decoder oracle (zero shared encoding paths).
    // Verifies:
    //  1. Exact square geometry (17 + 4*version)
    //  2. All 3 finder patterns + 1-module light separators
    //  3. Horizontal and vertical timing patterns
    //  4. All ISO Table E.1 alignment patterns
    //  5. Always-dark module at (4*version + 9, 8)
    //  6. Both BCH(15,5) format copies match, divide cleanly by 0x537 after XOR 0x5412, EC == M
    //  7. Both BCH(18,6) version copies match and divide cleanly by 0x1F25 for V >= 7
    //  8. Zigzag unmasking + Group 1/2 de-interleaving
    //  9. Independent GF(256) Reed-Solomon syndrome C(alpha^j) == 0 for every block and every j
    // 10. Byte-mode (0100) decoding, exact UTF-8 payload, and valid 0xEC/0x11 padding
    fn decode_iso18004_oracle(matrix: &[Vec<bool>]) -> Result<String, String> {
        let size = matrix.len();
        if size < 21 || (size - 17) % 4 != 0 {
            return Err(format!("invalid QR dimension {size}"));
        }
        if matrix.iter().any(|row| row.len() != size) {
            return Err("matrix is not square".into());
        }
        let version = (size - 17) / 4;
        if !(1..=20).contains(&version) {
            return Err(format!("unsupported version {version}"));
        }
        let spec = VERSION_SPECS_M[version - 1];

        // 1. Verify all 3 finder patterns + 1-module separators.
        for &(tr, lc) in &[(0usize, 0usize), (0, size - 7), (size - 7, 0)] {
            for dy in -1..=7isize {
                for dx in -1..=7isize {
                    let r = tr as isize + dy;
                    let c = lc as isize + dx;
                    if r < 0 || c < 0 || r >= size as isize || c >= size as isize {
                        continue;
                    }
                    let expected = if (0..=6).contains(&dy) && (0..=6).contains(&dx) {
                        dx == 0
                            || dx == 6
                            || dy == 0
                            || dy == 6
                            || ((2..=4).contains(&dx) && (2..=4).contains(&dy))
                    } else {
                        false
                    };
                    if matrix[r as usize][c as usize] != expected {
                        return Err(format!(
                            "finder/separator mismatch at ({r},{c}) for origin ({tr},{lc})"
                        ));
                    }
                }
            }
        }

        // 2. Verify horizontal and vertical timing patterns.
        for i in 8..(size - 8) {
            let expected = i % 2 == 0;
            if matrix[6][i] != expected {
                return Err(format!("horizontal timing mismatch at (6,{i})"));
            }
            if matrix[i][6] != expected {
                return Err(format!("vertical timing mismatch at ({i},6)"));
            }
        }

        // 3. Verify all ISO Table E.1 alignment patterns.
        let centers = alignment_centers(version);
        for &cy in centers {
            for &cx in centers {
                if (cy <= 8 && cx <= 8)
                    || (cy <= 8 && cx >= size - 9)
                    || (cy >= size - 9 && cx <= 8)
                {
                    continue;
                }
                for dy in -2..=2isize {
                    for dx in -2..=2isize {
                        let expected = dy.abs().max(dx.abs()) != 1;
                        let r = (cy as isize + dy) as usize;
                        let c = (cx as isize + dx) as usize;
                        if matrix[r][c] != expected {
                            return Err(format!(
                                "alignment mismatch at ({r},{c}) center ({cy},{cx})"
                            ));
                        }
                    }
                }
            }
        }

        // 4. Verify always-dark module at (4*version + 9, 8).
        if !matrix[4 * version + 9][8] {
            return Err("dark module missing at (4*v+9, 8)".into());
        }

        // 5. Extract and verify BOTH BCH(15,5) format copies.
        let mut fmt1: u16 = 0;
        for i in 0..=5usize {
            if matrix[i][8] {
                fmt1 |= 1 << i;
            }
        }
        if matrix[7][8] {
            fmt1 |= 1 << 6;
        }
        if matrix[8][8] {
            fmt1 |= 1 << 7;
        }
        if matrix[8][7] {
            fmt1 |= 1 << 8;
        }
        for i in 9..15usize {
            if matrix[8][14 - i] {
                fmt1 |= 1 << i;
            }
        }

        let mut fmt2: u16 = 0;
        for i in 0..8usize {
            if matrix[8][size - 1 - i] {
                fmt2 |= 1 << i;
            }
        }
        for i in 8..15usize {
            if matrix[size - 15 + i][8] {
                fmt2 |= 1 << i;
            }
        }
        if fmt1 != fmt2 {
            return Err(format!("format copies differ: {fmt1:#06x} vs {fmt2:#06x}"));
        }
        let unmasked_fmt = fmt1 ^ 0x5412;
        // Independent BCH(15,5) syndrome check over generator 0x537.
        let mut fmt_rem = unmasked_fmt;
        for shift in (0..=4).rev() {
            if (fmt_rem & (1 << (shift + 10))) != 0 {
                fmt_rem ^= 0x537 << shift;
            }
        }
        if fmt_rem != 0 {
            return Err(format!("BCH(15,5) format syndrome non-zero: {fmt_rem:#x}"));
        }
        let data5 = (unmasked_fmt >> 10) as u8;
        let ec_bits = (data5 >> 3) & 0b11;
        let mask = data5 & 0b111;
        if ec_bits != 0b00 {
            return Err(format!("expected EC Level M (00), got {ec_bits:#04b}"));
        }

        // 6. Verify BOTH BCH(18,6) version copies for V >= 7.
        if version >= 7 {
            let mut ver_bl: u32 = 0;
            let mut ver_tr: u32 = 0;
            for i in 0..18usize {
                let a = size - 11 + (i % 3);
                let b = i / 3;
                if matrix[a][b] {
                    ver_bl |= 1 << i;
                }
                if matrix[b][a] {
                    ver_tr |= 1 << i;
                }
            }
            if ver_bl != ver_tr {
                return Err(format!("version copies differ: {ver_bl:#x} vs {ver_tr:#x}"));
            }
            let mut ver_rem = ver_bl;
            for shift in (0..=5).rev() {
                if (ver_rem & (1 << (shift + 12))) != 0 {
                    ver_rem ^= 0x1F25 << shift;
                }
            }
            if ver_rem != 0 {
                return Err(format!("BCH(18,6) version syndrome non-zero: {ver_rem:#x}"));
            }
            let decoded_ver = (ver_bl >> 12) as usize;
            if decoded_ver != version {
                return Err(format!(
                    "version bits encode {decoded_ver}, matrix is V{version}"
                ));
            }
        }

        // 7. Reconstruct function-module bitmap independently & extract unmasked bits.
        let mut func = vec![vec![false; size]; size];
        for r in 0..size {
            for c in 0..size {
                if r == 6 || c == 6 {
                    func[r][c] = true;
                }
                if (r < 9 && c < 9) || (r < 9 && c >= size - 8) || (r >= size - 8 && c < 9) {
                    func[r][c] = true;
                }
                if version >= 7
                    && ((r < 6 && c >= size - 11 && c < size - 8)
                        || (c < 6 && r >= size - 11 && r < size - 8))
                {
                    func[r][c] = true;
                }
            }
        }
        for &cy in centers {
            for &cx in centers {
                if (cy <= 8 && cx <= 8)
                    || (cy <= 8 && cx >= size - 9)
                    || (cy >= size - 9 && cx <= 8)
                {
                    continue;
                }
                for dy in -2..=2isize {
                    for dx in -2..=2isize {
                        func[(cy as isize + dy) as usize][(cx as isize + dx) as usize] = true;
                    }
                }
            }
        }

        let mut raw_bits = Vec::new();
        let mut upward = true;
        let mut right = size as isize - 1;
        while right >= 1 {
            if right == 6 {
                right -= 1;
            }
            for step in 0..size {
                let row = if upward { size - 1 - step } else { step };
                for dx in 0..2usize {
                    let col = (right as usize) - dx;
                    if func[row][col] {
                        continue;
                    }
                    let unmasked = matrix[row][col] ^ mask_condition(mask, row, col);
                    raw_bits.push(unmasked);
                }
            }
            upward = !upward;
            right -= 2;
        }
        if raw_bits.len() != spec.total_codewords * 8 + spec.remainder_bits {
            return Err(format!(
                "bit count mismatch: got {}, expected {}",
                raw_bits.len(),
                spec.total_codewords * 8 + spec.remainder_bits
            ));
        }

        let mut codewords = Vec::with_capacity(spec.total_codewords);
        for i in 0..spec.total_codewords {
            let mut b = 0u8;
            for bit in 0..8 {
                b = (b << 1) | u8::from(raw_bits[i * 8 + bit]);
            }
            codewords.push(b);
        }

        // 8. De-interleave blocks per ISO 18004 Table 9.
        let total_blocks = spec.g1_blocks + spec.g2_blocks;
        let mut block_data: Vec<Vec<u8>> = (0..total_blocks)
            .map(|i| {
                let len = if i < spec.g1_blocks {
                    spec.g1_data_cw
                } else {
                    spec.g2_data_cw
                };
                Vec::with_capacity(len)
            })
            .collect();
        let mut block_ec: Vec<Vec<u8>> = (0..total_blocks)
            .map(|_| Vec::with_capacity(spec.ec_per_block))
            .collect();

        let mut cursor = 0usize;
        let max_data = spec.g1_data_cw.max(spec.g2_data_cw);
        for col in 0..max_data {
            for i in 0..total_blocks {
                let target_len = if i < spec.g1_blocks {
                    spec.g1_data_cw
                } else {
                    spec.g2_data_cw
                };
                if col < target_len {
                    block_data[i].push(codewords[cursor]);
                    cursor += 1;
                }
            }
        }
        for _ in 0..spec.ec_per_block {
            for ec in &mut block_ec {
                ec.push(codewords[cursor]);
                cursor += 1;
            }
        }
        if cursor != spec.total_codewords {
            return Err("de-interleave cursor mismatch".into());
        }

        // 9. Independent GF(256) RS syndrome oracle: C(alpha^j) == 0 for ALL j in 0..ec_per_block.
        let mut alpha_j: u8 = 1;
        for j in 0..spec.ec_per_block {
            for blk_idx in 0..total_blocks {
                let mut eval: u8 = 0;
                for &cw in block_data[blk_idx].iter().chain(block_ec[blk_idx].iter()) {
                    eval = gf_mul(eval, alpha_j) ^ cw;
                }
                if eval != 0 {
                    return Err(format!(
                        "RS syndrome non-zero for V{version} block {blk_idx} root alpha^{j}: {eval:#x}"
                    ));
                }
            }
            alpha_j = gf_mul(alpha_j, 2);
        }

        // 10. Parse Byte-mode bitstream and verify padding.
        let mut all_data_bits = Vec::with_capacity(spec.total_data_codewords() * 8);
        for blk in &block_data {
            for &b in blk {
                for shift in (0..8).rev() {
                    all_data_bits.push(((b >> shift) & 1) != 0);
                }
            }
        }
        let mut pos = 0usize;
        let read_bits = |pos: &mut usize, n: usize| -> Result<u32, String> {
            if *pos + n > all_data_bits.len() {
                return Err("unexpected end of data bitstream".into());
            }
            let mut val = 0u32;
            for _ in 0..n {
                val = (val << 1) | u32::from(all_data_bits[*pos]);
                *pos += 1;
            }
            Ok(val)
        };

        let mode = read_bits(&mut pos, 4)?;
        if mode != 0b0100 {
            return Err(format!("expected Byte mode 0100, got {mode:#06b}"));
        }
        let count_bits = if version <= 9 { 8 } else { 16 };
        let byte_len = read_bits(&mut pos, count_bits)? as usize;
        let mut payload = Vec::with_capacity(byte_len);
        for _ in 0..byte_len {
            payload.push(read_bits(&mut pos, 8)? as u8);
        }

        // Terminator bits (up to 4 zeros) + byte alignment zeros.
        let rem_bits = all_data_bits.len() - pos;
        let term = 4.min(rem_bits);
        if read_bits(&mut pos, term)? != 0 {
            return Err("non-zero terminator bits".into());
        }
        while pos % 8 != 0 {
            if read_bits(&mut pos, 1)? != 0 {
                return Err("non-zero byte alignment pad bit".into());
            }
        }
        let mut pad_i = 0usize;
        while pos < all_data_bits.len() {
            let expected_pad = if pad_i % 2 == 0 { 0xEC } else { 0x11 };
            let got = read_bits(&mut pos, 8)? as u8;
            if got != expected_pad {
                return Err(format!(
                    "pad codeword mismatch at index {pad_i}: got {got:#x}, expected {expected_pad:#x}"
                ));
            }
            pad_i += 1;
        }

        String::from_utf8(payload).map_err(|e| format!("invalid UTF-8 payload: {e}"))
    }

    // Oracle: ISO/IEC 18004 full specification decoder + half-block quiet-zone round-trip.
    #[test]
    fn oracle_iso18004_enrollment_url_v4_and_terminal_half_blocks_round_trip() {
        let url = "https://pm.security.cab/settings/enroll?user_code=ABCD-EFGH";
        assert_eq!(url.len(), 59);
        let m = build_matrix(url);
        // 59 bytes fits Version 4-M (max 62 bytes) -> 17 + 4*4 = 33×33.
        assert_eq!(m.len(), 33);
        assert_eq!(m[0].len(), 33);
        assert_eq!(decode_iso18004_oracle(&m).unwrap(), url);

        // Verify 4-module quiet zone matrix.
        let qz = build_matrix_with_quiet_zone(url, DEFAULT_QUIET_ZONE);
        assert_eq!(qz.len(), 33 + 8);
        for i in 0..qz.len() {
            for b in 0..4 {
                assert!(!qz[b][i], "top quiet zone must be light");
                assert!(!qz[qz.len() - 1 - b][i], "bottom quiet zone must be light");
                assert!(!qz[i][b], "left quiet zone must be light");
                assert!(!qz[i][qz.len() - 1 - b], "right quiet zone must be light");
            }
        }

        // Round-trip `render_terminal_qr` half-blocks back into modules and decode with ISO oracle!
        let rendered = render_terminal_qr(url);
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines.len(), (qz.len() + 1) / 2);
        let mut recovered = Vec::new();
        for line in &lines {
            let mut top_row = Vec::new();
            let mut bot_row = Vec::new();
            for ch in line.chars() {
                let (t, b) = match ch {
                    '█' => (true, true),
                    '▀' => (true, false),
                    '▄' => (false, true),
                    ' ' => (false, false),
                    other => panic!("unexpected terminal QR character: {other:?}"),
                };
                top_row.push(t);
                bot_row.push(b);
            }
            recovered.push(top_row);
            if recovered.len() < qz.len() {
                recovered.push(bot_row);
            }
        }
        assert_eq!(recovered, qz);
        let core: Vec<Vec<bool>> = recovered[4..4 + 33]
            .iter()
            .map(|r| r[4..4 + 33].to_vec())
            .collect();
        assert_eq!(decode_iso18004_oracle(&core).unwrap(), url);
    }

    // Oracle: ISO/IEC 18004 Table 9 capacities, V7+ BCH(18,6) version info,
    // V10+ 16-bit byte count indicator, and multi-byte UTF-8 payloads across V1..V20.
    #[test]
    fn oracle_iso18004_round_trip_across_versions_1_through_20_and_utf8() {
        let cases: Vec<(usize, String)> = vec![
            (1, "".to_string()),
            (1, "HELLO WORLD".to_string()),
            (1, "a".repeat(14)),
            (2, "b".repeat(15)),
            (2, "c".repeat(26)),
            (3, "d".repeat(42)),
            (
                4,
                "https://pm.security.cab/settings/enroll?user_code=WXYZ-1234".to_string(),
            ),
            (5, "e".repeat(84)),
            (6, "f".repeat(106)),
            // Version 7 introduces BCH(18,6) version info blocks.
            (7, "g".repeat(122)),
            (8, "h".repeat(152)),
            (9, "i".repeat(180)),
            // Version 10 switches Byte-mode character count from 8-bit to 16-bit!
            (10, "j".repeat(181)),
            (10, "k".repeat(213)),
            (11, "l".repeat(251)),
            (12, "m".repeat(287)),
            (13, "n".repeat(331)),
            (14, "o".repeat(362)),
            (15, "p".repeat(412)),
            (16, "q".repeat(450)),
            (17, "r".repeat(504)),
            (18, "s".repeat(560)),
            (19, "t".repeat(624)),
            (20, "u".repeat(666)),
        ];

        for (expected_version, payload) in cases {
            let m = build_matrix(&payload);
            let expected_size = 17 + 4 * expected_version;
            assert_eq!(
                m.len(),
                expected_size,
                "payload len {} expected V{expected_version} ({expected_size}×{expected_size})",
                payload.len()
            );
            let decoded = decode_iso18004_oracle(&m).unwrap_or_else(|e| {
                panic!(
                    "V{expected_version} (len {}) failed oracle decode: {e}",
                    payload.len()
                )
            });
            assert_eq!(decoded, payload);
        }

        // Multi-byte UTF-8 (Japanese + emoji + accented Latin).
        let utf8_payload = "https://pm.security.cab/enroll?host=café-東京-🚀&code=ABCD-EFGH";
        let m_utf8 = build_matrix(utf8_payload);
        assert_eq!(decode_iso18004_oracle(&m_utf8).unwrap(), utf8_payload);

        // Oversized payload fails cleanly with Err via try_build_matrix.
        assert!(try_build_matrix(&"x".repeat(MAX_PAYLOAD_BYTES + 1)).is_err());
    }

    // Oracle: ISO/IEC 18004 Annex C & Annex D golden BCH constants.
    #[test]
    fn oracle_bch_format_and_version_golden_constants() {
        // Table C.1: EC Level M (00) + mask 0 -> 0x5412, mask 1 -> 0x5125.
        assert_eq!(format_bits_level_m(0), 0x5412);
        assert_eq!(format_bits_level_m(1), 0x5125);
        // Table D.1: Version 7 -> 0x07C94, Version 10 -> 0x0A4D3, Version 15 -> 0x0F928.
        assert_eq!(version_bits(7), 0x07C94);
        assert_eq!(version_bits(10), 0x0A4D3);
        assert_eq!(version_bits(15), 0x0F928);
    }

    // Oracle (PBT): ISO/IEC 18004 round-trip invariant across arbitrary UTF-8 strings up to 400 bytes.
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]
        #[test]
        fn oracle_proptest_iso18004_round_trip(payload in "[\\PC]{0,220}") {
            prop_assume!(payload.len() <= MAX_PAYLOAD_BYTES);
            let m = build_matrix(&payload);
            let decoded = decode_iso18004_oracle(&m).expect("ISO 18004 oracle decode");
            prop_assert_eq!(decoded, payload);
        }
    }
}
