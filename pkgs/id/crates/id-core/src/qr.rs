//! QR code encoding, rendering (SVG, Unicode halfblock, ASCII), D1 §6 portable
//! URI helpers, and pure-Rust matrix/art decoding.
//!
//! Preserves [`svg`] verbatim for existing callers while adding terminal-friendly
//! renderers (zero ANSI `0x1B` escape bytes), D1 §6 uppercase alphanumeric
//! encoding (`id://any/graph/v2/...`), and a pure-Rust ISO/IEC 18004 decoder
//! covering Versions 1..=40 with Reed-Solomon verification.

use std::fmt::Write as _;

use anyhow::{Result, anyhow, bail, ensure};
use qrcode::bits::Bits;
use qrcode::types::Version;
use qrcode::{Color, QrCode};

pub use qrcode::EcLevel;

/// Standard QR quiet zone border in modules (ISO/IEC 18004 §6.10).
pub const QUIET_ZONE: usize = 4;

/// Portable D1 §6 URI prefix required for QR carrier encoding.
pub const D1_PORTABLE_PREFIX: &str = "id://any/graph/v2/";

/// Maximum QR version permitted for D1 §6 portable URI QR carriers (Version 10-M).
pub const D1_MAX_VERSION: u8 = 10;

/// ISO/IEC 18004 Table 5 45-character Alphanumeric alphabet.
const ALNUM_ALPHABET: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// Decoded or encoded QR symbol matrix (excluding quiet zone).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrMatrix {
    /// QR version number (`1..=40`).
    pub version: u8,
    /// Side length in modules (`17 + 4 * version`, excluding quiet zone).
    pub size: usize,
    /// Error correction level.
    pub ec: EcLevel,
    /// Row-major module grid (`size * size`; `true` = dark, `false` = light).
    pub modules: Vec<bool>,
}

impl QrMatrix {
    /// Return whether module `(x, y)` is dark (`false` if out of bounds).
    #[must_use]
    pub fn module_at(&self, x: usize, y: usize) -> bool {
        if x >= self.size || y >= self.size {
            return false;
        }
        self.modules
            .get(y.saturating_mul(self.size).saturating_add(x))
            .copied()
            .unwrap_or(false)
    }

    /// Render the matrix as crisp-edge SVG with a [`QUIET_ZONE`]-module white
    /// border, emitting one `M{x} {y}h1v1h-1z` square per dark module.
    #[must_use]
    pub fn to_svg(&self) -> String {
        let mut path = String::new();
        for (index, &dark) in self.modules.iter().enumerate() {
            if dark {
                let _ = write!(path, "M{} {}h1v1h-1z", index % self.size, index / self.size);
            }
        }
        let total = self.size + 2 * QUIET_ZONE;
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" \
             width=\"{total}\" height=\"{total}\" shape-rendering=\"crispEdges\">\
             <rect width=\"{total}\" height=\"{total}\" fill=\"#fff\"/>\
             <path transform=\"translate({QUIET_ZONE} {QUIET_ZONE})\" fill=\"#000\" d=\"{path}\"/></svg>"
        )
    }

    /// Render the matrix as Unicode halfblock art (`█`, `▀`, `▄`, `' '`) with
    /// the standard 4-module quiet zone and zero ANSI `0x1B` escape bytes.
    #[must_use]
    pub fn to_halfblock(&self) -> String {
        self.to_halfblock_with_quiet(QUIET_ZONE)
    }

    /// Render the matrix as Unicode halfblock art (`█`, `▀`, `▄`, `' '`) with
    /// a custom quiet zone width (zero ANSI `0x1B` escape bytes).
    #[must_use]
    pub fn to_halfblock_with_quiet(&self, quiet_zone: usize) -> String {
        let total = self.size + 2 * quiet_zone;
        let sample = |gx: usize, gy: usize| -> bool {
            if gx < quiet_zone || gy < quiet_zone {
                return false;
            }
            let x = gx - quiet_zone;
            let y = gy - quiet_zone;
            if x >= self.size || y >= self.size {
                false
            } else {
                self.module_at(x, y)
            }
        };

        let mut out = String::new();
        let mut gy = 0;
        while gy < total {
            if gy > 0 {
                out.push('\n');
            }
            for gx in 0..total {
                let top = sample(gx, gy);
                let bot = if gy + 1 < total {
                    sample(gx, gy + 1)
                } else {
                    false
                };
                let ch = match (top, bot) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                };
                out.push(ch);
            }
            gy += 2;
        }
        out
    }

    /// Render the matrix as plain ASCII (`"##"` for dark, `"  "` for light)
    /// with the standard 4-module quiet zone and zero ANSI `0x1B` escape bytes.
    #[must_use]
    pub fn to_ascii(&self) -> String {
        self.to_ascii_with_quiet(QUIET_ZONE)
    }

    /// Render the matrix as plain ASCII (`"##"` for dark, `"  "` for light)
    /// with a custom quiet zone width (zero ANSI `0x1B` escape bytes).
    #[must_use]
    pub fn to_ascii_with_quiet(&self, quiet_zone: usize) -> String {
        let total = self.size + 2 * quiet_zone;
        let mut out = String::new();
        for gy in 0..total {
            if gy > 0 {
                out.push('\n');
            }
            for gx in 0..total {
                let dark = gx >= quiet_zone
                    && gy >= quiet_zone
                    && (gx - quiet_zone) < self.size
                    && (gy - quiet_zone) < self.size
                    && self.module_at(gx - quiet_zone, gy - quiet_zone);
                out.push_str(if dark { "##" } else { "  " });
            }
        }
        out
    }
}

fn qr_code_to_matrix(code: &QrCode, ec: EcLevel) -> Result<QrMatrix> {
    let version = match code.version() {
        Version::Normal(v) => u8::try_from(v).map_err(|_err| anyhow!("invalid QR version {v}"))?,
        Version::Micro(_) => bail!("Micro QR codes are not supported by QrMatrix"),
    };
    let size = code.width();
    let modules: Vec<bool> = code
        .to_colors()
        .into_iter()
        .map(|color| color == Color::Dark)
        .collect();
    ensure!(
        modules.len() == size.saturating_mul(size),
        "QR module buffer length mismatch"
    );
    Ok(QrMatrix {
        version,
        size,
        ec,
        modules,
    })
}

/// Encode `text` into a [`QrMatrix`] at [`EcLevel::M`] (default level).
pub fn encode(text: &str) -> Result<QrMatrix> {
    encode_with_ec(text, EcLevel::M)
}

/// Encode `text` into a [`QrMatrix`] at the requested error correction level.
pub fn encode_with_ec(text: &str, ec: EcLevel) -> Result<QrMatrix> {
    let code = QrCode::with_error_correction_level(text.as_bytes(), ec)
        .map_err(|error| anyhow!("the text does not fit in a QR code: {error:?}"))?;
    qr_code_to_matrix(&code, ec)
}

/// The text as a QR code in SVG, with a quiet zone. Every dark module is one
/// `M x y h1 v1 h-1 z` square in a single path, so the output can be read
/// back by the same geometry it was written with.
///
/// # Errors
///
/// Fails if the text is too long for a QR code.
pub fn svg(text: &str) -> Result<String> {
    svg_with_ec(text, EcLevel::M)
}

/// Encode `text` as crisp-edge SVG at error correction level `ec`.
pub fn svg_with_ec(text: &str, ec: EcLevel) -> Result<String> {
    Ok(encode_with_ec(text, ec)?.to_svg())
}

/// Render `text` as Unicode halfblock art (`▀▄█ `) at [`EcLevel::M`].
pub fn halfblock(text: &str) -> Result<String> {
    halfblock_with_ec(text, EcLevel::M)
}

/// Render `text` as Unicode halfblock art (`▀▄█ `) at error correction level `ec`.
pub fn halfblock_with_ec(text: &str, ec: EcLevel) -> Result<String> {
    Ok(encode_with_ec(text, ec)?.to_halfblock())
}

/// Render `text` as plain ASCII (`##` / `  `) at [`EcLevel::M`].
pub fn ascii(text: &str) -> Result<String> {
    ascii_with_ec(text, EcLevel::M)
}

/// Render `text` as plain ASCII (`##` / `  `) at error correction level `ec`.
pub fn ascii_with_ec(text: &str, ec: EcLevel) -> Result<String> {
    Ok(encode_with_ec(text, ec)?.to_ascii())
}

// =============================================================================
// D1 §6 Portable URI Uppercase Alphanumeric Helper
// =============================================================================

/// Return `true` iff `text` is non-empty and every byte belongs to the
/// ISO/IEC 18004 Table 5 45-character Alphanumeric alphabet.
#[must_use]
pub fn is_qr_alphanumeric(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| ALNUM_ALPHABET.contains(&b))
}

/// Strip `?query`/`#fragment`, validate the portable `id://any/graph/v2/`
/// prefix, and return `(payload, use_alphanumeric)`.
///
/// Portable URIs whose ASCII-uppercased spelling fits the QR Alphanumeric
/// alphabet return `(upper, true)` (~1.45x denser); URIs containing characters
/// outside the alphabet (such as `set/` URIs with `=` and `,`) return
/// `(lowercase, false)` for Byte mode.
pub fn prepare_d1_uri(uri: &str) -> Result<(String, bool)> {
    let stripped = uri.split(['?', '#']).next().unwrap_or(uri);
    let prefix_len = D1_PORTABLE_PREFIX.len();
    let has_portable_prefix = stripped
        .get(..prefix_len)
        .is_some_and(|head| head.eq_ignore_ascii_case(D1_PORTABLE_PREFIX));
    ensure!(
        has_portable_prefix,
        "non-portable D1 URI (must start with {D1_PORTABLE_PREFIX:?})"
    );

    let upper = stripped.to_ascii_uppercase();
    if is_qr_alphanumeric(&upper) {
        Ok((upper, true))
    } else {
        Ok((stripped.to_ascii_lowercase(), false))
    }
}

/// Encode a portable D1 §6 URI (`id://any/graph/v2/...`) into the smallest
/// QR Version `1..=10` at [`EcLevel::M`].
pub fn encode_d1_uri(uri: &str) -> Result<QrMatrix> {
    let (payload, use_alnum) = prepare_d1_uri(uri)?;
    for v in 1..=D1_MAX_VERSION {
        let version = Version::Normal(i16::from(v));
        let mut bits = Bits::new(version);
        let pushed = if use_alnum {
            bits.push_alphanumeric_data(payload.as_bytes())
        } else {
            bits.push_byte_data(payload.as_bytes())
        };
        if pushed.is_ok() && bits.push_terminator(EcLevel::M).is_ok() {
            let code = QrCode::with_bits(bits, EcLevel::M)
                .map_err(|error| anyhow!("failed to build D1 QR matrix: {error:?}"))?;
            return qr_code_to_matrix(&code, EcLevel::M);
        }
    }
    bail!("D1 URI exceeds Version {D1_MAX_VERSION}-M QR capacity")
}

/// Normalize a decoded QR payload: if it starts ASCII-case-insensitively with
/// `id://any/graph/v2/`, return canonical lowercase ASCII; otherwise return
/// `decoded` unchanged.
#[must_use]
pub fn normalize_d1_uri(decoded: &str) -> String {
    let prefix_len = D1_PORTABLE_PREFIX.len();
    if decoded
        .get(..prefix_len)
        .is_some_and(|head| head.eq_ignore_ascii_case(D1_PORTABLE_PREFIX))
    {
        decoded.to_ascii_lowercase()
    } else {
        decoded.to_owned()
    }
}

/// Encode a portable D1 §6 URI as SVG.
pub fn d1_svg(uri: &str) -> Result<String> {
    Ok(encode_d1_uri(uri)?.to_svg())
}

/// Encode a portable D1 §6 URI as Unicode halfblock art (`▀▄█ `).
pub fn d1_halfblock(uri: &str) -> Result<String> {
    Ok(encode_d1_uri(uri)?.to_halfblock())
}

/// Encode a portable D1 §6 URI as plain ASCII (`##` / `  `).
pub fn d1_ascii(uri: &str) -> Result<String> {
    Ok(encode_d1_uri(uri)?.to_ascii())
}

// =============================================================================
// Pure-Rust ISO/IEC 18004 QR Decoder (Versions 1..=40, Zero Runtime `rqrr`)
// =============================================================================

/// Format information module coordinates (copy 1, top-left), MSB (bit 14) first.
const FORMAT_COORDS_MAIN: [(i16, i16); 15] = [
    (0, 8),
    (1, 8),
    (2, 8),
    (3, 8),
    (4, 8),
    (5, 8),
    (7, 8),
    (8, 8),
    (8, 7),
    (8, 5),
    (8, 4),
    (8, 3),
    (8, 2),
    (8, 1),
    (8, 0),
];

/// Format information module coordinates (copy 2, bottom-left / top-right),
/// negative coordinates relative to `size`, MSB (bit 14) first.
const FORMAT_COORDS_SIDE: [(i16, i16); 15] = [
    (8, -1),
    (8, -2),
    (8, -3),
    (8, -4),
    (8, -5),
    (8, -6),
    (8, -7),
    (-8, 8),
    (-7, 8),
    (-6, 8),
    (-5, 8),
    (-4, 8),
    (-3, 8),
    (-2, 8),
    (-1, 8),
];

/// ISO/IEC 18004 Table 9: EC bytes per block for Normal Versions 1..=40,
/// indexed `[version - 1][ec_idx]` where `ec_idx` is `[L, M, Q, H]`.
const EC_BYTES_PER_BLOCK: [[usize; 4]; 40] = [
    [7, 10, 13, 17],
    [10, 16, 22, 28],
    [15, 26, 18, 22],
    [20, 18, 26, 16],
    [26, 24, 18, 22],
    [18, 16, 24, 28],
    [20, 18, 18, 26],
    [24, 22, 22, 26],
    [30, 22, 20, 24],
    [18, 26, 24, 28],
    [20, 30, 28, 24],
    [24, 22, 26, 28],
    [26, 22, 24, 22],
    [30, 24, 20, 24],
    [22, 24, 30, 24],
    [24, 28, 24, 30],
    [28, 28, 28, 28],
    [30, 26, 28, 28],
    [28, 26, 26, 26],
    [28, 26, 30, 28],
    [28, 26, 28, 30],
    [28, 28, 30, 24],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [26, 28, 30, 30],
    [28, 28, 28, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
    [30, 28, 30, 30],
];

/// ISO/IEC 18004 Table 9: `(g1_data_bytes, g1_blocks, g2_data_bytes, g2_blocks)`
/// for Normal Versions 1..=40, indexed `[version - 1][ec_idx]` (`[L, M, Q, H]`).
const DATA_BYTES_PER_BLOCK: [[(usize, usize, usize, usize); 4]; 40] = [
    [(19, 1, 0, 0), (16, 1, 0, 0), (13, 1, 0, 0), (9, 1, 0, 0)],
    [(34, 1, 0, 0), (28, 1, 0, 0), (22, 1, 0, 0), (16, 1, 0, 0)],
    [(55, 1, 0, 0), (44, 1, 0, 0), (17, 2, 0, 0), (13, 2, 0, 0)],
    [(80, 1, 0, 0), (32, 2, 0, 0), (24, 2, 0, 0), (9, 4, 0, 0)],
    [
        (108, 1, 0, 0),
        (43, 2, 0, 0),
        (15, 2, 16, 2),
        (11, 2, 12, 2),
    ],
    [(68, 2, 0, 0), (27, 4, 0, 0), (19, 4, 0, 0), (15, 4, 0, 0)],
    [(78, 2, 0, 0), (31, 4, 0, 0), (14, 2, 15, 4), (13, 4, 14, 1)],
    [
        (97, 2, 0, 0),
        (38, 2, 39, 2),
        (18, 4, 19, 2),
        (14, 4, 15, 2),
    ],
    [
        (116, 2, 0, 0),
        (36, 3, 37, 2),
        (16, 4, 17, 4),
        (12, 4, 13, 4),
    ],
    [
        (68, 2, 69, 2),
        (43, 4, 44, 1),
        (19, 6, 20, 2),
        (15, 6, 16, 2),
    ],
    [
        (81, 4, 0, 0),
        (50, 1, 51, 4),
        (22, 4, 23, 4),
        (12, 3, 13, 8),
    ],
    [
        (92, 2, 93, 2),
        (36, 6, 37, 2),
        (20, 4, 21, 6),
        (14, 7, 15, 4),
    ],
    [
        (107, 4, 0, 0),
        (37, 8, 38, 1),
        (20, 8, 21, 4),
        (11, 12, 12, 4),
    ],
    [
        (115, 3, 116, 1),
        (40, 4, 41, 5),
        (16, 11, 17, 5),
        (12, 11, 13, 5),
    ],
    [
        (87, 5, 88, 1),
        (41, 5, 42, 5),
        (24, 5, 25, 7),
        (12, 11, 13, 7),
    ],
    [
        (98, 5, 99, 1),
        (45, 7, 46, 3),
        (19, 15, 20, 2),
        (15, 3, 16, 13),
    ],
    [
        (107, 1, 108, 5),
        (46, 10, 47, 1),
        (22, 1, 23, 15),
        (14, 2, 15, 17),
    ],
    [
        (120, 5, 121, 1),
        (43, 9, 44, 4),
        (22, 17, 23, 1),
        (14, 2, 15, 19),
    ],
    [
        (113, 3, 114, 4),
        (44, 3, 45, 11),
        (21, 17, 22, 4),
        (13, 9, 14, 16),
    ],
    [
        (107, 3, 108, 5),
        (41, 3, 42, 13),
        (24, 15, 25, 5),
        (15, 15, 16, 10),
    ],
    [
        (116, 4, 117, 4),
        (42, 17, 0, 0),
        (22, 17, 23, 6),
        (16, 19, 17, 6),
    ],
    [
        (111, 2, 112, 7),
        (46, 17, 0, 0),
        (24, 7, 25, 16),
        (13, 34, 0, 0),
    ],
    [
        (121, 4, 122, 5),
        (47, 4, 48, 14),
        (24, 11, 25, 14),
        (15, 16, 16, 14),
    ],
    [
        (117, 6, 118, 4),
        (45, 6, 46, 14),
        (24, 11, 25, 16),
        (16, 30, 17, 2),
    ],
    [
        (106, 8, 107, 4),
        (47, 8, 48, 13),
        (24, 7, 25, 22),
        (15, 22, 16, 13),
    ],
    [
        (114, 10, 115, 2),
        (46, 19, 47, 4),
        (22, 28, 23, 6),
        (16, 33, 17, 4),
    ],
    [
        (122, 8, 123, 4),
        (45, 22, 46, 3),
        (23, 8, 24, 26),
        (15, 12, 16, 28),
    ],
    [
        (117, 3, 118, 10),
        (45, 3, 46, 23),
        (24, 4, 25, 31),
        (15, 11, 16, 31),
    ],
    [
        (116, 7, 117, 7),
        (45, 21, 46, 7),
        (23, 1, 24, 37),
        (15, 19, 16, 26),
    ],
    [
        (115, 5, 116, 10),
        (47, 19, 48, 10),
        (24, 15, 25, 25),
        (15, 23, 16, 25),
    ],
    [
        (115, 13, 116, 3),
        (46, 2, 47, 29),
        (24, 42, 25, 1),
        (15, 23, 16, 28),
    ],
    [
        (115, 17, 0, 0),
        (46, 10, 47, 23),
        (24, 10, 25, 35),
        (15, 19, 16, 35),
    ],
    [
        (115, 17, 116, 1),
        (46, 14, 47, 21),
        (24, 29, 25, 19),
        (15, 11, 16, 46),
    ],
    [
        (115, 13, 116, 6),
        (46, 14, 47, 23),
        (24, 44, 25, 7),
        (16, 59, 17, 1),
    ],
    [
        (121, 12, 122, 7),
        (47, 12, 48, 26),
        (24, 39, 25, 14),
        (15, 22, 16, 41),
    ],
    [
        (121, 6, 122, 14),
        (47, 6, 48, 34),
        (24, 46, 25, 10),
        (15, 2, 16, 64),
    ],
    [
        (122, 17, 123, 4),
        (46, 29, 47, 14),
        (24, 49, 25, 10),
        (15, 24, 16, 46),
    ],
    [
        (122, 4, 123, 18),
        (46, 13, 47, 32),
        (24, 48, 25, 14),
        (15, 42, 16, 32),
    ],
    [
        (117, 20, 118, 4),
        (47, 40, 48, 7),
        (24, 43, 25, 22),
        (15, 10, 16, 67),
    ],
    [
        (118, 19, 119, 6),
        (47, 18, 48, 31),
        (24, 34, 25, 34),
        (15, 20, 16, 61),
    ],
];

const fn encode_bch_format(data5: u16) -> u16 {
    let mut rem = data5 << 10;
    let poly: u16 = 0b101_0011_0111; // x^10 + x^8 + x^5 + x^4 + x^2 + x + 1
    let mut bit = 14u32;
    while bit >= 10 {
        if (rem & (1u16 << bit)) != 0 {
            rem ^= poly << (bit - 10);
        }
        bit -= 1;
    }
    ((data5 << 10) | rem) ^ 0x5412
}

fn read_format_word(modules: &[bool], size: usize, coords: &[(i16, i16); 15]) -> Result<u16> {
    let size_i16 = i16::try_from(size).map_err(|_err| anyhow!("QR size out of range"))?;
    let mut word = 0u16;
    for &(raw_x, raw_y) in coords {
        let x = usize::try_from(if raw_x < 0 { raw_x + size_i16 } else { raw_x })
            .map_err(|_err| anyhow!("format coord out of bounds"))?;
        let y = usize::try_from(if raw_y < 0 { raw_y + size_i16 } else { raw_y })
            .map_err(|_err| anyhow!("format coord out of bounds"))?;
        let bit = modules
            .get(y.saturating_mul(size).saturating_add(x))
            .copied()
            .ok_or_else(|| anyhow!("format coordinate ({x}, {y}) out of range"))?;
        word = (word << 1) | u16::from(bit);
    }
    Ok(word)
}

fn decode_format_info(modules: &[bool], size: usize) -> Result<(usize, u8)> {
    let copy1 = read_format_word(modules, size, &FORMAT_COORDS_MAIN)?;
    let copy2 = read_format_word(modules, size, &FORMAT_COORDS_SIDE)?;
    let mut best: Option<(u32, u16)> = None;

    for raw in [copy1, copy2] {
        for data5 in 0u16..32 {
            let expected = encode_bch_format(data5);
            let dist = (raw ^ expected).count_ones();
            if dist <= 3 && best.is_none_or(|(best_d, _)| dist < best_d) {
                best = Some((dist, data5));
            }
        }
    }

    let (_, data5) = best.ok_or_else(|| anyhow!("invalid QR format information"))?;
    let ec_bits = (data5 >> 3) & 0b11;
    let mask = u8::try_from(data5 & 0b111).map_err(|_err| anyhow!("invalid QR mask"))?;
    // ISO/IEC 18004 Table 12: L=01, M=00, Q=11, H=10 -> index [L=0, M=1, Q=2, H=3].
    let ec_idx = match ec_bits {
        0b01 => 0,
        0b00 => 1,
        0b11 => 2,
        0b10 => 3,
        _ => bail!("invalid QR error correction indicator"),
    };
    Ok((ec_idx, mask))
}

const fn mask_invert(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (y + x).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (y + x).is_multiple_of(3),
        4 => ((y / 2) + (x / 3)).is_multiple_of(2),
        5 => (y * x).is_multiple_of(2) && (y * x).is_multiple_of(3),
        6 => (((y * x) % 2) + ((y * x) % 3)).is_multiple_of(2),
        7 => (((y + x) % 2) + ((y * x) % 3)).is_multiple_of(2),
        _ => false,
    }
}

fn is_reserved_module(version: u8, size: usize, x: usize, y: usize) -> bool {
    let Ok(w_i16) = i16::try_from(size) else {
        return true;
    };
    let (Ok(x_i16), Ok(y_i16)) = (i16::try_from(x), i16::try_from(y)) else {
        return true;
    };
    if qrcode::canvas::is_functional(Version::Normal(i16::from(version)), w_i16, x_i16, y_i16) {
        return true;
    }
    // ISO/IEC 18004 §7.10 version info blocks for Version 7..=40.
    if version >= 7 {
        let in_top_right = y < 6 && x >= size - 11 && x < size - 8;
        let in_bot_left = x < 6 && y >= size - 11 && y < size - 8;
        if in_top_right || in_bot_left {
            return true;
        }
    }
    false
}

struct BitReader<'a> {
    bytes: &'a [u8],
    bit_pos: usize,
}

impl<'a> BitReader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, bit_pos: 0 }
    }

    const fn remaining(&self) -> usize {
        self.bytes
            .len()
            .saturating_mul(8)
            .saturating_sub(self.bit_pos)
    }

    fn read_bits(&mut self, count: usize) -> Result<u32> {
        ensure!(count <= 32, "bit read exceeds u32 width");
        ensure!(
            self.remaining() >= count,
            "unexpected end of QR data bitstream"
        );
        let mut acc = 0u32;
        for _ in 0..count {
            let byte = self
                .bytes
                .get(self.bit_pos / 8)
                .copied()
                .ok_or_else(|| anyhow!("bitstream out of range"))?;
            let shift = 7 - (self.bit_pos % 8);
            let bit = u32::from((byte >> shift) & 1);
            acc = (acc << 1) | bit;
            self.bit_pos += 1;
        }
        Ok(acc)
    }
}

fn qr_version_for_dimension(size: usize) -> Result<u8> {
    ensure!(
        size >= 21 && (size - 17).is_multiple_of(4),
        "invalid QR matrix dimension {size}"
    );
    let version = u8::try_from((size - 17) / 4)
        .map_err(|_err| anyhow!("QR version overflow for size {size}"))?;
    ensure!(
        (1..=40).contains(&version),
        "unsupported QR version {version}"
    );
    Ok(version)
}

/// Decode a raw `size × size` row-major QR module grid (`true` = dark,
/// `false` = light) across Normal Versions 1..=40 with full Reed-Solomon
/// verification.
///
/// Supports Numeric, Alphanumeric, and Byte segments (including multi-segment
/// payloads). Rejects invalid dimensions, invalid format info, or any
/// Reed-Solomon checksum mismatch.
pub fn decode_matrix(modules: &[bool], size: usize) -> Result<String> {
    let version = qr_version_for_dimension(size)?;
    ensure!(
        size.checked_mul(size) == Some(modules.len()),
        "QR modules length {} does not match {size}x{size}",
        modules.len()
    );

    let (ec_idx, mask) = decode_format_info(modules, size)?;

    // Read data + EC bits in standard right-to-left 2-column zig-zag order.
    let mut raw_bits = Vec::new();
    let mut right_col = isize::try_from(size).map_err(|_err| anyhow!("QR size overflow"))? - 1;
    let mut upward = true;
    while right_col > 0 {
        if right_col == 6 {
            right_col -= 1;
        }
        for step in 0..size {
            let y = if upward { size - 1 - step } else { step };
            for dx in 0..2usize {
                let x =
                    usize::try_from(right_col).map_err(|_err| anyhow!("negative QR column"))? - dx;
                if !is_reserved_module(version, size, x, y) {
                    let raw = modules
                        .get(y * size + x)
                        .copied()
                        .ok_or_else(|| anyhow!("QR module index out of bounds"))?;
                    raw_bits.push(raw ^ mask_invert(mask, x, y));
                }
            }
        }
        upward = !upward;
        right_col -= 2;
    }

    let mut codewords = Vec::with_capacity(raw_bits.len() / 8);
    for chunk in raw_bits.chunks_exact(8) {
        let mut byte = 0u8;
        for &bit in chunk {
            byte = (byte << 1) | u8::from(bit);
        }
        codewords.push(byte);
    }

    // De-interleave data and EC blocks per ISO/IEC 18004 Table 9.
    let v_idx = usize::from(version - 1);
    let ec_per_block = EC_BYTES_PER_BLOCK[v_idx][ec_idx];
    let (g1_data, g1_blocks, g2_data, g2_blocks) = DATA_BYTES_PER_BLOCK[v_idx][ec_idx];
    let total_blocks = g1_blocks + g2_blocks;
    let total_data = g1_blocks * g1_data + g2_blocks * g2_data;
    let total_ec = total_blocks * ec_per_block;
    ensure!(
        codewords.len() >= total_data + total_ec,
        "QR codeword stream too short ({} < {})",
        codewords.len(),
        total_data + total_ec
    );

    let mut block_lens = Vec::with_capacity(total_blocks);
    for _ in 0..g1_blocks {
        block_lens.push(g1_data);
    }
    for _ in 0..g2_blocks {
        block_lens.push(g2_data);
    }

    let mut data_blocks: Vec<Vec<u8>> = block_lens
        .iter()
        .map(|&len| Vec::with_capacity(len))
        .collect();
    let max_data_len = g1_data.max(g2_data);
    let mut cursor = 0usize;
    for i in 0..max_data_len {
        for (block, &target_len) in data_blocks.iter_mut().zip(block_lens.iter()) {
            if i < target_len {
                let cw = codewords
                    .get(cursor)
                    .copied()
                    .ok_or_else(|| anyhow!("QR data block overrun"))?;
                block.push(cw);
                cursor += 1;
            }
        }
    }

    let mut ec_blocks: Vec<Vec<u8>> = (0..total_blocks)
        .map(|_| Vec::with_capacity(ec_per_block))
        .collect();
    for _ in 0..ec_per_block {
        for block in &mut ec_blocks {
            let cw = codewords
                .get(cursor)
                .copied()
                .ok_or_else(|| anyhow!("QR EC block overrun"))?;
            block.push(cw);
            cursor += 1;
        }
    }

    // Verify Reed-Solomon integrity on every block.
    for (data_block, ec_block) in data_blocks.iter().zip(ec_blocks.iter()) {
        let expected_ec = qrcode::ec::create_error_correction_code(data_block, ec_per_block);
        ensure!(
            expected_ec == *ec_block,
            "QR Reed-Solomon verification failed: matrix is corrupted"
        );
    }

    // Reassemble continuous data bitstream and decode segments.
    let mut stream = Vec::with_capacity(total_data);
    for block in data_blocks {
        stream.extend(block);
    }

    let mut reader = BitReader::new(&stream);
    let mut out = Vec::new();
    while reader.remaining() >= 4 {
        let mode = reader.read_bits(4)?;
        match mode {
            0b0000 => break,
            0b0001 => {
                // Numeric mode (ISO/IEC 18004 §7.4.3).
                let count_bits = match version {
                    1..=9 => 10,
                    10..=26 => 12,
                    _ => 14,
                };
                let mut remaining_digits = reader.read_bits(count_bits)? as usize;
                while remaining_digits >= 3 {
                    let v = reader.read_bits(10)?;
                    ensure!(v <= 999, "invalid QR numeric triple {v}");
                    out.push(b'0' + u8::try_from(v / 100).unwrap_or(0));
                    out.push(b'0' + u8::try_from((v / 10) % 10).unwrap_or(0));
                    out.push(b'0' + u8::try_from(v % 10).unwrap_or(0));
                    remaining_digits -= 3;
                }
                if remaining_digits == 2 {
                    let v = reader.read_bits(7)?;
                    ensure!(v <= 99, "invalid QR numeric pair {v}");
                    out.push(b'0' + u8::try_from(v / 10).unwrap_or(0));
                    out.push(b'0' + u8::try_from(v % 10).unwrap_or(0));
                } else if remaining_digits == 1 {
                    let v = reader.read_bits(4)?;
                    ensure!(v <= 9, "invalid QR numeric digit {v}");
                    out.push(b'0' + u8::try_from(v).unwrap_or(0));
                }
            }
            0b0010 => {
                // Alphanumeric mode (ISO/IEC 18004 §7.4.4).
                let count_bits = match version {
                    1..=9 => 9,
                    10..=26 => 11,
                    _ => 13,
                };
                let mut remaining_chars = reader.read_bits(count_bits)? as usize;
                while remaining_chars >= 2 {
                    let v = reader.read_bits(11)? as usize;
                    ensure!(v < 45 * 45, "invalid QR alphanumeric pair {v}");
                    out.push(ALNUM_ALPHABET[v / 45]);
                    out.push(ALNUM_ALPHABET[v % 45]);
                    remaining_chars -= 2;
                }
                if remaining_chars == 1 {
                    let v = reader.read_bits(6)? as usize;
                    ensure!(v < 45, "invalid QR alphanumeric char {v}");
                    out.push(ALNUM_ALPHABET[v]);
                }
            }
            0b0100 => {
                // Byte mode (ISO/IEC 18004 §7.4.5).
                let count_bits = if version <= 9 { 8 } else { 16 };
                let count = reader.read_bits(count_bits)? as usize;
                for _ in 0..count {
                    let byte = u8::try_from(reader.read_bits(8)?)
                        .map_err(|_err| anyhow!("byte value out of range"))?;
                    out.push(byte);
                }
            }
            other => bail!("unsupported QR mode indicator: 0b{other:04b}"),
        }
    }

    String::from_utf8(out).map_err(|err| anyhow!("decoded QR payload is not valid UTF-8: {err}"))
}

fn crop_and_decode_grid(grid: &[bool], width: usize, height: usize) -> Result<String> {
    let mut min_x = width;
    let mut max_x = 0usize;
    let mut min_y = height;
    let mut max_y = 0usize;
    let mut found_dark = false;

    for y in 0..height {
        for x in 0..width {
            if grid.get(y * width + x).copied().unwrap_or(false) {
                found_dark = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    ensure!(found_dark, "rendered QR contains no dark modules");
    let qr_w = max_x - min_x + 1;
    let qr_h = max_y - min_y + 1;
    ensure!(
        qr_w == qr_h,
        "rendered QR dark bounding box is not square ({qr_w}x{qr_h})"
    );
    let mut modules = Vec::with_capacity(qr_w * qr_h);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            modules.push(grid.get(y * width + x).copied().unwrap_or(false));
        }
    }
    decode_matrix(&modules, qr_w)
}

/// Decode a Unicode halfblock QR rendering (`█`, `▀`, `▄`, `' '`) back into
/// its payload string.
pub fn decode_halfblock(rendered: &str) -> Result<String> {
    let lines: Vec<&str> = rendered.lines().collect();
    ensure!(!lines.is_empty(), "empty halfblock QR input");
    let width = lines[0].chars().count();
    ensure!(width > 0, "empty halfblock QR line");
    let height = lines.len().saturating_mul(2);
    let mut grid = vec![false; width.saturating_mul(height)];

    for (line_idx, line) in lines.iter().enumerate() {
        let chars: Vec<char> = line.chars().collect();
        ensure!(
            chars.len() == width,
            "inconsistent halfblock QR line width at row {line_idx}"
        );
        let y_top = line_idx * 2;
        let y_bot = y_top + 1;
        for (x, ch) in chars.into_iter().enumerate() {
            let (top, bot) = match ch {
                '█' => (true, true),
                '▀' => (true, false),
                '▄' => (false, true),
                ' ' => (false, false),
                other => bail!("unexpected character {other:?} in halfblock QR"),
            };
            grid[y_top * width + x] = top;
            grid[y_bot * width + x] = bot;
        }
    }
    crop_and_decode_grid(&grid, width, height)
}

/// Decode a plain ASCII QR rendering (`"##"` / `"  "`) back into its payload string.
pub fn decode_ascii(rendered: &str) -> Result<String> {
    let lines: Vec<&str> = rendered.lines().collect();
    ensure!(!lines.is_empty(), "empty ASCII QR input");
    let first_bytes = lines[0].as_bytes();
    ensure!(
        !first_bytes.is_empty() && first_bytes.len().is_multiple_of(2),
        "ASCII QR line length must be a non-zero even byte count"
    );
    let width = first_bytes.len() / 2;
    let height = lines.len();
    let mut grid = vec![false; width.saturating_mul(height)];

    for (y, line) in lines.iter().enumerate() {
        let bytes = line.as_bytes();
        ensure!(
            bytes.len() == width * 2,
            "inconsistent ASCII QR line width at row {y}"
        );
        for (x, pair) in bytes.chunks_exact(2).enumerate() {
            let dark = match pair {
                b"##" => true,
                b"  " => false,
                other => bail!("unexpected ASCII QR cell {other:?} at ({x}, {y})"),
            };
            grid[y * width + x] = dark;
        }
    }
    crop_and_decode_grid(&grid, width, height)
}

/// Decode an SVG emitted by [`svg`] / [`svg_with_ec`] / [`d1_svg`] back into
/// its payload string using the pure-Rust decoder.
pub fn decode_svg(svg_text: &str) -> Result<String> {
    let vb_after = svg_text
        .split_once("viewBox=\"0 0 ")
        .ok_or_else(|| anyhow!("SVG missing viewBox"))?
        .1;
    let vb_size: usize = vb_after
        .split(' ')
        .next()
        .ok_or_else(|| anyhow!("SVG viewBox missing size"))?
        .parse()
        .map_err(|err| anyhow!("invalid SVG viewBox size: {err}"))?;

    let qz = if let Some((_, after_tr)) = svg_text.split_once("translate(") {
        let qz_str = after_tr
            .split([' ', ')'])
            .next()
            .ok_or_else(|| anyhow!("SVG translate missing offset"))?;
        qz_str
            .parse::<usize>()
            .map_err(|err| anyhow!("invalid SVG translate offset: {err}"))?
    } else {
        QUIET_ZONE
    };

    let border = qz
        .checked_mul(2)
        .ok_or_else(|| anyhow!("SVG quiet zone overflow"))?;
    ensure!(
        vb_size > border,
        "SVG viewBox {vb_size} too small for quiet zone {qz}"
    );
    let size = vb_size - border;
    qr_version_for_dimension(size)?;
    let module_count = size
        .checked_mul(size)
        .ok_or_else(|| anyhow!("SVG QR matrix size overflow"))?;

    let path = svg_text
        .split_once(" d=\"")
        .ok_or_else(|| anyhow!("SVG missing path d attribute"))?
        .1
        .split('"')
        .next()
        .ok_or_else(|| anyhow!("unterminated SVG path d attribute"))?;

    let mut modules = vec![false; module_count];
    for square in path.split('M').filter(|segment| !segment.is_empty()) {
        let (x_str, rest) = square
            .split_once(' ')
            .ok_or_else(|| anyhow!("malformed SVG path command {square:?}"))?;
        let y_str = rest
            .split('h')
            .next()
            .ok_or_else(|| anyhow!("malformed SVG path y coordinate in {square:?}"))?;
        let x: usize = x_str
            .parse()
            .map_err(|err| anyhow!("invalid SVG module x {x_str:?}: {err}"))?;
        let y: usize = y_str
            .parse()
            .map_err(|err| anyhow!("invalid SVG module y {y_str:?}: {err}"))?;
        ensure!(
            x < size && y < size,
            "SVG module ({x}, {y}) out of range {size}"
        );
        modules[y * size + x] = true;
    }

    decode_matrix(&modules, size)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const SCALE: usize = 4;

    /// Rasterize our own SVG the way a camera would see it, then decode it via `rqrr`.
    fn rqrr_decode_svg(svg: &str) -> String {
        let size: usize = svg
            .split("viewBox=\"0 0 ")
            .nth(1)
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let path = svg
            .split(" d=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap();
        let modules_per_side = size - 2 * QUIET_ZONE;
        let mut dark = vec![false; size * size];
        for square in path.split('M').filter(|square| !square.is_empty()) {
            let (x, rest) = square.split_once(' ').unwrap();
            let y = rest.split('h').next().unwrap();
            let x: usize = x.parse().unwrap();
            let y: usize = y.parse().unwrap();
            assert!(x < modules_per_side && y < modules_per_side);
            dark[(y + QUIET_ZONE) * size + (x + QUIET_ZONE)] = true;
        }
        let pixels = size * SCALE;
        let mut image = rqrr::PreparedImage::prepare_from_greyscale(pixels, pixels, |x, y| {
            if dark[(y / SCALE) * size + x / SCALE] {
                0
            } else {
                255
            }
        });
        let grids = image.detect_grids();
        assert_eq!(grids.len(), 1, "the QR code should be found once");
        let (_, content) = grids[0].decode().unwrap();
        content
    }

    #[test]
    fn an_invite_string_decodes_back_to_itself() {
        let key = "aa11".repeat(16);
        let node = "bb22".repeat(16);
        let url = format!("id:invite?key={key}&node={node}&name=Ann%20Lee%20%26%20Co.");
        let svg_out = svg(&url).unwrap();
        assert!(svg_out.starts_with("<svg "));
        assert_eq!(rqrr_decode_svg(&svg_out), url);
        assert_eq!(decode_svg(&svg_out).unwrap(), url);
    }

    #[test]
    fn test_qr_dimension_mapping_and_valid_svg_boundary_versions() {
        for version in 1_u8..=40 {
            let size = 17 + 4 * usize::from(version);
            assert_eq!(qr_version_for_dimension(size).unwrap(), version);
        }
        for size in [20, 22, 178, 181] {
            assert!(qr_version_for_dimension(size).is_err());
        }
        // The inner dimension derived from the issue's extreme SVG viewBox
        // is rejected by the pure guard, without allocating a module grid or
        // sending a crash-sized SVG through the decoder.
        if let Ok(size) = usize::try_from(4_294_967_287_u64) {
            assert!(qr_version_for_dimension(size).is_err());
        }

        let samples = [(Version::Normal(1), 21), (Version::Normal(40), 177)];
        for (version, size) in samples {
            let mut bits = Bits::new(version);
            bits.push_byte_data(b"QR boundary").unwrap();
            bits.push_terminator(EcLevel::L).unwrap();
            let code = QrCode::with_bits(bits, EcLevel::L).unwrap();
            let matrix = qr_code_to_matrix(&code, EcLevel::L).unwrap();
            assert_eq!(matrix.size, size);
            assert_eq!(decode_svg(&matrix.to_svg()).unwrap(), "QR boundary");
        }
    }

    #[test]
    fn a_short_text_decodes_back_to_itself() {
        let svg_out = svg("hello").unwrap();
        assert_eq!(rqrr_decode_svg(&svg_out), "hello");
        assert_eq!(decode_svg(&svg_out).unwrap(), "hello");
    }

    #[test]
    fn pure_decoder_matches_rqrr_across_modes_and_ec_levels() {
        let samples = [
            "hello",
            "01234567",        // Numeric mode
            "01234567890123",  // Numeric mode remainder 2
            "9",               // Numeric mode remainder 1
            "HELLO WORLD",     // Alphanumeric mode
            "ID://ANY/123-45", // Alphanumeric odd length
            "UTF-8 payload 🚀 with symbols =,?&",
        ];
        for sample in samples {
            for ec in [EcLevel::L, EcLevel::M, EcLevel::Q, EcLevel::H] {
                let matrix = encode_with_ec(sample, ec).unwrap();
                let svg_out = matrix.to_svg();
                let hb_out = matrix.to_halfblock();
                let ascii_out = matrix.to_ascii();

                // Zero ANSI ESC bytes in terminal renderers.
                assert!(!hb_out.as_bytes().contains(&0x1B));
                assert!(!ascii_out.as_bytes().contains(&0x1B));

                assert_eq!(decode_matrix(&matrix.modules, matrix.size).unwrap(), sample);
                assert_eq!(decode_halfblock(&hb_out).unwrap(), sample);
                assert_eq!(decode_ascii(&ascii_out).unwrap(), sample);
                assert_eq!(decode_svg(&svg_out).unwrap(), sample);
                assert_eq!(rqrr_decode_svg(&svg_out), sample);
            }
        }
    }

    #[test]
    fn halfblock_and_ascii_v1_dimensions_and_glyphs() {
        let m = encode("hello").unwrap();
        assert_eq!(m.version, 1);
        assert_eq!(m.size, 21);
        let hb = m.to_halfblock();
        let hb_lines: Vec<&str> = hb.lines().collect();
        // (21 + 8) = 29 rows -> ceil(29 / 2) = 15 halfblock lines of 29 chars
        assert_eq!(hb_lines.len(), 15);
        assert!(hb_lines.iter().all(|l| l.chars().count() == 29));
        assert!(hb.contains('█'));

        let asc = m.to_ascii();
        let asc_lines: Vec<&str> = asc.lines().collect();
        assert_eq!(asc_lines.len(), 29);
        assert!(asc_lines.iter().all(|l| l.len() == 58));
        assert!(asc.contains("##"));
    }

    #[test]
    fn d1_golden_vectors_and_rejections() {
        // Golden Vector 1: 101-char portable obj/ URI -> Alphanumeric, Version 5-M (37x37)
        let v1_uri = "id://any/graph/v2/obj/raw-blake3-256.000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
        let (p1, alnum1) = prepare_d1_uri(v1_uri).unwrap();
        assert!(alnum1);
        assert_eq!(p1, v1_uri.to_ascii_uppercase());
        let m1 = encode_d1_uri(v1_uri).unwrap();
        assert_eq!(m1.version, 5);
        assert_eq!(m1.size, 37);
        assert_eq!(m1.ec, EcLevel::M);
        let dec1 = decode_matrix(&m1.modules, m1.size).unwrap();
        assert_eq!(dec1, p1);
        assert_eq!(normalize_d1_uri(&dec1), v1_uri);
        assert_eq!(rqrr_decode_svg(&m1.to_svg()), p1);

        // Query & fragment stripped cleanly before D1 encoding
        let m1_q = encode_d1_uri(&format!("{v1_uri}?view=raw#top")).unwrap();
        assert_eq!(m1_q, m1);

        // Golden Vector 2: 185-char pinned head/.../at/... URI -> Alphanumeric, Version 8-M (49x49)
        let h1 = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";
        let h2 = "f0e1d2c3b4a5968778695a4b3c2d1e0f00112233445566778899aabbccddeeff";
        let v2_uri = format!("id://any/graph/v2/head/raw-blake3-256.{h1}/at/raw-blake3-256.{h2}");
        let m2 = encode_d1_uri(&v2_uri).unwrap();
        assert_eq!(m2.version, 8);
        assert_eq!(m2.size, 49);
        assert_eq!(m2.ec, EcLevel::M);
        let dec2 = decode_halfblock(&d1_halfblock(&v2_uri).unwrap()).unwrap();
        assert_eq!(dec2, v2_uri.to_ascii_uppercase());
        assert_eq!(normalize_d1_uri(&dec2), v2_uri);
        assert_eq!(rqrr_decode_svg(&d1_svg(&v2_uri).unwrap()), dec2);

        // Golden Vector 3: 141-char set/ URI (with '=' and ',') -> Byte mode, Version 8-M (49x49)
        let v3_uri = format!(
            "id://any/graph/v2/set/head/raw-blake3-256.{h1}/verbs=nest,reply/dir=in/count=4096"
        );
        let (p3, alnum3) = prepare_d1_uri(&v3_uri).unwrap();
        assert!(!alnum3);
        assert_eq!(p3, v3_uri);
        let m3 = encode_d1_uri(&v3_uri).unwrap();
        assert_eq!(m3.version, 8);
        assert_eq!(m3.size, 49);
        assert_eq!(decode_ascii(&d1_ascii(&v3_uri).unwrap()).unwrap(), v3_uri);
        assert_eq!(rqrr_decode_svg(&m3.to_svg()), v3_uri);

        // Non-portable namespace alias rejected
        assert!(encode_d1_uri("id://home.lan/graph/v2/obj/abc").is_err());

        // Oversized set/ URI (> v10-M 213 bytes) rejected
        let long_set = format!(
            "id://any/graph/v2/set/head/raw-blake3-256.{}/verbs=a,b",
            "0".repeat(200)
        );
        assert!(encode_d1_uri(&long_set).is_err());

        // Non-D1 strings pass through normalize_d1_uri unchanged
        assert_eq!(normalize_d1_uri("HELLO WORLD"), "HELLO WORLD");
    }

    #[test]
    fn high_version_v10_and_v15_and_corrupted_matrix_rejected() {
        // Version 10+ exercises 16-bit Byte char-count & multi-block de-interleaving
        let msg_v10 = "0123456789abcdef".repeat(14); // 224 bytes -> v11-M
        let m_big = encode(&msg_v10).unwrap();
        assert!(m_big.version >= 10);
        assert_eq!(decode_matrix(&m_big.modules, m_big.size).unwrap(), msg_v10);
        assert_eq!(rqrr_decode_svg(&m_big.to_svg()), msg_v10);

        // Corrupted matrix (single data bit flip) is rejected by Reed-Solomon verification!
        let mut corrupted = encode("integrity-check").unwrap();
        let last = corrupted.modules.len() - 1;
        corrupted.modules[last] = !corrupted.modules[last];
        assert!(decode_matrix(&corrupted.modules, corrupted.size).is_err());
    }
}
