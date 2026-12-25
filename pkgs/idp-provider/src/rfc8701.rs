//! RFC 8701 GREASE (Generating Random Extensions And Sustaining
//! Extensibility) contract (issue #24969). Oracles: RFC 8701 §2 —
//! the sixteen reserved GREASE values for each 16-bit TLS registry
//! are `0x0A0A, 0x1A1A, …, 0xFAFA` (both bytes equal, low nibble
//! `0xA`); RFC 8701 §3 — a peer advertises GREASE values in its
//! ClientHello lists (cipher suites, extensions, named groups,
//! signature schemes, versions) and the receiving endpoint MUST
//! ignore them exactly as it ignores unknown values, so negotiation
//! never selects one and never fails because one is present; the
//! JA4 fingerprinting specification — GREASE values are removed
//! from the cipher and extension lists before the fingerprint is
//! computed, so a ClientHello's fingerprint is invariant under
//! GREASE insertion, removal, or reordering.
//!
//! This module is the executable form of those rules: the value
//! table, the membership test, GREASE-tolerant negotiation over
//! offered value lists, a minimal TLS extension-block parser that
//! tolerates GREASE extension types, and the JA4 list preparation
//! (strip, sort, format). It is deliberately transport-free (no
//! sockets, no handshake I/O) so the contract can be tested in the
//! crate's normal test path.

/// The sixteen reserved GREASE values (RFC 8701 §2), in order:
/// `0x0A0A + 0x1010 * n` for `n` in `0..16`.
pub const GREASE_VALUES: [u16; 16] = [
    0x0A0A, 0x1A1A, 0x2A2A, 0x3A3A, 0x4A4A, 0x5A5A, 0x6A6A, 0x7A7A, 0x8A8A, 0x9A9A, 0xAAAA, 0xBABA,
    0xCACA, 0xDADA, 0xEAEA, 0xFAFA,
];

/// True when `value` is one of the sixteen GREASE values: both
/// bytes equal and the byte's low nibble `0xA` (RFC 8701 §2). This
/// closed form matches [`GREASE_VALUES`] exactly — there are
/// precisely sixteen bytes with low nibble `0xA`.
pub fn is_grease(value: u16) -> bool {
    let hi = (value >> 8) as u8;
    let lo = value as u8;
    hi == lo && (lo & 0x0F) == 0x0A
}

/// Remove every GREASE value from `values`, preserving the order
/// of the remaining values. This is the list a negotiation walks,
/// and the input to fingerprint preparation.
pub fn strip_grease(values: &[u16]) -> Vec<u16> {
    values.iter().copied().filter(|v| !is_grease(*v)).collect()
}

/// GREASE-tolerant negotiation (RFC 8701 §3): walk the client's
/// offered list in preference order, ignore GREASE entries exactly
/// like unknown values, and return the first offered value the
/// server also supports. Returns `None` when no real value is
/// mutually supported — a list of only GREASE values negotiates
/// nothing, and never selects a GREASE value.
pub fn negotiate(offered: &[u16], supported: &[u16]) -> Option<u16> {
    offered
        .iter()
        .copied()
        .filter(|v| !is_grease(*v))
        .find(|v| supported.contains(v))
}

/// Why an extension block could not be parsed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseError {
    /// The block ends inside an extension header or body.
    Truncated,
}

/// Parse the extension block of a TLS ClientHello (the
/// concatenation of `extension_type` (2 bytes) + `extension_data`
/// length (2 bytes) + `extension_data`, TLS presentation language)
/// and return every extension type in wire order, GREASE types
/// included. GREASE extension types are syntactically ordinary
/// extensions (RFC 8701 §3): they parse like any other, and it is
/// the consumer — fingerprinting, dispatch — that ignores them.
pub fn parse_extension_types(block: &[u8]) -> Result<Vec<u16>, ParseError> {
    let mut types = Vec::new();
    let mut rest = block;
    while !rest.is_empty() {
        if rest.len() < 4 {
            return Err(ParseError::Truncated);
        }
        let ext_type = u16::from_be_bytes([rest[0], rest[1]]);
        let ext_len = u16::from_be_bytes([rest[2], rest[3]]) as usize;
        if rest.len() - 4 < ext_len {
            return Err(ParseError::Truncated);
        }
        types.push(ext_type);
        rest = &rest[4 + ext_len..];
    }
    Ok(types)
}

/// The extension types a fingerprint or dispatcher sees: the
/// parsed block with GREASE types removed (RFC 8701 §3, JA4).
pub fn effective_extension_types(block: &[u8]) -> Result<Vec<u16>, ParseError> {
    Ok(strip_grease(&parse_extension_types(block)?))
}

/// Prepare one value list for a JA4 fingerprint: strip GREASE,
/// sort ascending, and format as comma-separated four-digit
/// lowercase hex — the JA4 canonical list form. Two ClientHellos
/// that differ only in GREASE placement produce the same string.
pub fn ja4_value_list(values: &[u16]) -> String {
    let mut real = strip_grease(values);
    real.sort_unstable();
    real.iter()
        .map(|v| format!("{v:04x}"))
        .collect::<Vec<_>>()
        .join(",")
}
