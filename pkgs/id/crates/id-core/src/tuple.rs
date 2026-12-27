//! FoundationDB-style tuple encoding for sort-preserving binary keys.
//!
//! Encodes structured data into binary keys where lexicographic byte order
//! preserves semantic ordering. Supports prefix queries at any depth —
//! field boundaries, mid-field, and mid-array.
//!
//! # Type tags and sort order
//!
//! ```text
//! Tag(s)      Type         Payload
//! 0x00        Null         none (0x00 0xFF inside nested tuples)
//! 0x01        Bytes        escaped data + 0x00 0x00 terminator
//! 0x02        String       escaped UTF-8 + 0x00 0x00 terminator
//! 0x05        Tuple/Array  recursive elements + 0x00 end
//! 0x06        False        none
//! 0x07        True         none
//! 0x0C–0x13   Neg int      8–1 bytes ones-complement big-endian
//! 0x14        Zero         none
//! 0x15–0x1C   Pos int      1–8 bytes big-endian
//! 0x21        Float64      8 bytes sort-adjusted IEEE 754
//! ```
//!
//! Sort: `null < bytes < string < tuple < false < true < -big…-small < 0 < small…big < float`
//!
//! Inside bytes and strings, each `0x00` is escaped as `0x00 0xFF`, and the
//! field ends with `0x00 0x00`. A single `0x00` never ends a field: it would
//! be a prefix of an escaped NUL, so a full field could match a longer value.
//!
//! # Examples
//!
//! ```
//! use id_core::tuple::{TupleEncoder, decode};
//!
//! // Encode a key for: file="README.md", tag="label", value="rust"
//! let key = TupleEncoder::new()
//!     .string("README.md")
//!     .string("label")
//!     .string("rust")
//!     .build();
//!
//! // Decode it back
//! let values = decode(&key).unwrap();
//! assert_eq!(values[0].as_str(), Some("README.md"));
//! assert_eq!(values[1].as_str(), Some("label"));
//! assert_eq!(values[2].as_str(), Some("rust"));
//!
//! // Prefix query: all tags for README.md
//! let prefix = TupleEncoder::new().string("README.md").build();
//! assert!(key.starts_with(&prefix));
//! ```

use anyhow::{Result, bail, ensure};

// ============================================================================
// Type tag constants
// ============================================================================

const NULL: u8 = 0x00;
const BYTES: u8 = 0x01;
const STRING: u8 = 0x02;
const NESTED: u8 = 0x05;
const FALSE: u8 = 0x06;
const TRUE: u8 = 0x07;
const NEG_INT_8: u8 = 0x0C;
const ZERO: u8 = 0x14;
const POS_INT_1: u8 = 0x15;
const POS_INT_8: u8 = 0x1C;
const FLOAT64: u8 = 0x21;
const ESC: u8 = 0xFF;
/// Terminator for bytes and strings. Escaped data never contains `0x00 0x00`,
/// so it cannot be confused with an escaped NUL (`0x00 0xFF`).
const TERM: [u8; 2] = [NULL, NULL];

/// Maximum nesting depth [`decode`] will descend into nested tuples.
///
/// Decoded keys can come from peers (iroh-docs entry keys decoded as tag
/// keys), so unbounded recursion is a stack-overflow / process-abort vector:
/// ~20k nested tags in a 40 KB key overflow a 2 MiB thread stack (#2121).
/// The cap matches the peer-CBOR `RECURSION_LIMIT` (64) in `chain.rs`.
/// Inputs nested deeper than this return a normal decode error instead.
///
/// Asymmetry: [`TupleEncoder`] is infallible and does not enforce this cap —
/// `array()` / `build()` can encode tuples nested deeper than [`decode`]
/// will accept. That asymmetry is kept deliberately: changing the encoder's
/// public infallible signature to reject deep nesting would be a breaking
/// API change, and locally produced keys are trusted in a way peer-supplied
/// keys are not. Callers encoding untrusted structure should keep nesting
/// at or below this cap.
pub const MAX_TUPLE_NESTING_DEPTH: usize = 64;

// ============================================================================
// Value type
// ============================================================================

/// A decoded tuple element.
#[derive(Debug, Clone, PartialEq)]
pub enum TupleValue {
    /// Null value.
    Null,
    /// Raw byte sequence.
    Bytes(Vec<u8>),
    /// UTF-8 string.
    String(String),
    /// Nested tuple (also used for arrays).
    Tuple(Vec<Self>),
    /// Boolean.
    Bool(bool),
    /// Signed 64-bit integer.
    Int(i64),
    /// 64-bit IEEE 754 float (NaN excluded).
    Float(f64),
}

impl TupleValue {
    /// Extract as string reference.
    pub fn as_str(&self) -> Option<&str> {
        if let Self::String(s) = self {
            Some(s)
        } else {
            None
        }
    }

    /// Extract as byte slice.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        if let Self::Bytes(b) = self {
            Some(b)
        } else {
            None
        }
    }

    /// Extract integer value.
    pub const fn as_int(&self) -> Option<i64> {
        if let Self::Int(v) = self {
            Some(*v)
        } else {
            None
        }
    }

    /// Extract float value.
    pub const fn as_float(&self) -> Option<f64> {
        if let Self::Float(v) = self {
            Some(*v)
        } else {
            None
        }
    }

    /// Extract boolean value.
    pub const fn as_bool(&self) -> Option<bool> {
        if let Self::Bool(v) = self {
            Some(*v)
        } else {
            None
        }
    }

    /// Extract tuple/array elements.
    pub fn as_tuple(&self) -> Option<&[Self]> {
        if let Self::Tuple(v) = self {
            Some(v)
        } else {
            None
        }
    }

    /// Check if null.
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

// ============================================================================
// Encoder
// ============================================================================

/// Builder for sort-preserving binary keys.
///
/// All methods except [`float`](Self::float) return `&mut Self` for chaining.
/// `float()` returns `Result` because NaN is rejected.
///
/// Use `*_prefix()` methods to omit terminators for prefix-match queries.
///
/// Note: the encoder is infallible and does not enforce the decoder's
/// nesting cap — see [`MAX_TUPLE_NESTING_DEPTH`] for the asymmetry.
///
/// # Examples
///
/// ```
/// use id_core::tuple::TupleEncoder;
///
/// // Encode a struct: {a: 1, b: [0, 1, 2], c: null}
/// let key = TupleEncoder::new()
///     .int(1)
///     .array(|t| { t.int(0).int(1).int(2); })
///     .null()
///     .build();
///
/// // Prefix: match all entries where a=1
/// let prefix = TupleEncoder::new().int(1).build();
/// assert!(key.starts_with(&prefix));
///
/// // Prefix: match entries where a=1 and b starts with [0, 1]
/// let prefix = TupleEncoder::new()
///     .int(1)
///     .array_prefix(|t| { t.int(0).int(1); })
///     .build();
/// assert!(key.starts_with(&prefix));
/// ```
#[derive(Debug)]
pub struct TupleEncoder {
    buf: Vec<u8>,
    nested: bool,
}

impl TupleEncoder {
    /// Create a new encoder.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buf: Vec::new(),
            nested: false,
        }
    }

    /// Encode a null value.
    pub fn null(&mut self) -> &mut Self {
        self.buf.push(NULL);
        if self.nested {
            self.buf.push(ESC);
        }
        self
    }

    /// Encode a byte slice (full field with terminator).
    pub fn bytes(&mut self, b: &[u8]) -> &mut Self {
        self.buf.push(BYTES);
        push_esc(&mut self.buf, b);
        self.buf.extend_from_slice(&TERM);
        self
    }

    /// Encode byte prefix (no terminator — for "starts with" queries).
    pub fn bytes_prefix(&mut self, b: &[u8]) -> &mut Self {
        self.buf.push(BYTES);
        push_esc(&mut self.buf, b);
        self
    }

    /// Encode a UTF-8 string (full field with terminator).
    pub fn string(&mut self, s: &str) -> &mut Self {
        self.buf.push(STRING);
        push_esc(&mut self.buf, s.as_bytes());
        self.buf.extend_from_slice(&TERM);
        self
    }

    /// Encode string prefix (no terminator — for "starts with" queries).
    pub fn string_prefix(&mut self, s: &str) -> &mut Self {
        self.buf.push(STRING);
        push_esc(&mut self.buf, s.as_bytes());
        self
    }

    /// Encode a boolean value.
    pub fn bool(&mut self, v: bool) -> &mut Self {
        self.buf.push(if v { TRUE } else { FALSE });
        self
    }

    /// Encode a signed 64-bit integer.
    pub fn int(&mut self, v: i64) -> &mut Self {
        push_int(&mut self.buf, v);
        self
    }

    /// Encode a 64-bit float. Rejects NaN. Canonicalizes `-0.0` to `+0.0`.
    pub fn float(&mut self, v: f64) -> Result<&mut Self> {
        if v.is_nan() {
            bail!("NaN cannot be encoded in tuple keys");
        }
        push_f64(&mut self.buf, v);
        Ok(self)
    }

    /// Encode a nested tuple/array (complete, with end marker).
    pub fn array(&mut self, f: impl FnOnce(&mut Self)) -> &mut Self {
        self.buf.push(NESTED);
        let prev = self.nested;
        self.nested = true;
        f(self);
        self.nested = prev;
        self.buf.push(NULL);
        self
    }

    /// Encode a tuple/array prefix (no end marker — for prefix queries).
    ///
    /// Matches any array whose leading elements match the encoded elements.
    pub fn array_prefix(&mut self, f: impl FnOnce(&mut Self)) -> &mut Self {
        self.buf.push(NESTED);
        let prev = self.nested;
        self.nested = true;
        f(self);
        self.nested = prev;
        self
    }

    /// Return encoded bytes and reset the encoder.
    #[must_use]
    pub fn build(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.buf)
    }
}

impl Default for TupleEncoder {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// Encoding internals
// ============================================================================

/// Push bytes with `0x00` → `0x00 0xFF` escaping (caller adds the `0x00 0x00` terminator).
fn push_esc(buf: &mut Vec<u8>, data: &[u8]) {
    for &b in data {
        buf.push(b);
        if b == NULL {
            buf.push(ESC);
        }
    }
}

/// Minimum bytes to represent a nonzero u64 in big-endian.
const fn byte_len(v: u64) -> usize {
    let bits = 64 - v.leading_zeros() as usize;
    bits.div_ceil(8)
}

/// Encode a signed 64-bit integer into `buf`.
fn push_int(buf: &mut Vec<u8>, v: i64) {
    use std::cmp::Ordering;
    match v.cmp(&0) {
        Ordering::Equal => buf.push(ZERO),
        Ordering::Greater => {
            // v > 0 in this arm, so the cast to u64 is lossless.
            #[allow(clippy::cast_sign_loss)]
            let u = v as u64;
            let n = byte_len(u);
            #[allow(clippy::cast_possible_truncation)]
            buf.push(POS_INT_1 + n as u8 - 1);
            let be = u.to_be_bytes();
            buf.extend_from_slice(&be[8 - n..]);
        }
        Ordering::Less => {
            let abs = v.unsigned_abs();
            let n = byte_len(abs);
            #[allow(clippy::cast_possible_truncation)]
            buf.push(ZERO - n as u8); // tag: 0x13 for 1 byte, 0x0C for 8 bytes
            let be = abs.to_be_bytes();
            for &b in &be[8 - n..] {
                buf.push(!b); // ones-complement
            }
        }
    }
}

/// Encode a float64 with sort-preserving IEEE 754 transformation.
fn push_f64(buf: &mut Vec<u8>, v: f64) {
    // Canonicalize -0.0 to +0.0
    let v = if v == 0.0 { 0.0f64 } else { v };
    let mut bytes = v.to_be_bytes();
    if bytes[0] & 0x80 != 0 {
        // Negative: flip all bits so more-negative sorts earlier
        for b in &mut bytes {
            *b = !*b;
        }
    } else {
        // Positive (including +0.0): flip sign bit so positives sort after negatives
        bytes[0] ^= 0x80;
    }
    buf.push(FLOAT64);
    buf.extend_from_slice(&bytes);
}

// ============================================================================
// Decoder
// ============================================================================

/// Decode all elements from tuple-encoded bytes.
///
/// # Errors
///
/// Returns error for malformed data: truncated fields, invalid UTF-8 in
/// string elements, unknown type tags, or tuple nesting deeper than
/// [`MAX_TUPLE_NESTING_DEPTH`].
pub fn decode(bytes: &[u8]) -> Result<Vec<TupleValue>> {
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < bytes.len() {
        match decode_one(bytes, &mut pos, false, 0)? {
            Some(v) => out.push(v),
            None => bail!("unexpected end-of-tuple marker at top level"),
        }
    }
    Ok(out)
}

/// Decode a single element. Returns `None` for end-of-nested-tuple marker.
fn decode_one(
    data: &[u8],
    pos: &mut usize,
    nested: bool,
    depth: usize,
) -> Result<Option<TupleValue>> {
    ensure!(*pos < data.len(), "unexpected end of tuple data");
    let tag = data[*pos];
    *pos += 1;

    match tag {
        // Null or end-of-nested-tuple
        NULL => {
            if nested {
                // Inside nested tuple: 0x00 0xFF = null element, bare 0x00 = end
                if *pos < data.len() && data[*pos] == ESC {
                    *pos += 1;
                    Ok(Some(TupleValue::Null))
                } else {
                    Ok(None) // end of nested tuple
                }
            } else {
                Ok(Some(TupleValue::Null))
            }
        }

        // Bytes
        BYTES => {
            let raw = decode_esc(data, pos)?;
            Ok(Some(TupleValue::Bytes(raw)))
        }

        // String (UTF-8)
        STRING => {
            let raw = decode_esc(data, pos)?;
            let s = String::from_utf8(raw)?;
            Ok(Some(TupleValue::String(s)))
        }

        // Nested tuple / array
        NESTED => {
            // Reject before recursing further: `depth` counts the nested
            // tuples already enclosing this one, so this element would be
            // nesting level depth + 1.
            ensure!(
                depth < MAX_TUPLE_NESTING_DEPTH,
                "tuple nesting exceeds maximum decode depth of {MAX_TUPLE_NESTING_DEPTH}"
            );
            let mut elements = Vec::new();
            loop {
                ensure!(*pos < data.len(), "unterminated nested tuple");
                match decode_one(data, pos, true, depth + 1)? {
                    Some(v) => elements.push(v),
                    None => break,
                }
            }
            Ok(Some(TupleValue::Tuple(elements)))
        }

        // Booleans
        FALSE => Ok(Some(TupleValue::Bool(false))),
        TRUE => Ok(Some(TupleValue::Bool(true))),

        // Zero
        ZERO => Ok(Some(TupleValue::Int(0))),

        // Positive integer (1–8 bytes, big-endian)
        t if (POS_INT_1..=POS_INT_8).contains(&t) => {
            let n = (t - POS_INT_1 + 1) as usize;
            ensure!(*pos + n <= data.len(), "truncated positive integer");
            let mut be = [0u8; 8];
            be[8 - n..].copy_from_slice(&data[*pos..*pos + n]);
            *pos += n;
            let v = u64::from_be_bytes(be);
            ensure!(
                i64::try_from(v).is_ok(),
                "positive integer exceeds i64::MAX"
            );
            // The encoder emits the minimal byte count, so a leading zero
            // payload byte (including an all-zero payload: zero has its own
            // ZERO tag) is an encoding no encoder produces. Reject it rather
            // than accept a second spelling of the same key.
            ensure!(be[8 - n] != 0, "non-minimal positive integer encoding");
            // Correctness: we verified v ≤ i64::MAX via try_from above
            #[allow(clippy::cast_possible_wrap)]
            Ok(Some(TupleValue::Int(v as i64)))
        }

        // Negative integer (1–8 bytes, ones-complement big-endian)
        t if (NEG_INT_8..=0x13).contains(&t) => {
            let n = (ZERO - t) as usize;
            ensure!(*pos + n <= data.len(), "truncated negative integer");
            let mut be = [0u8; 8];
            for i in 0..n {
                be[8 - n + i] = !data[*pos + i]; // undo ones-complement
            }
            *pos += n;
            let abs = u64::from_be_bytes(be);
            // Mirror the positive branch's range check. The encoder only
            // emits magnitudes in 1..=2^63 (2^63 is i64::MIN); outside that,
            // abs=0 would decode to Int(0) and abs>2^63 wraps via the
            // wrapping negation below to a zero or positive value — a key
            // that sorts and compares as a different number than it claims.
            ensure!(
                (1..=(1u64 << 63)).contains(&abs),
                "negative integer magnitude out of range"
            );
            // Non-minimal encodings are rejected, as in the positive branch:
            // the encoder's minimal byte count makes the magnitude's top byte
            // non-zero, i.e. the first payload byte is never 0xFF.
            ensure!(be[8 - n] != 0, "non-minimal negative integer encoding");
            // Negate: handles i64::MIN correctly via wrapping
            // (abs=2^63 → 0u64.wrapping_sub(2^63) = 2^63 as u64 → as i64 = i64::MIN)
            #[allow(clippy::cast_possible_wrap)]
            let value = 0u64.wrapping_sub(abs) as i64;
            Ok(Some(TupleValue::Int(value)))
        }

        // Float64 (sort-adjusted IEEE 754)
        FLOAT64 => {
            ensure!(*pos + 8 <= data.len(), "truncated float64");
            let mut b = [0u8; 8];
            b.copy_from_slice(&data[*pos..*pos + 8]);
            *pos += 8;
            // Reverse the sort transformation
            if b[0] & 0x80 != 0 {
                // Was positive: flip sign bit back
                b[0] ^= 0x80;
            } else {
                // Was negative: flip all bits back
                for x in &mut b {
                    *x = !*x;
                }
            }
            let v = f64::from_be_bytes(b);
            // The encoder refuses NaN, so a payload that reverses to NaN is
            // one no encoder produces; admitting it would let two different
            // keys decode to floats that compare unequal to everything,
            // including themselves. Infinities stay decodable: they encode.
            ensure!(!v.is_nan(), "decoded float64 is NaN");
            // The encoder canonicalizes either zero sign to +0.0, so the
            // transformed -0.0 payload is not a form any encoder produces.
            // Admitting it would give two distinct keys that decode to values
            // comparing equal, with the phantom key sorting in the negative
            // range.
            ensure!(
                v != 0.0 || !v.is_sign_negative(),
                "decoded float64 is non-canonical negative zero"
            );
            Ok(Some(TupleValue::Float(v)))
        }

        _ => bail!("unknown tuple type tag: 0x{tag:02X}"),
    }
}

/// Decode escaped bytes up to the `0x00 0x00` terminator.
fn decode_esc(data: &[u8], pos: &mut usize) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        ensure!(*pos < data.len(), "unterminated escaped sequence");
        let b = data[*pos];
        *pos += 1;
        if b != NULL {
            out.push(b);
            continue;
        }
        ensure!(*pos < data.len(), "unterminated escaped sequence");
        let next = data[*pos];
        *pos += 1;
        match next {
            // 0x00 0xFF: escaped NUL byte
            ESC => out.push(NULL),
            // 0x00 0x00: end of field
            NULL => return Ok(out),
            _ => bail!("invalid escape 0x00 0x{next:02X} in bytes or string"),
        }
    }
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::approx_constant,
    trivial_casts
)]
mod tests {
    use super::*;

    // --- Roundtrip tests ---

    #[test]
    fn test_roundtrip_null() {
        let key = TupleEncoder::new().null().build();
        assert_eq!(key, vec![NULL]);
        let vals = decode(&key).unwrap();
        assert_eq!(vals, vec![TupleValue::Null]);
    }

    #[test]
    fn test_roundtrip_bool() {
        let key = TupleEncoder::new().bool(false).bool(true).build();
        let vals = decode(&key).unwrap();
        assert_eq!(vals, vec![TupleValue::Bool(false), TupleValue::Bool(true)]);
    }

    #[test]
    fn test_roundtrip_int_zero() {
        let key = TupleEncoder::new().int(0).build();
        assert_eq!(key, vec![ZERO]);
        let vals = decode(&key).unwrap();
        assert_eq!(vals[0].as_int(), Some(0));
    }

    #[test]
    fn test_roundtrip_int_positive() {
        for v in [1i64, 127, 128, 255, 256, 65535, 65536, 1_000_000, i64::MAX] {
            let key = TupleEncoder::new().int(v).build();
            let vals = decode(&key).unwrap();
            assert_eq!(vals[0].as_int(), Some(v), "roundtrip failed for {v}");
        }
    }

    #[test]
    fn test_roundtrip_int_negative() {
        for v in [
            -1i64,
            -127,
            -128,
            -255,
            -256,
            -65535,
            -65536,
            -1_000_000,
            i64::MIN,
        ] {
            let key = TupleEncoder::new().int(v).build();
            let vals = decode(&key).unwrap();
            assert_eq!(vals[0].as_int(), Some(v), "roundtrip failed for {v}");
        }
    }

    #[test]
    fn test_roundtrip_string() {
        for s in ["", "hello", "README.md", "a longer string with spaces"] {
            let key = TupleEncoder::new().string(s).build();
            let vals = decode(&key).unwrap();
            assert_eq!(vals[0].as_str(), Some(s), "roundtrip failed for {s:?}");
        }
    }

    #[test]
    fn test_roundtrip_string_with_null() {
        let s = "he\0lo";
        let key = TupleEncoder::new().string(s).build();
        // Verify the null is escaped: STRING, h, e, 0x00, 0xFF, l, o, 0x00, 0x00
        assert_eq!(
            key,
            vec![STRING, b'h', b'e', 0x00, ESC, b'l', b'o', 0x00, 0x00]
        );
        let vals = decode(&key).unwrap();
        assert_eq!(vals[0].as_str(), Some(s));
    }

    #[test]
    fn test_roundtrip_string_only_null() {
        let s = "\0";
        let key = TupleEncoder::new().string(s).build();
        assert_eq!(key, vec![STRING, 0x00, ESC, 0x00, 0x00]);
        let vals = decode(&key).unwrap();
        assert_eq!(vals[0].as_str(), Some(s));
    }

    #[test]
    fn test_roundtrip_string_unicode() {
        let s = "héllo 世界 🦀";
        let key = TupleEncoder::new().string(s).build();
        let vals = decode(&key).unwrap();
        assert_eq!(vals[0].as_str(), Some(s));
    }

    #[test]
    fn test_roundtrip_bytes() {
        let b: &[u8] = &[0x00, 0x01, 0xFF, 0x00, 0x42];
        let key = TupleEncoder::new().bytes(b).build();
        let vals = decode(&key).unwrap();
        assert_eq!(vals[0].as_bytes(), Some(b));
    }

    #[test]
    fn test_roundtrip_bytes_empty() {
        let key = TupleEncoder::new().bytes(&[]).build();
        assert_eq!(key, vec![BYTES, 0x00, 0x00]);
        let vals = decode(&key).unwrap();
        assert_eq!(vals[0].as_bytes(), Some(&[] as &[u8]));
    }

    #[test]
    fn test_roundtrip_float_positive() {
        for v in [0.0f64, 1.0, 3.14, 1e100, f64::INFINITY] {
            let mut enc = TupleEncoder::new();
            enc.float(v).unwrap();
            let key = enc.build();
            let vals = decode(&key).unwrap();
            assert_eq!(vals[0].as_float(), Some(v), "roundtrip failed for {v}");
        }
    }

    #[test]
    fn test_roundtrip_float_negative() {
        for v in [-1.0f64, -3.14, -1e100, f64::NEG_INFINITY] {
            let mut enc = TupleEncoder::new();
            enc.float(v).unwrap();
            let key = enc.build();
            let vals = decode(&key).unwrap();
            assert_eq!(vals[0].as_float(), Some(v), "roundtrip failed for {v}");
        }
    }

    #[test]
    fn test_float_neg_zero_canonical() {
        let mut enc = TupleEncoder::new();
        enc.float(-0.0).unwrap();
        let key_neg = enc.build();

        let mut enc = TupleEncoder::new();
        enc.float(0.0).unwrap();
        let key_pos = enc.build();

        // -0.0 and +0.0 produce identical encoded bytes
        assert_eq!(key_neg, key_pos);
    }

    #[test]
    fn test_float_nan_rejected() {
        let mut enc = TupleEncoder::new();
        let result = enc.float(f64::NAN);
        assert!(result.is_err());
    }

    #[test]
    fn test_roundtrip_tuple_empty() {
        let key = TupleEncoder::new().array(|_| {}).build();
        assert_eq!(key, vec![NESTED, NULL]);
        let vals = decode(&key).unwrap();
        assert_eq!(vals[0].as_tuple(), Some(&[] as &[TupleValue]));
    }

    #[test]
    fn test_roundtrip_tuple_with_ints() {
        let key = TupleEncoder::new()
            .array(|t| {
                t.int(0).int(1).int(2).int(3);
            })
            .build();
        let vals = decode(&key).unwrap();
        let elems = vals[0].as_tuple().unwrap();
        assert_eq!(elems.len(), 4);
        assert_eq!(elems[0].as_int(), Some(0));
        assert_eq!(elems[1].as_int(), Some(1));
        assert_eq!(elems[2].as_int(), Some(2));
        assert_eq!(elems[3].as_int(), Some(3));
    }

    #[test]
    fn test_roundtrip_tuple_with_null() {
        // [null, 1] — null inside nested tuple uses 0x00 0xFF escape
        let key = TupleEncoder::new()
            .array(|t| {
                t.null().int(1);
            })
            .build();
        assert_eq!(key, vec![NESTED, NULL, ESC, POS_INT_1, 0x01, NULL]);
        let vals = decode(&key).unwrap();
        let elems = vals[0].as_tuple().unwrap();
        assert_eq!(elems.len(), 2);
        assert!(elems[0].is_null());
        assert_eq!(elems[1].as_int(), Some(1));
    }

    #[test]
    fn test_roundtrip_tuple_with_empty_string() {
        let key = TupleEncoder::new()
            .array(|t| {
                t.string("");
            })
            .build();
        let vals = decode(&key).unwrap();
        let elems = vals[0].as_tuple().unwrap();
        assert_eq!(elems.len(), 1);
        assert_eq!(elems[0].as_str(), Some(""));
    }

    #[test]
    fn test_roundtrip_tuple_nested() {
        // [[1, 2], [3, 4]]
        let key = TupleEncoder::new()
            .array(|t| {
                t.array(|t2| {
                    t2.int(1).int(2);
                })
                .array(|t2| {
                    t2.int(3).int(4);
                });
            })
            .build();
        let vals = decode(&key).unwrap();
        let outer = vals[0].as_tuple().unwrap();
        assert_eq!(outer.len(), 2);
        let inner0 = outer[0].as_tuple().unwrap();
        assert_eq!(inner0[0].as_int(), Some(1));
        assert_eq!(inner0[1].as_int(), Some(2));
        let inner1 = outer[1].as_tuple().unwrap();
        assert_eq!(inner1[0].as_int(), Some(3));
        assert_eq!(inner1[1].as_int(), Some(4));
    }

    #[test]
    fn test_roundtrip_mixed() {
        // ("README.md", "version", 3, true, null)
        let key = TupleEncoder::new()
            .string("README.md")
            .string("version")
            .int(3)
            .bool(true)
            .null()
            .build();
        let vals = decode(&key).unwrap();
        assert_eq!(vals.len(), 5);
        assert_eq!(vals[0].as_str(), Some("README.md"));
        assert_eq!(vals[1].as_str(), Some("version"));
        assert_eq!(vals[2].as_int(), Some(3));
        assert_eq!(vals[3].as_bool(), Some(true));
        assert!(vals[4].is_null());
    }

    #[test]
    fn test_roundtrip_struct() {
        // {a: 1, b: [0, 1, 2, 3], c: null}
        let key = TupleEncoder::new()
            .int(1)
            .array(|t| {
                t.int(0).int(1).int(2).int(3);
            })
            .null()
            .build();
        let vals = decode(&key).unwrap();
        assert_eq!(vals.len(), 3);
        assert_eq!(vals[0].as_int(), Some(1));
        let arr = vals[1].as_tuple().unwrap();
        assert_eq!(arr.len(), 4);
        assert_eq!(arr[0].as_int(), Some(0));
        assert_eq!(arr[3].as_int(), Some(3));
        assert!(vals[2].is_null());
    }

    // --- Sort order tests ---

    #[test]
    fn test_sort_positive_ints() {
        let values: Vec<i64> = vec![0, 1, 127, 128, 255, 256, 1000, 65535, 65536, i64::MAX];
        let mut encoded: Vec<Vec<u8>> = values
            .iter()
            .map(|&v| TupleEncoder::new().int(v).build())
            .collect();
        let original = encoded.clone();
        encoded.sort();
        assert_eq!(encoded, original, "positive int sort order mismatch");
    }

    #[test]
    fn test_sort_negative_ints() {
        let values: Vec<i64> = vec![
            i64::MIN,
            -1_000_000,
            -65536,
            -65535,
            -256,
            -255,
            -128,
            -127,
            -1,
        ];
        let mut encoded: Vec<Vec<u8>> = values
            .iter()
            .map(|&v| TupleEncoder::new().int(v).build())
            .collect();
        let original = encoded.clone();
        encoded.sort();
        assert_eq!(encoded, original, "negative int sort order mismatch");
    }

    #[test]
    fn test_sort_ints_across_zero() {
        let values: Vec<i64> = vec![i64::MIN, -1000, -1, 0, 1, 1000, i64::MAX];
        let mut encoded: Vec<Vec<u8>> = values
            .iter()
            .map(|&v| TupleEncoder::new().int(v).build())
            .collect();
        let original = encoded.clone();
        encoded.sort();
        assert_eq!(encoded, original, "int sort across zero mismatch");
    }

    #[test]
    fn test_sort_strings() {
        let values = ["", "a", "aa", "ab", "b", "hello", "world"];
        let mut encoded: Vec<Vec<u8>> = values
            .iter()
            .map(|s| TupleEncoder::new().string(s).build())
            .collect();
        let original = encoded.clone();
        encoded.sort();
        assert_eq!(encoded, original, "string sort order mismatch");
    }

    #[test]
    fn test_sort_floats() {
        let values: Vec<f64> = vec![
            f64::NEG_INFINITY,
            -1e100,
            -1.0,
            0.0,
            1.0,
            1e100,
            f64::INFINITY,
        ];
        let mut encoded: Vec<Vec<u8>> = values
            .iter()
            .map(|&v| {
                let mut enc = TupleEncoder::new();
                enc.float(v).unwrap();
                enc.build()
            })
            .collect();
        let original = encoded.clone();
        encoded.sort();
        assert_eq!(encoded, original, "float sort order mismatch");
    }

    #[test]
    fn test_sort_cross_type() {
        // null < bytes < string < tuple < false < true < neg int < zero < pos int < float
        let null = TupleEncoder::new().null().build();
        let bytes = TupleEncoder::new().bytes(b"a").build();
        let string = TupleEncoder::new().string("a").build();
        let tuple = TupleEncoder::new()
            .array(|t| {
                t.int(1);
            })
            .build();
        let f = TupleEncoder::new().bool(false).build();
        let t = TupleEncoder::new().bool(true).build();
        let neg = TupleEncoder::new().int(-1).build();
        let zero = TupleEncoder::new().int(0).build();
        let pos = TupleEncoder::new().int(1).build();
        let float = {
            let mut enc = TupleEncoder::new();
            enc.float(1.0).unwrap();
            enc.build()
        };

        let mut encoded = vec![
            &float, &pos, &zero, &neg, &t, &f, &tuple, &string, &bytes, &null,
        ];
        encoded.sort();
        assert_eq!(
            encoded,
            vec![
                &null, &bytes, &string, &tuple, &f, &t, &neg, &zero, &pos, &float
            ],
            "cross-type sort order mismatch"
        );
    }

    // --- Prefix query tests ---

    #[test]
    fn test_prefix_string_field_boundary() {
        let full = TupleEncoder::new()
            .string("README.md")
            .string("label")
            .build();
        let prefix = TupleEncoder::new().string("README.md").build();
        assert!(full.starts_with(&prefix));
    }

    #[test]
    fn test_prefix_string_mid_field() {
        // "readme" starts with "read" at the byte level
        let full = TupleEncoder::new().string("readme").build();
        let prefix = TupleEncoder::new().string_prefix("read").build();
        assert!(full.starts_with(&prefix));

        // But full "read" (with terminator) does NOT match "readme" bytes
        let exact = TupleEncoder::new().string("read").build();
        assert!(!full.starts_with(&exact));
    }

    #[test]
    fn test_prefix_string_no_false_match() {
        // "other" should NOT match prefix "read"
        let full = TupleEncoder::new().string("other").build();
        let prefix = TupleEncoder::new().string_prefix("read").build();
        assert!(!full.starts_with(&prefix));
    }

    #[test]
    fn test_prefix_array_elements() {
        // [0, 1, 2, 3] starts with [0, 1]
        let full = TupleEncoder::new()
            .array(|t| {
                t.int(0).int(1).int(2).int(3);
            })
            .build();
        let prefix = TupleEncoder::new()
            .array_prefix(|t| {
                t.int(0).int(1);
            })
            .build();
        assert!(full.starts_with(&prefix));

        // But [0, 9] does NOT start with [0, 1]
        let other = TupleEncoder::new()
            .array(|t| {
                t.int(0).int(9);
            })
            .build();
        assert!(!other.starts_with(&prefix));
    }

    #[test]
    fn test_prefix_multi_field() {
        // Match entries where field0="README.md" AND field1="label"
        let full = TupleEncoder::new()
            .string("README.md")
            .string("label")
            .string("rust")
            .build();
        let prefix = TupleEncoder::new()
            .string("README.md")
            .string("label")
            .build();
        assert!(full.starts_with(&prefix));

        // Different field1 does not match
        let other = TupleEncoder::new()
            .string("README.md")
            .string("version")
            .int(3)
            .build();
        assert!(!other.starts_with(&prefix));
    }

    #[test]
    fn test_prefix_struct_field() {
        // {a: 1, b: [0, 1, 2, 3], c: null}
        let full = TupleEncoder::new()
            .int(1)
            .array(|t| {
                t.int(0).int(1).int(2).int(3);
            })
            .null()
            .build();

        // Prefix: a=1
        let p1 = TupleEncoder::new().int(1).build();
        assert!(full.starts_with(&p1));

        // Prefix: a=1, b starts with [0, 1]
        let p2 = TupleEncoder::new()
            .int(1)
            .array_prefix(|t| {
                t.int(0).int(1);
            })
            .build();
        assert!(full.starts_with(&p2));

        // Prefix: a=2 does NOT match
        let p3 = TupleEncoder::new().int(2).build();
        assert!(!full.starts_with(&p3));
    }

    // --- Terminator ambiguity: a NUL inside a value must not end the field early ---

    #[test]
    fn test_prefix_full_field_ignores_longer_value_with_nul() {
        // "a" is not a prefix of "a\0b": the NUL escape also starts with 0x00.
        let short = TupleEncoder::new().string("a").build();
        let longer = TupleEncoder::new().string("a\0b").build();
        assert!(!longer.starts_with(&short));

        let short = TupleEncoder::new().bytes(b"a").build();
        let longer = TupleEncoder::new().bytes(b"a\0b").build();
        assert!(!longer.starts_with(&short));
    }

    #[test]
    fn test_full_field_prefix_matches_only_equal_values() {
        let values = [
            "", "\0", "\0\0", "a", "a\0", "a\0\0", "a\0b", "a\u{1}", "ab",
        ];
        for a in values {
            for b in values {
                let short = TupleEncoder::new().string(a).build();
                let full = TupleEncoder::new().string(b).build();
                assert_eq!(full.starts_with(&short), a == b, "string {a:?} vs {b:?}");

                let short = TupleEncoder::new().bytes(a.as_bytes()).build();
                let full = TupleEncoder::new().bytes(b.as_bytes()).build();
                assert_eq!(full.starts_with(&short), a == b, "bytes {a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn test_sort_strings_with_nul() {
        let values = ["", "\0", "\0\0", "a", "a\0", "a\u{1}", "ab"];
        let mut encoded: Vec<Vec<u8>> = values
            .iter()
            .map(|s| TupleEncoder::new().string(s).build())
            .collect();
        let original = encoded.clone();
        encoded.sort();
        assert_eq!(encoded, original, "string sort order with NUL mismatch");
    }

    // --- Integer encoding details ---

    #[test]
    fn test_int_encoding_sizes() {
        // 1 byte: 1–255
        let k = TupleEncoder::new().int(1).build();
        assert_eq!(k, vec![POS_INT_1, 0x01]);

        let k = TupleEncoder::new().int(255).build();
        assert_eq!(k, vec![POS_INT_1, 0xFF]);

        // 2 bytes: 256–65535
        let k = TupleEncoder::new().int(256).build();
        assert_eq!(k, vec![POS_INT_1 + 1, 0x01, 0x00]);

        // Negative 1 byte
        let k = TupleEncoder::new().int(-1).build();
        assert_eq!(k, vec![0x13, 0xFE]); // ones-complement of 0x01

        let k = TupleEncoder::new().int(-255).build();
        assert_eq!(k, vec![0x13, 0x00]); // ones-complement of 0xFF

        // Negative 2 bytes
        let k = TupleEncoder::new().int(-256).build();
        assert_eq!(k, vec![0x12, 0xFE, 0xFF]); // ones-complement of [0x01, 0x00]
    }

    // --- Error handling ---

    #[test]
    fn test_decode_empty() {
        let vals = decode(&[]).unwrap();
        assert_eq!(vals, [] as [crate::tuple::TupleValue; 0]);
    }

    #[test]
    fn test_decode_unknown_tag() {
        let result = decode(&[0xFE]);
        assert!(result.is_err());
    }

    #[test]
    fn test_decode_truncated_int() {
        // Tag says 2-byte positive int, but only 1 byte follows
        let result = decode(&[POS_INT_1 + 1, 0x01]);
        assert!(result.is_err());
    }

    #[test]
    fn test_decode_truncated_float() {
        // Tag says float64, but only 4 bytes follow
        let result = decode(&[FLOAT64, 0x00, 0x00, 0x00, 0x00]);
        assert!(result.is_err());
    }

    #[test]
    fn test_decode_negative_int_magnitude_range() {
        // abs == 0 (ones-complement of 0x00): would decode to Int(0).
        assert!(decode(&[0x13, 0xFF]).is_err());
        // abs == u64::MAX (payload is ones-complement of 0xFF * 8): would
        // wrap via the negation to Int(1).
        assert!(decode(&[NEG_INT_8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]).is_err());
        // abs == 2^63 + 1: would wrap to a positive value.
        assert!(decode(&[NEG_INT_8, 0x7F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE]).is_err());
    }

    #[test]
    fn test_decode_negative_int_min_boundary() {
        // abs == 2^63 is i64::MIN and stays decodable.
        let vals = decode(&[NEG_INT_8, 0x7F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]).unwrap();
        assert_eq!(vals, vec![TupleValue::Int(i64::MIN)]);
        // The encoder's own i64::MIN output round-trips.
        let key = TupleEncoder::new().int(i64::MIN).build();
        assert_eq!(decode(&key).unwrap(), vec![TupleValue::Int(i64::MIN)]);
    }

    #[test]
    fn test_decode_non_minimal_int_rejected() {
        // Positive 5 spelled in two bytes with a leading zero.
        assert!(decode(&[POS_INT_1 + 1, 0x00, 0x05]).is_err());
        // Positive zero under an int tag: zero has its own ZERO tag.
        assert!(decode(&[POS_INT_1, 0x00]).is_err());
        // Negative -5 spelled in two bytes (ones-complement of [0x00, 0x05]).
        assert!(decode(&[0x12, 0xFF, 0xFA]).is_err());
    }

    #[test]
    fn test_decode_nan_float_rejected() {
        // Stored form of a positive NaN (the sort transform flips the sign
        // bit of a positive float's bytes).
        assert!(decode(&[FLOAT64, 0xFF, 0xF8, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]).is_err());
        // Stored form of a negative NaN (the transform flips every bit).
        assert!(decode(&[FLOAT64, 0x00, 0x07, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]).is_err());
        // Infinities are encodable, so they stay decodable.
        let key = TupleEncoder::new().float(f64::INFINITY).unwrap().build();
        assert_eq!(
            decode(&key).unwrap(),
            vec![TupleValue::Float(f64::INFINITY)]
        );
    }

    #[test]
    fn test_decode_noncanonical_negative_zero_rejected() {
        // The encoder canonicalizes -0.0 to +0.0 (push_f64), so this
        // transformed negative-zero payload is not a form it can emit: bits of
        // -0.0 are [0x80, 0x00 x7] and the negative branch flips every bit.
        assert!(decode(&[FLOAT64, 0x7F, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]).is_err());

        // Both zero signs still encode identically and decode to +0.0.
        let negative_zero = TupleEncoder::new().float(-0.0).unwrap().build();
        let positive_zero = TupleEncoder::new().float(0.0).unwrap().build();
        assert_eq!(negative_zero, positive_zero);
        assert_eq!(
            decode(&negative_zero).unwrap(),
            vec![TupleValue::Float(0.0)]
        );
        // The decoded zero is canonical: the guard must not fire on it.
        let decoded = decode(&negative_zero).unwrap();
        assert!(!decoded[0].as_float().unwrap().is_sign_negative());
    }

    #[test]
    fn test_decode_float_boundaries_stay_decodable() {
        // Values adjacent to the rejected payload keep decoding.
        for value in [-f64::from_bits(1), -1.5, f64::INFINITY, f64::NEG_INFINITY] {
            let key = TupleEncoder::new().float(value).unwrap().build();
            assert_eq!(
                decode(&key).unwrap(),
                vec![TupleValue::Float(value)],
                "roundtrip failed for {value}"
            );
        }
    }

    #[test]
    fn test_decode_unterminated_string() {
        // String tag followed by data but no null terminator
        let result = decode(&[STRING, b'h', b'i']);
        assert!(result.is_err());
    }

    #[test]
    fn test_decode_unterminated_tuple() {
        // Nested tuple start but no end marker
        let result = decode(&[NESTED, POS_INT_1, 0x01]);
        assert!(result.is_err());
    }

    #[test]
    fn test_decode_single_nul_is_not_a_terminator() {
        // 0x00 must be followed by 0x00 (end of field) or 0xFF (escaped NUL)
        assert!(decode(&[STRING, b'a', 0x00]).is_err());
        assert!(decode(&[STRING, b'a', 0x00, 0x01]).is_err());
        assert!(decode(&[BYTES, 0x00, 0x01, 0x00, 0x00]).is_err());
    }

    // --- Nesting depth limit tests (#2121) ---

    /// Bytes for `depth` nested tuples wrapping a single int element:
    /// `NESTED` * depth, int 1, `NULL` * depth.
    fn nested_key(depth: usize) -> Vec<u8> {
        let mut key = vec![NESTED; depth];
        key.extend_from_slice(&[POS_INT_1, 0x01]);
        key.extend(std::iter::repeat_n(NULL, depth));
        key
    }

    #[test]
    fn test_decode_at_nesting_limit_roundtrips() {
        let key = nested_key(MAX_TUPLE_NESTING_DEPTH);
        let vals = decode(&key).unwrap();
        let mut cur = &vals[0];
        for _ in 0..MAX_TUPLE_NESTING_DEPTH {
            let elems = cur.as_tuple().unwrap();
            assert_eq!(elems.len(), 1);
            cur = &elems[0];
        }
        assert_eq!(cur.as_int(), Some(1));
    }

    #[test]
    fn test_decode_one_over_nesting_limit_errors() {
        let key = nested_key(MAX_TUPLE_NESTING_DEPTH + 1);
        assert!(decode(&key).is_err());
    }

    #[test]
    fn test_decode_hostile_depth_errors_on_small_stack() {
        // ~50k nested tags in a 100 KB key aborted the process with a stack
        // overflow before the cap (#2121). On a 2 MiB stack the capped
        // decoder must return an ordinary Err instead.
        let hostile = vec![NESTED; 50_000];
        let handle = std::thread::Builder::new()
            .stack_size(2 * 1024 * 1024)
            .spawn(move || decode(&hostile).is_err())
            .unwrap();
        assert!(handle.join().unwrap());
    }

    // --- Accessor tests ---

    #[test]
    fn test_accessors_return_none_for_wrong_type() {
        let null = TupleValue::Null;
        assert!(null.is_null());
        assert!(null.as_str().is_none());
        assert!(null.as_int().is_none());
        assert!(null.as_float().is_none());
        assert!(null.as_bool().is_none());
        assert!(null.as_bytes().is_none());
        assert!(null.as_tuple().is_none());

        let s = TupleValue::String("hi".to_owned());
        assert!(!s.is_null());
        assert_eq!(s.as_str(), Some("hi"));
        assert!(s.as_int().is_none());
    }
}
