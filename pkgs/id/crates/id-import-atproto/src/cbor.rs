//! A DAG-CBOR value model with a canonical encoder and a strict decoder.
//!
//! atproto hashes and signs canonical DAG-CBOR: shortest-form integers,
//! definite lengths only, map keys sorted by their encoded bytes, floats
//! excluded from hashed/signed structures, and CID links carried as CBOR
//! tag 42 over `0x00 || cid-bytes`. The decoder accepts exactly the forms
//! the encoder can emit for hashed material; record payloads are decoded
//! with the same discipline because repo blocks are DAG-CBOR by spec.

use crate::cid::Cid;
use crate::error::{Error, Result};

/// Maximum nesting depth accepted by the decoder (repo blocks are shallow;
/// this bounds stack use on hostile input).
const MAX_DEPTH: usize = 128;

/// A DAG-CBOR value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// CBOR null.
    Null,
    /// CBOR boolean.
    Bool(bool),
    /// CBOR integer (major types 0/1, i64 range).
    Int(i64),
    /// CBOR float. Never produced from atproto hashed structures; decoded
    /// only so record payloads can be inspected, and rejected by the
    /// canonical encoder.
    Float(f64),
    /// CBOR byte string.
    Bytes(Vec<u8>),
    /// CBOR text string.
    Text(String),
    /// CBOR array.
    Array(Vec<Value>),
    /// CBOR map with text keys.
    Map(Vec<(String, Value)>),
    /// A CID link (CBOR tag 42).
    Link(Cid),
}

impl Value {
    /// Look up `key` in a map value; `None` for non-maps and absent keys.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// This value as a map's entries.
    ///
    /// # Errors
    /// Returns [`Error::NonCanonical`] if the value is not a map.
    pub fn as_map(&self) -> Result<&Vec<(String, Value)>> {
        match self {
            Value::Map(entries) => Ok(entries),
            other => Err(Error::NonCanonical(format!(
                "expected CBOR map, found {other:?}"
            ))),
        }
    }

    /// This value as text.
    ///
    /// # Errors
    /// Returns [`Error::NonCanonical`] if the value is not text.
    pub fn as_text(&self) -> Result<&str> {
        match self {
            Value::Text(text) => Ok(text),
            other => Err(Error::NonCanonical(format!(
                "expected CBOR text, found {other:?}"
            ))),
        }
    }

    /// This value as bytes.
    ///
    /// # Errors
    /// Returns [`Error::NonCanonical`] if the value is not a byte string.
    pub fn as_bytes(&self) -> Result<&[u8]> {
        match self {
            Value::Bytes(bytes) => Ok(bytes),
            other => Err(Error::NonCanonical(format!(
                "expected CBOR bytes, found {other:?}"
            ))),
        }
    }

    /// This value as an integer.
    ///
    /// # Errors
    /// Returns [`Error::NonCanonical`] if the value is not an integer.
    pub fn as_int(&self) -> Result<i64> {
        match self {
            Value::Int(n) => Ok(*n),
            other => Err(Error::NonCanonical(format!(
                "expected CBOR int, found {other:?}"
            ))),
        }
    }

    /// This value as a CID link.
    ///
    /// # Errors
    /// Returns [`Error::NonCanonical`] if the value is not a link.
    pub fn as_link(&self) -> Result<Cid> {
        match self {
            Value::Link(cid) => Ok(*cid),
            other => Err(Error::NonCanonical(format!(
                "expected CBOR CID link, found {other:?}"
            ))),
        }
    }

    /// Convert a `serde_json` value to a DAG-CBOR value. This is how PLC
    /// operations (JSON-first) get their canonical encoding: object keys
    /// become text keys, strings stay text (a PLC `prev` is a CID *string*,
    /// not a link — the PLC encoding keeps it text), integers stay
    /// integers.
    ///
    /// # Errors
    /// Returns [`Error::NonCanonical`] on non-integer numbers, which have
    /// no place in the structures this crate hashes.
    pub fn from_json(json: &serde_json::Value) -> Result<Self> {
        Ok(match json {
            serde_json::Value::Null => Value::Null,
            serde_json::Value::Bool(b) => Value::Bool(*b),
            serde_json::Value::Number(n) => {
                let i = n.as_i64().ok_or_else(|| {
                    Error::NonCanonical(format!("non-integer number {n} cannot be DAG-CBOR"))
                })?;
                Value::Int(i)
            }
            serde_json::Value::String(s) => Value::Text(s.clone()),
            serde_json::Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(Value::from_json)
                    .collect::<Result<Vec<_>>>()?,
            ),
            serde_json::Value::Object(map) => Value::Map(
                map.iter()
                    .map(|(k, v)| Ok((k.clone(), Value::from_json(v)?)))
                    .collect::<Result<Vec<_>>>()?,
            ),
        })
    }

    /// Encode in canonical DAG-CBOR form (the form atproto hashes/signs).
    ///
    /// # Errors
    /// Returns [`Error::NonCanonical`] if the value contains a float.
    pub fn encode_canonical(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        self.encode_into(&mut out)?;
        Ok(out)
    }

    fn encode_into(&self, out: &mut Vec<u8>) -> Result<()> {
        match self {
            Value::Null => out.push(0xf6),
            Value::Bool(false) => out.push(0xf4),
            Value::Bool(true) => out.push(0xf5),
            Value::Float(_) => {
                return Err(Error::NonCanonical(
                    "floats have no canonical DAG-CBOR encoding in atproto".to_string(),
                ));
            }
            Value::Int(n) => {
                if *n >= 0 {
                    write_head(out, 0, *n as u64);
                } else {
                    write_head(out, 1, (-1 - *n) as u64);
                }
            }
            Value::Bytes(bytes) => {
                write_head(out, 2, bytes.len() as u64);
                out.extend_from_slice(bytes);
            }
            Value::Text(text) => {
                write_head(out, 3, text.len() as u64);
                out.extend_from_slice(text.as_bytes());
            }
            Value::Array(items) => {
                write_head(out, 4, items.len() as u64);
                for item in items {
                    item.encode_into(out)?;
                }
            }
            Value::Map(entries) => {
                // Canonical order: by encoded key bytes (length-first,
                // then bytewise — the encoding's length prefix gives this
                // for free when comparing encoded forms).
                let mut keyed: Vec<(Vec<u8>, &Value)> = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    let mut key_bytes = Vec::new();
                    Value::Text(key.clone()).encode_into(&mut key_bytes)?;
                    keyed.push((key_bytes, value));
                }
                keyed.sort_by(|a, b| a.0.cmp(&b.0));
                for w in keyed.windows(2) {
                    if w[0].0 == w[1].0 {
                        return Err(Error::NonCanonical("duplicate map key".to_string()));
                    }
                }
                write_head(out, 5, keyed.len() as u64);
                for (key_bytes, value) in keyed {
                    out.extend_from_slice(&key_bytes);
                    value.encode_into(out)?;
                }
            }
            Value::Link(cid) => {
                // Tag 42, then a byte string of 0x00 || cid bytes.
                write_head(out, 6, 42);
                let cid_bytes = cid.to_bytes();
                write_head(out, 2, (cid_bytes.len() + 1) as u64);
                out.push(0x00);
                out.extend_from_slice(&cid_bytes);
            }
        }
        Ok(())
    }

    /// Decode exactly one DAG-CBOR value from `bytes`, requiring the whole
    /// input to be consumed.
    ///
    /// # Errors
    /// Returns [`Error::Cbor`] on malformed input and
    /// [`Error::NonCanonical`] on trailing bytes.
    pub fn decode_exact(bytes: &[u8]) -> Result<Self> {
        let (value, used) = Self::decode(bytes)?;
        if used != bytes.len() {
            return Err(Error::NonCanonical(format!(
                "{} trailing bytes after CBOR value",
                bytes.len() - used
            )));
        }
        Ok(value)
    }

    /// Decode one DAG-CBOR value from the start of `bytes`, returning the
    /// value and bytes consumed.
    ///
    /// # Errors
    /// Returns [`Error::Cbor`] on malformed or non-canonical input
    /// (indefinite lengths, non-shortest-form integers, duplicate or
    /// out-of-order map keys, reserved forms).
    pub fn decode(bytes: &[u8]) -> Result<(Self, usize)> {
        let mut decoder = Decoder { bytes, pos: 0 };
        let value = decoder.value(0)?;
        Ok((value, decoder.pos))
    }
}

fn write_head(out: &mut Vec<u8>, major: u8, arg: u64) {
    let mt = major << 5;
    if arg < 24 {
        out.push(mt | arg as u8);
    } else if arg <= u64::from(u8::MAX) {
        out.push(mt | 24);
        out.push(arg as u8);
    } else if arg <= u64::from(u16::MAX) {
        out.push(mt | 25);
        out.extend_from_slice(&(arg as u16).to_be_bytes());
    } else if arg <= u64::from(u32::MAX) {
        out.push(mt | 26);
        out.extend_from_slice(&(arg as u32).to_be_bytes());
    } else {
        out.push(mt | 27);
        out.extend_from_slice(&arg.to_be_bytes());
    }
}

struct Decoder<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Decoder<'_> {
    fn err(&self, message: &str) -> Error {
        Error::Cbor {
            offset: self.pos,
            message: message.to_string(),
        }
    }

    fn byte(&mut self) -> Result<u8> {
        let b = self
            .bytes
            .get(self.pos)
            .copied()
            .ok_or_else(|| self.err("unexpected end of input"))?;
        self.pos += 1;
        Ok(b)
    }

    fn take(&mut self, len: usize) -> Result<&[u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| self.err("length overflow"))?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or_else(|| self.err("unexpected end of input"))?;
        self.pos = end;
        Ok(slice)
    }

    fn head(&mut self) -> Result<(u8, u64)> {
        let first = self.byte()?;
        let major = first >> 5;
        let info = first & 0x1f;
        let arg = match info {
            0..=23 => u64::from(info),
            24 => {
                let v = self.byte()?;
                if v < 24 {
                    return Err(self.err("non-shortest-form integer"));
                }
                u64::from(v)
            }
            25 => {
                let s = self.take(2)?;
                let v = u16::from_be_bytes([s[0], s[1]]);
                if v < 256 {
                    return Err(self.err("non-shortest-form integer"));
                }
                u64::from(v)
            }
            26 => {
                let s = self.take(4)?;
                let v = u32::from_be_bytes([s[0], s[1], s[2], s[3]]);
                if v < 65_536 {
                    return Err(self.err("non-shortest-form integer"));
                }
                u64::from(v)
            }
            27 => {
                let s = self.take(8)?;
                let v = u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]);
                if v < 4_294_967_296 {
                    return Err(self.err("non-shortest-form integer"));
                }
                v
            }
            _ => return Err(self.err("indefinite or reserved additional information")),
        };
        Ok((major, arg))
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return Err(self.err("nesting too deep"));
        }
        let (major, arg) = self.head()?;
        match major {
            0 => {
                let n = i64::try_from(arg).map_err(|_| self.err("integer out of range"))?;
                Ok(Value::Int(n))
            }
            1 => {
                if arg > i64::MAX as u64 {
                    return Err(self.err("integer out of range"));
                }
                Ok(Value::Int(-1 - arg as i64))
            }
            2 => {
                let len = usize::try_from(arg).map_err(|_| self.err("byte string too long"))?;
                Ok(Value::Bytes(self.take(len)?.to_vec()))
            }
            3 => {
                let len = usize::try_from(arg).map_err(|_| self.err("text string too long"))?;
                let raw = self.take(len)?;
                let text = String::from_utf8(raw.to_vec())
                    .map_err(|_| self.err("text string is not valid UTF-8"))?;
                Ok(Value::Text(text))
            }
            4 => {
                let len = usize::try_from(arg).map_err(|_| self.err("array too long"))?;
                let mut items = Vec::with_capacity(len.min(4096));
                for _ in 0..len {
                    items.push(self.value(depth + 1)?);
                }
                Ok(Value::Array(items))
            }
            5 => {
                let len = usize::try_from(arg).map_err(|_| self.err("map too long"))?;
                let mut entries: Vec<(String, Value)> = Vec::with_capacity(len.min(4096));
                let mut prev_key_bytes: Option<Vec<u8>> = None;
                for _ in 0..len {
                    let start = self.pos;
                    let key_value = self.value(depth + 1)?;
                    let key_bytes = self.bytes[start..self.pos].to_vec();
                    if let Some(prev) = &prev_key_bytes {
                        if key_bytes <= *prev {
                            return Err(self.err("map keys out of canonical order or duplicated"));
                        }
                    }
                    prev_key_bytes = Some(key_bytes);
                    let key = match key_value {
                        Value::Text(t) => t,
                        _ => return Err(self.err("map key is not text")),
                    };
                    let value = self.value(depth + 1)?;
                    entries.push((key, value));
                }
                Ok(Value::Map(entries))
            }
            6 => {
                if arg != 42 {
                    return Err(self.err("unsupported CBOR tag (only 42, CID link)"));
                }
                let (inner_major, inner_len) = self.head()?;
                if inner_major != 2 {
                    return Err(self.err("CID link tag does not wrap a byte string"));
                }
                let len = usize::try_from(inner_len).map_err(|_| self.err("CID link too long"))?;
                // Copy out of the decoder's borrow before error handling
                // can borrow the decoder again.
                let raw = self.take(len)?.to_vec();
                let cid_bytes = raw
                    .strip_prefix(&[0x00])
                    .ok_or_else(|| self.err("CID link is missing its 0x00 prefix"))?;
                let cid = Cid::from_bytes(cid_bytes).map_err(|e| self.err(&e.to_string()))?;
                Ok(Value::Link(cid))
            }
            7 => match arg {
                20 => Ok(Value::Bool(false)),
                21 => Ok(Value::Bool(true)),
                22 => Ok(Value::Null),
                _ => Err(self.err("unsupported simple/float value in DAG-CBOR")),
            },
            _ => Err(self.err("invalid major type")),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sample() -> Value {
        Value::Map(vec![
            (
                "did".to_string(),
                Value::Text("did:plc:example".to_string()),
            ),
            ("version".to_string(), Value::Int(3)),
            ("data".to_string(), Value::Link(Cid::for_bytes(b"mst root"))),
            (
                "nested".to_string(),
                Value::Array(vec![
                    Value::Int(-1),
                    Value::Bytes(vec![0xde, 0xad]),
                    Value::Bool(true),
                    Value::Null,
                ]),
            ),
        ])
    }

    /// Oracle: canonical encoding is a fixed point — decode then re-encode
    /// reproduces the exact bytes (the property signature checks rely on).
    #[test]
    fn canonical_encoding_is_a_fixed_point() {
        let value = sample();
        let bytes = value.encode_canonical().unwrap();
        let decoded = Value::decode_exact(&bytes).unwrap();
        // The decoder returns map keys in canonical order (encoded form:
        // shorter keys first, then bytewise) — "did" < "data" < "nested"
        // < "version" — not the sample's stored order, so the structural
        // comparison is against the canonically ordered expectation.
        let expected = Value::Map(vec![
            (
                "did".to_string(),
                Value::Text("did:plc:example".to_string()),
            ),
            ("data".to_string(), Value::Link(Cid::for_bytes(b"mst root"))),
            (
                "nested".to_string(),
                Value::Array(vec![
                    Value::Int(-1),
                    Value::Bytes(vec![0xde, 0xad]),
                    Value::Bool(true),
                    Value::Null,
                ]),
            ),
            ("version".to_string(), Value::Int(3)),
        ]);
        assert_eq!(decoded, expected);
        assert_eq!(decoded.encode_canonical().unwrap(), bytes);
    }

    /// Oracle: map key order in the source value does not change the
    /// canonical bytes (keys sort by encoded form: "a" < "b" < "did"...).
    #[test]
    fn map_key_order_does_not_change_encoding() {
        let a = Value::Map(vec![
            ("b".to_string(), Value::Int(1)),
            ("a".to_string(), Value::Int(2)),
        ]);
        let b = Value::Map(vec![
            ("a".to_string(), Value::Int(2)),
            ("b".to_string(), Value::Int(1)),
        ]);
        assert_eq!(a.encode_canonical().unwrap(), b.encode_canonical().unwrap());
    }

    /// Oracle: non-canonical inputs (indefinite lengths, unsorted keys)
    /// are rejected — accepting them would let two byte forms claim one
    /// hash.
    #[test]
    fn decoder_rejects_noncanonical_forms() {
        // Indefinite-length array: 0x9f ... 0xff
        assert!(Value::decode_exact(&[0x9f, 0x01, 0xff]).is_err());
        // Map with keys out of order: {"b":1,"a":2}
        let mut out_of_order = vec![0xa2, 0x61, b'b', 0x01, 0x61, b'a', 0x02];
        assert!(Value::decode_exact(&out_of_order).is_err());
        out_of_order.clear();
        // Non-shortest-form int: 0x18 0x17 (23 in two-byte form)
        assert!(Value::decode_exact(&[0x18, 0x17]).is_err());
    }

    /// Oracle: the AT Protocol blob specification — a record carrying a
    /// lexicon blob object whose `ref` is a raw (0x55) CID decodes and
    /// re-encodes exactly: the tag-42 link keeps the raw codec through
    /// `Value::decode_exact` (the path `apply` uses for record values),
    /// instead of failing with "unsupported CID codec 0x55".
    #[test]
    fn record_with_raw_blob_ref_decodes_and_roundtrips() {
        let blob_cid = Cid::parse("bafkreibjfgx2gprinfvicegelk5kosd6y2frmqpqzwqkg7usac74l3t2v4")
            .unwrap();
        let record = Value::Map(vec![
            (
                "$type".to_string(),
                Value::Text("app.bsky.feed.post".to_string()),
            ),
            (
                "embed".to_string(),
                Value::Map(vec![
                    (
                        "$type".to_string(),
                        Value::Text("app.bsky.embed.images".to_string()),
                    ),
                    (
                        "image".to_string(),
                        Value::Map(vec![
                            ("$type".to_string(), Value::Text("blob".to_string())),
                            ("ref".to_string(), Value::Link(blob_cid)),
                            (
                                "mimeType".to_string(),
                                Value::Text("image/png".to_string()),
                            ),
                        ]),
                    ),
                ]),
            ),
        ]);
        let bytes = record.encode_canonical().unwrap();
        // The encoded link carries the raw codec byte, not dag-cbor.
        assert!(bytes
            .windows(4)
            .any(|w| w == [0x01, 0x55, 0x12, 0x20]));
        let decoded = Value::decode_exact(&bytes).unwrap();
        assert_eq!(decoded.encode_canonical().unwrap(), bytes);
        let image = decoded
            .get("embed")
            .unwrap()
            .get("image")
            .unwrap()
            .clone();
        assert_eq!(image.get("ref").unwrap().as_link().unwrap(), blob_cid);
    }

    /// Oracle: JSON→DAG-CBOR conversion keeps a PLC-style `prev` as text
    /// (the PLC encoding quirk) and rejects floats.
    #[test]
    fn json_conversion_keeps_prev_as_text_and_rejects_floats() {
        let json = serde_json::json!({"prev": "bafyreighij", "n": 3});
        let value = Value::from_json(&json).unwrap();
        assert_eq!(value.get("prev").unwrap().as_text().unwrap(), "bafyreighij");
        assert!(Value::from_json(&serde_json::json!({"x": 1.5})).is_err());
    }
}
