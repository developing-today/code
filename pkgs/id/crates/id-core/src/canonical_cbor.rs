//! Canonical CBOR profile for signed ID/Atlas records
//! (slice A9114-cbor-profile, #10181; design A-9114.3).
//!
//! New signed records are encoded in this deterministic profile
//! so a body signature or envelope ID is byte-stable across Rust
//! and the hosted TypeScript worker. The profile is deliberately
//! narrower than CBOR in general:
//!
//! - Integers and length arguments use the shortest form.
//! - Strings, arrays and maps use definite lengths only.
//! - Map keys are unique and sorted by their encoded bytes.
//! - The value model is closed: null, booleans, integers
//!   (major 0/1), byte strings, UTF-8 text strings, arrays and
//!   maps. Floats, tags, and every other major/additional form
//!   are rejected — there is no ambiguous signed encoding.
//! - Decoding is strict: anything the encoder would not produce
//!   (non-shortest forms, indefinite lengths, duplicate or
//!   out-of-order keys, trailing bytes) is a typed error.
//!
//! Record-level rule (design A-9114.1/A-9114.3): unknown
//! *critical* fields reject. [`validate_record`] checks a decoded
//! map against a field spec: a key listed as critical that the
//! reader does not know is [`CborError::UnknownCriticalField`];
//! unknown non-critical keys are tolerated for forward
//! compatibility.

use std::fmt;

/// A value in the canonical profile's closed model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// CBOR null.
    Null,
    /// CBOR true/false.
    Bool(bool),
    /// Non-negative integer (major type 0).
    UInt(u64),
    /// Negative integer (major type 1), value in `i64` range.
    Int(i64),
    /// Byte string (major type 2).
    Bytes(Vec<u8>),
    /// Text string (major type 3), always valid UTF-8.
    Text(String),
    /// Array (major type 4).
    Array(Vec<Self>),
    /// Map (major type 5); keys are text or integer values,
    /// stored in canonical (encoded-byte sorted) order.
    Map(Vec<(Self, Self)>),
}

impl Value {
    /// Whether this value is CBOR `null`.
    #[must_use]
    pub const fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    /// Returns the boolean value if this is [`Value::Bool`].
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    /// Returns the non-negative integer if this is [`Value::UInt`].
    #[must_use]
    pub const fn as_u64(&self) -> Option<u64> {
        match self {
            Self::UInt(value) => Some(*value),
            _ => None,
        }
    }

    /// Returns the negative integer if this is [`Value::Int`].
    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(value) => Some(*value),
            _ => None,
        }
    }

    /// Returns the byte slice if this is [`Value::Bytes`].
    #[must_use]
    pub const fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes.as_slice()),
            _ => None,
        }
    }

    /// Returns the UTF-8 string slice if this is [`Value::Text`].
    #[must_use]
    pub const fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text.as_str()),
            _ => None,
        }
    }

    /// Returns the element slice if this is [`Value::Array`].
    #[must_use]
    pub const fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    /// Returns the key-value entry slice if this is [`Value::Map`].
    #[must_use]
    pub const fn as_map(&self) -> Option<&[(Self, Self)]> {
        match self {
            Self::Map(entries) => Some(entries.as_slice()),
            _ => None,
        }
    }

    /// Looks up a text-keyed field inside a [`Value::Map`].
    ///
    /// Returns `None` if this value is not a map or does not contain `key`.
    #[must_use]
    pub fn get_text(&self, key: &str) -> Option<&Self> {
        self.as_map()?.iter().find_map(|(entry_key, entry_val)| {
            (entry_key.as_text() == Some(key)).then_some(entry_val)
        })
    }
}

/// Typed profile errors. Every rejection of a signed encoding is
/// one of these — never a panic, never a silent coercion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CborError {
    /// Input ended before a complete item.
    UnexpectedEof,
    /// An integer or length used a longer form than necessary.
    NonShortestForm,
    /// An indefinite-length item (forbidden by the profile).
    IndefiniteLength,
    /// A major/additional form outside the closed value model
    /// (floats, tags, simple values other than bool/null, ...).
    UnsupportedType {
        /// The offending initial byte.
        byte: u8,
    },
    /// A negative integer below the `i64` range of the model.
    Overflow,
    /// A text string that is not valid UTF-8.
    InvalidUtf8,
    /// A map key that is not a text or integer value.
    InvalidMapKey,
    /// The same map key appeared twice.
    DuplicateKey,
    /// Map keys were not in canonical sorted order.
    KeysOutOfOrder,
    /// Bytes remained after the first complete item.
    TrailingBytes,
    /// A record carried a critical field the reader does not know.
    UnknownCriticalField {
        /// The unknown critical field name.
        field: String,
    },
    /// Nesting exceeded `MAX_NESTING_DEPTH`.
    TooDeeplyNested,
    /// A record map (see [`validate_record`]) carried a key that is
    /// not text. Record fields are named by text; a reader cannot
    /// tell whether an integer-keyed field is critical, so it
    /// rejects rather than proceed on a partial understanding.
    NonTextRecordKey,
}

impl CborError {
    /// Stable lowercase diagnostic code for this canonical CBOR error.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::UnexpectedEof => "unexpected_eof",
            Self::NonShortestForm => "non_shortest_form",
            Self::IndefiniteLength => "indefinite_length",
            Self::UnsupportedType { .. } => "unsupported_type",
            Self::Overflow => "overflow",
            Self::InvalidUtf8 => "invalid_utf8",
            Self::InvalidMapKey => "invalid_map_key",
            Self::DuplicateKey => "duplicate_key",
            Self::KeysOutOfOrder => "keys_out_of_order",
            Self::TrailingBytes => "trailing_bytes",
            Self::UnknownCriticalField { .. } => "unknown_critical_field",
            Self::TooDeeplyNested => "too_deeply_nested",
            Self::NonTextRecordKey => "non_text_record_key",
        }
    }
}

impl fmt::Display for CborError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "unexpected end of input"),
            Self::NonShortestForm => write!(f, "integer or length not in shortest form"),
            Self::IndefiniteLength => write!(f, "indefinite-length items are not canonical"),
            Self::UnsupportedType { byte } => {
                write!(f, "unsupported CBOR form (initial byte {byte:#04x})")
            }
            Self::Overflow => write!(f, "integer outside the profile's range"),
            Self::InvalidUtf8 => write!(f, "text string is not valid UTF-8"),
            Self::InvalidMapKey => write!(f, "map keys must be text or integer values"),
            Self::DuplicateKey => write!(f, "duplicate map key"),
            Self::KeysOutOfOrder => write!(f, "map keys are not in canonical order"),
            Self::TrailingBytes => write!(f, "trailing bytes after the first item"),
            Self::UnknownCriticalField { field } => {
                write!(f, "unknown critical field: {field}")
            }
            Self::TooDeeplyNested => write!(f, "nesting exceeds the profile's depth limit"),
            Self::NonTextRecordKey => write!(f, "record keys must be text"),
        }
    }
}

impl std::error::Error for CborError {}

// The literals 24, 25, 26 and 27 below are the additional-information
// values CBOR (RFC 8949 §3) assigns to "argument follows in 1/2/4/8
// bytes"; they are protocol constants defined in decimal (matching the
// `small < 24` comparison above them), not bit masks, so the decimal
// spelling is the honest one here.
#[allow(clippy::decimal_bitwise_operands)]
fn encode_argument(major: u8, value: u64, out: &mut Vec<u8>) {
    let major = major << 5;
    // Shortest form: the first checked conversion that fits is the
    // canonical width for this value.
    if let Ok(small) = u8::try_from(value) {
        if small < 24 {
            out.push(major | small);
        } else {
            out.push(major | 24);
            out.push(small);
        }
    } else if let Ok(mid) = u16::try_from(value) {
        out.push(major | 25);
        out.extend_from_slice(&mid.to_be_bytes());
    } else if let Ok(large) = u32::try_from(value) {
        out.push(major | 26);
        out.extend_from_slice(&large.to_be_bytes());
    } else {
        out.push(major | 27);
        out.extend_from_slice(&value.to_be_bytes());
    }
}

/// Encodes `value` at nesting `depth`, with the decoder's exact depth rule (#11315): a
/// value deeper than [`MAX_NESTING_DEPTH`] is refused, so every encoding round-trips and
/// a caller-built deep value cannot exhaust the stack.
fn encode_into(value: &Value, out: &mut Vec<u8>, depth: u32) -> Result<(), CborError> {
    if depth > MAX_NESTING_DEPTH {
        return Err(CborError::TooDeeplyNested);
    }
    match value {
        Value::Null => out.push(0xf6),
        Value::Bool(false) => out.push(0xf4),
        Value::Bool(true) => out.push(0xf5),
        Value::UInt(n) => encode_argument(0, *n, out),
        Value::Int(n) => {
            if *n >= 0 {
                encode_argument(0, u64::try_from(*n).unwrap_or_default(), out);
            } else {
                // Major type 1 encodes -1 - n; unsigned_abs avoids a
                // signed intermediate for i64::MIN.
                encode_argument(1, n.unsigned_abs() - 1, out);
            }
        }
        Value::Bytes(bytes) => {
            encode_argument(2, bytes.len() as u64, out);
            out.extend_from_slice(bytes);
        }
        Value::Text(text) => {
            encode_argument(3, text.len() as u64, out);
            out.extend_from_slice(text.as_bytes());
        }
        Value::Array(items) => {
            encode_argument(4, items.len() as u64, out);
            for item in items {
                encode_into(item, out, depth + 1)?;
            }
        }
        Value::Map(entries) => {
            // Encode keys first so ordering is by encoded bytes,
            // exactly as the decoder verifies.
            let mut encoded: Vec<(Vec<u8>, &Value)> = Vec::with_capacity(entries.len());
            for (key, val) in entries {
                if !matches!(key, Value::Text(_) | Value::UInt(_) | Value::Int(_)) {
                    return Err(CborError::InvalidMapKey);
                }
                let mut key_bytes = Vec::new();
                encode_into(key, &mut key_bytes, depth + 1)?;
                if encoded.iter().any(|(existing, _)| *existing == key_bytes) {
                    return Err(CborError::DuplicateKey);
                }
                encoded.push((key_bytes, val));
            }
            encoded.sort_by(|a, b| a.0.cmp(&b.0));
            encode_argument(5, encoded.len() as u64, out);
            for (key_bytes, val) in encoded {
                out.extend_from_slice(&key_bytes);
                encode_into(val, out, depth + 1)?;
            }
        }
    }
    Ok(())
}

/// Encode a value in the canonical profile.
pub fn encode_canonical(value: &Value) -> Result<Vec<u8>, CborError> {
    let mut out = Vec::new();
    encode_into(value, &mut out, 0)?;
    Ok(out)
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

/// Maximum nesting depth for decoded values.
///
/// Each open array or
/// map consumes at least one input byte, so without this bound a
/// few KB of `0x81` bytes would overflow the thread stack via
/// `value_inner` recursion; with it, hostile nesting is a typed
/// error instead of a crash.
pub const MAX_NESTING_DEPTH: u32 = 64;

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, CborError> {
        let byte = *self.bytes.get(self.pos).ok_or(CborError::UnexpectedEof)?;
        self.pos += 1;
        Ok(byte)
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], CborError> {
        let end = self.pos.checked_add(len).ok_or(CborError::UnexpectedEof)?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(CborError::UnexpectedEof)?;
        self.pos = end;
        Ok(slice)
    }

    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    fn argument(&mut self, additional: u8) -> Result<u64, CborError> {
        match additional {
            0..=23 => Ok(u64::from(additional)),
            24 => {
                let value = u64::from(self.byte()?);
                if value < 24 {
                    return Err(CborError::NonShortestForm);
                }
                Ok(value)
            }
            25 => {
                let value = u64::from(u16::from_be_bytes(
                    self.take(2)?
                        .try_into()
                        .map_err(|_| CborError::UnexpectedEof)?,
                ));
                if u8::try_from(value).is_ok() {
                    return Err(CborError::NonShortestForm);
                }
                Ok(value)
            }
            26 => {
                let value = u64::from(u32::from_be_bytes(
                    self.take(4)?
                        .try_into()
                        .map_err(|_| CborError::UnexpectedEof)?,
                ));
                if u16::try_from(value).is_ok() {
                    return Err(CborError::NonShortestForm);
                }
                Ok(value)
            }
            27 => {
                let value = u64::from_be_bytes(
                    self.take(8)?
                        .try_into()
                        .map_err(|_| CborError::UnexpectedEof)?,
                );
                if u32::try_from(value).is_ok() {
                    return Err(CborError::NonShortestForm);
                }
                Ok(value)
            }
            31 => Err(CborError::IndefiniteLength),
            _ => Err(CborError::UnsupportedType { byte: additional }),
        }
    }

    fn value(&mut self) -> Result<Value, CborError> {
        self.value_inner(0)
    }

    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    fn value_inner(&mut self, depth: u32) -> Result<Value, CborError> {
        if depth > MAX_NESTING_DEPTH {
            return Err(CborError::TooDeeplyNested);
        }
        let initial = self.byte()?;
        let major = initial >> 5;
        let additional = initial & 0x1f;
        match major {
            0 => Ok(Value::UInt(self.argument(additional)?)),
            1 => {
                let n = self.argument(additional)?;
                // The checked conversion is the range proof: major
                // type 1 only reaches here with n in i64 range, and
                // anything wider is the profile's Overflow.
                let n = i64::try_from(n).map_err(|_| CborError::Overflow)?;
                Ok(Value::Int(-1 - n))
            }
            2 => {
                let len = usize::try_from(self.argument(additional)?)
                    .map_err(|_| CborError::UnexpectedEof)?;
                Ok(Value::Bytes(self.take(len)?.to_vec()))
            }
            3 => {
                let len = usize::try_from(self.argument(additional)?)
                    .map_err(|_| CborError::UnexpectedEof)?;
                let bytes = self.take(len)?;
                let text = std::str::from_utf8(bytes).map_err(|_| CborError::InvalidUtf8)?;
                Ok(Value::Text(text.to_owned()))
            }
            4 => {
                let len = self.argument(additional)?;
                // Every array item consumes at least one input
                // byte, so a declared count larger than the
                // remaining input is truncated, not huge: reject
                // before `with_capacity` can over-allocate.
                if len > (self.bytes.len() - self.pos) as u64 {
                    return Err(CborError::UnexpectedEof);
                }
                // The bound above proves `len` fits in a `usize`.
                let len = usize::try_from(len).map_err(|_| CborError::UnexpectedEof)?;
                let mut items = Vec::with_capacity(len);
                for _ in 0..len {
                    items.push(self.value_inner(depth + 1)?);
                }
                Ok(Value::Array(items))
            }
            5 => {
                let len = self.argument(additional)?;
                // As above: each entry needs at least a key byte
                // and a value byte, so at most one entry per two
                // remaining bytes — bound the preallocation by that.
                if len > ((self.bytes.len() - self.pos) / 2) as u64 {
                    return Err(CborError::UnexpectedEof);
                }
                // The bound above proves `len` fits in a `usize`.
                let len = usize::try_from(len).map_err(|_| CborError::UnexpectedEof)?;
                let mut entries: Vec<(Value, Value)> = Vec::with_capacity(len);
                // Compare the encoded input spans directly; copying each key
                // into a Vec adds work without changing the bytes being checked.
                let mut previous_key_range: Option<(usize, usize)> = None;
                for _ in 0..len {
                    let key_start = self.pos;
                    let key = self.value_inner(depth + 1)?;
                    if !matches!(key, Value::Text(_) | Value::UInt(_) | Value::Int(_)) {
                        return Err(CborError::InvalidMapKey);
                    }
                    let key_end = self.pos;
                    if let Some((previous_start, previous_end)) = previous_key_range {
                        let previous = &self.bytes[previous_start..previous_end];
                        let current = &self.bytes[key_start..key_end];
                        if current == previous {
                            return Err(CborError::DuplicateKey);
                        }
                        if current < previous {
                            return Err(CborError::KeysOutOfOrder);
                        }
                    }
                    previous_key_range = Some((key_start, key_end));
                    let val = self.value_inner(depth + 1)?;
                    entries.push((key, val));
                }
                Ok(Value::Map(entries))
            }
            7 => match additional {
                20 => Ok(Value::Bool(false)),
                21 => Ok(Value::Bool(true)),
                22 => Ok(Value::Null),
                _ => Err(CborError::UnsupportedType { byte: initial }),
            },
            // Major type 6 (tags) and anything else is outside the
            // closed model.
            _ => Err(CborError::UnsupportedType { byte: initial }),
        }
    }
}

/// Decode exactly one canonical-profile value; trailing bytes,
/// non-canonical forms and out-of-model types all reject.
pub fn decode_canonical(bytes: &[u8]) -> Result<Value, CborError> {
    let mut reader = Reader { bytes, pos: 0 };
    let value = reader.value()?;
    if reader.pos != bytes.len() {
        return Err(CborError::TrailingBytes);
    }
    Ok(value)
}

/// The field spec a record reader validates against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordSpec {
    /// Fields this reader understands.
    pub known_fields: &'static [&'static str],
    /// Fields that are critical: a record carrying one the
    /// reader does not know must reject rather than proceed
    /// on a partial understanding.
    pub critical_fields: &'static [&'static str],
}

impl RecordSpec {
    /// Whether `field` is listed in [`Self::known_fields`].
    #[must_use]
    pub fn is_known(&self, field: &str) -> bool {
        self.known_fields.contains(&field)
    }

    /// Whether `field` is listed in [`Self::critical_fields`].
    #[must_use]
    pub fn is_critical(&self, field: &str) -> bool {
        self.critical_fields.contains(&field)
    }
}

/// Validate a decoded record map against `spec`: every key must be
/// text, and every critical field present in the record must be
/// known to the reader. Unknown non-critical fields are tolerated.
///
/// A non-text key rejects with [`CborError::NonTextRecordKey`]
/// whatever the spec says: record fields are named by text, so a
/// reader cannot tell whether an integer-keyed entry is critical.
/// This is the same rule the signed-envelope readers apply ("keys
/// must be text"), so a record that passes here is never refused
/// there for its keys (#21556).
pub fn validate_record(record: &Value, spec: &RecordSpec) -> Result<(), CborError> {
    let Value::Map(entries) = record else {
        return Err(CborError::InvalidMapKey);
    };
    for (key, _) in entries {
        let Value::Text(field) = key else {
            return Err(CborError::NonTextRecordKey);
        };
        if spec.critical_fields.contains(&field.as_str())
            && !spec.known_fields.contains(&field.as_str())
        {
            return Err(CborError::UnknownCriticalField {
                field: field.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn value_typed_accessors_and_get_text() {
        assert!(Value::Null.is_null());
        assert_eq!(Value::Bool(true).as_bool(), Some(true));
        assert_eq!(Value::UInt(42).as_u64(), Some(42));
        assert_eq!(Value::Int(-7).as_i64(), Some(-7));
        assert_eq!(Value::Bytes(vec![1, 2]).as_bytes(), Some(&[1u8, 2][..]));
        assert_eq!(Value::Text("id".into()).as_text(), Some("id"));
        assert_eq!(
            Value::Array(vec![Value::Null])
                .as_array()
                .map(<[Value]>::len),
            Some(1)
        );

        let record = Value::Map(vec![
            (Value::Text("b".into()), Value::UInt(2)),
            (Value::Text("a".into()), Value::Text("ok".into())),
        ]);
        assert_eq!(record.as_map().map(<[(Value, Value)]>::len), Some(2));
        assert_eq!(record.get_text("a"), Some(&Value::Text("ok".into())));
        assert_eq!(record.get_text("missing"), None);
        assert_eq!(Value::Null.get_text("a"), None);
    }

    #[test]
    fn canonical_map_round_trip_sorts_keys() {
        let input = Value::Map(vec![
            (Value::Text("longer".into()), Value::Bool(false)),
            (Value::Text("b".into()), Value::UInt(1)),
            (Value::Text("a".into()), Value::Int(-3)),
        ]);
        let bytes = encode_canonical(&input).unwrap();
        let decoded = decode_canonical(&bytes).unwrap();
        let entries = decoded.as_map().unwrap();
        let keys: Vec<&str> = entries.iter().map(|(k, _)| k.as_text().unwrap()).collect();
        assert_eq!(keys, vec!["a", "b", "longer"]);
    }

    #[test]
    fn cbor_error_codes_and_record_spec_predicates() {
        assert_eq!(CborError::UnexpectedEof.code(), "unexpected_eof");
        assert_eq!(CborError::NonShortestForm.code(), "non_shortest_form");
        assert_eq!(CborError::IndefiniteLength.code(), "indefinite_length");
        assert_eq!(
            CborError::UnsupportedType { byte: 0xf9 }.code(),
            "unsupported_type"
        );
        assert_eq!(CborError::Overflow.code(), "overflow");
        assert_eq!(CborError::InvalidUtf8.code(), "invalid_utf8");
        assert_eq!(CborError::InvalidMapKey.code(), "invalid_map_key");
        assert_eq!(CborError::DuplicateKey.code(), "duplicate_key");
        assert_eq!(CborError::KeysOutOfOrder.code(), "keys_out_of_order");
        assert_eq!(CborError::TrailingBytes.code(), "trailing_bytes");
        assert_eq!(
            CborError::UnknownCriticalField { field: "x".into() }.code(),
            "unknown_critical_field"
        );
        assert_eq!(CborError::TooDeeplyNested.code(), "too_deeply_nested");
        assert_eq!(CborError::NonTextRecordKey.code(), "non_text_record_key");

        let spec = RecordSpec {
            known_fields: &["v", "domain"],
            critical_fields: &["v", "crit_ext"],
        };
        assert!(spec.is_known("v"));
        assert!(!spec.is_known("crit_ext"));
        assert!(spec.is_critical("crit_ext"));
        assert!(!spec.is_critical("domain"));

        let ok_rec = Value::Map(vec![
            (Value::Text("v".into()), Value::UInt(1)),
            (Value::Text("future".into()), Value::Bool(true)),
        ]);
        assert_eq!(validate_record(&ok_rec, &spec), Ok(()));

        let bad_crit = Value::Map(vec![(Value::Text("crit_ext".into()), Value::UInt(1))]);
        assert_eq!(
            validate_record(&bad_crit, &spec),
            Err(CborError::UnknownCriticalField {
                field: "crit_ext".into(),
            })
        );
    }
}
