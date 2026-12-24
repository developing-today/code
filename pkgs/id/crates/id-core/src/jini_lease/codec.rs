//! Strict canonical CBOR and serde helpers for [`super`].
//!
//! All wire objects in `id-core::jini_lease` encode as closed canonical CBOR maps
//! via [`crate::canonical_cbor`]:
//! - Optional fields are omitted when `None` (explicit `null` is rejected).
//! - Unknown fields (including any injected wall-clock timestamp keys such as
//!   `expires_at_ms` or `issued_at`) are rejected fail-closed.
//! - Duplicate keys, unsorted keys, non-shortest integers/lengths, indefinite
//!   lengths, floats, tags, and trailing bytes are rejected by
//!   [`crate::canonical_cbor::decode_canonical`].

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserializer, Serializer};

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};

use super::LeaseError;

/// Validated view over a closed canonical CBOR text-keyed map.
pub(crate) struct CborFields {
    entries: BTreeMap<String, Value>,
}

impl CborFields {
    /// Decode `bytes` with [`decode_canonical`] and validate that the root is a
    /// text-keyed CBOR map containing ONLY keys in `allowed_keys`.
    pub(crate) fn decode_closed(bytes: &[u8], allowed_keys: &[&str]) -> Result<Self, LeaseError> {
        let value = decode_canonical(bytes).map_err(LeaseError::Cbor)?;
        Self::from_value(value, allowed_keys)
    }

    /// Construct from an already-decoded [`Value`], enforcing that it is a
    /// closed text-keyed map with every key present in `allowed_keys`.
    pub(crate) fn from_value(value: Value, allowed_keys: &[&str]) -> Result<Self, LeaseError> {
        let Value::Map(pairs) = value else {
            return Err(LeaseError::InvalidField {
                field: "root",
                detail: "expected canonical CBOR map".to_owned(),
            });
        };
        let mut entries = BTreeMap::new();
        for (key, val) in pairs {
            let Value::Text(name) = key else {
                return Err(LeaseError::InvalidField {
                    field: "map_key",
                    detail: "map keys must be UTF-8 text strings".to_owned(),
                });
            };
            if !allowed_keys.contains(&name.as_str()) {
                return Err(LeaseError::UnknownField { field: name });
            }
            if entries.insert(name.clone(), val).is_some() {
                return Err(LeaseError::InvalidField {
                    field: "map_key",
                    detail: format!("duplicate key `{name}`"),
                });
            }
        }
        Ok(Self { entries })
    }

    /// Extract a required `u64` (`Value::UInt`) field.
    pub(crate) fn req_u64(&mut self, field: &'static str) -> Result<u64, LeaseError> {
        match self.entries.remove(field) {
            Some(Value::UInt(v)) => Ok(v),
            Some(_) => Err(LeaseError::InvalidField {
                field,
                detail: "expected unsigned integer".to_owned(),
            }),
            None => Err(LeaseError::MissingField { field }),
        }
    }

    /// Extract a required `u8` encoded as a canonical `Value::UInt`.
    pub(crate) fn req_u8(&mut self, field: &'static str) -> Result<u8, LeaseError> {
        let raw = self.req_u64(field)?;
        u8::try_from(raw).map_err(|_err| LeaseError::InvalidField {
            field,
            detail: format!("value {raw} exceeds u8::MAX"),
        })
    }

    /// Extract a required boolean (`Value::Bool`) field.
    pub(crate) fn req_bool(&mut self, field: &'static str) -> Result<bool, LeaseError> {
        match self.entries.remove(field) {
            Some(Value::Bool(v)) => Ok(v),
            Some(_) => Err(LeaseError::InvalidField {
                field,
                detail: "expected boolean".to_owned(),
            }),
            None => Err(LeaseError::MissingField { field }),
        }
    }

    /// Extract a required UTF-8 text (`Value::Text`) field.
    pub(crate) fn req_text(&mut self, field: &'static str) -> Result<String, LeaseError> {
        match self.entries.remove(field) {
            Some(Value::Text(s)) => Ok(s),
            Some(_) => Err(LeaseError::InvalidField {
                field,
                detail: "expected UTF-8 text string".to_owned(),
            }),
            None => Err(LeaseError::MissingField { field }),
        }
    }

    /// Extract an optional UTF-8 text field (must be omitted when absent;
    /// explicit `null` is rejected fail-closed).
    pub(crate) fn opt_text(&mut self, field: &'static str) -> Result<Option<String>, LeaseError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Text(s)) => Ok(Some(s)),
            Some(_) => Err(LeaseError::InvalidField {
                field,
                detail: "expected UTF-8 text string when present (null is forbidden)".to_owned(),
            }),
        }
    }

    /// Extract a required fixed-length byte array (`Value::Bytes`).
    pub(crate) fn req_bytes<const N: usize>(
        &mut self,
        field: &'static str,
    ) -> Result<[u8; N], LeaseError> {
        match self.entries.remove(field) {
            Some(Value::Bytes(bytes)) => {
                let len = bytes.len();
                bytes.try_into().map_err(|_err| LeaseError::InvalidField {
                    field,
                    detail: format!("expected {N} bytes, got {len}"),
                })
            }
            Some(_) => Err(LeaseError::InvalidField {
                field,
                detail: format!("expected {N}-byte CBOR byte string"),
            }),
            None => Err(LeaseError::MissingField { field }),
        }
    }

    /// Extract an optional fixed-length byte array (must be omitted when
    /// absent; explicit `null` is rejected fail-closed).
    pub(crate) fn opt_bytes<const N: usize>(
        &mut self,
        field: &'static str,
    ) -> Result<Option<[u8; N]>, LeaseError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Bytes(bytes)) => {
                let len = bytes.len();
                let arr: [u8; N] = bytes.try_into().map_err(|_err| LeaseError::InvalidField {
                    field,
                    detail: format!("expected {N} bytes, got {len}"),
                })?;
                Ok(Some(arr))
            }
            Some(_) => Err(LeaseError::InvalidField {
                field,
                detail: format!(
                    "expected {N}-byte CBOR byte string when present (null is forbidden)"
                ),
            }),
        }
    }

    /// Extract a required nested [`Value`] (for embedded record maps).
    pub(crate) fn req_value(&mut self, field: &'static str) -> Result<Value, LeaseError> {
        self.entries
            .remove(field)
            .ok_or(LeaseError::MissingField { field })
    }

    /// Verify that no unconsumed keys remain in the map.
    pub(crate) fn finish(self) -> Result<(), LeaseError> {
        if let Some((field, _)) = self.entries.into_iter().next() {
            return Err(LeaseError::UnknownField { field });
        }
        Ok(())
    }
}

/// Encode a `Vec<(Value, Value)>` map canonically via [`encode_canonical`].
pub(crate) fn encode_cbor_map(entries: Vec<(&str, Value)>) -> Result<Vec<u8>, LeaseError> {
    let map = cbor_map(entries);
    encode_canonical(&map).map_err(LeaseError::Cbor)
}

/// Build a canonical CBOR [`Value::Map`] from static string keys.
pub(crate) fn cbor_map(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_owned()), v))
            .collect(),
    )
}

/// Return `true` for Unicode bidirectional control characters that can spoof
/// log or UI rendering of lease labels.
const fn is_bidi_control(c: char) -> bool {
    matches!(
        c,
        '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// Validate a bounded, non-empty, non-whitespace-only, control- and bidi-free label.
pub(crate) fn check_bounded_label(
    value: &str,
    field: &'static str,
    max_bytes: usize,
) -> Result<(), LeaseError> {
    if value.trim().is_empty() {
        return Err(LeaseError::InvalidField {
            field,
            detail: "must be non-empty and not whitespace-only".to_owned(),
        });
    }
    if value.len() > max_bytes {
        return Err(LeaseError::InvalidField {
            field,
            detail: format!("byte length {} exceeds limit {max_bytes}", value.len()),
        });
    }
    if value.chars().any(|c| c.is_control() || is_bidi_control(c)) {
        return Err(LeaseError::InvalidField {
            field,
            detail: "must not contain NUL, control, or Unicode bidirectional characters".to_owned(),
        });
    }
    Ok(())
}

/// Serde adapter for `[u8; 64]` signatures supporting both byte-oriented and
/// sequence-oriented serializers (e.g., JSON and postcard).
pub(crate) mod sig64_serde {
    use super::{Deserializer, SeqAccess, Serializer, Visitor, de, fmt};

    pub(crate) fn serialize<S>(bytes: &[u8; 64], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if serializer.is_human_readable() {
            serializer.collect_seq(bytes.iter().copied())
        } else {
            serializer.serialize_bytes(bytes)
        }
    }

    pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<[u8; 64], D::Error>
    where
        D: Deserializer<'de>,
    {
        struct Sig64Visitor;

        impl<'de> Visitor<'de> for Sig64Visitor {
            type Value = [u8; 64];

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a 64-byte Ed25519 signature")
            }

            fn visit_bytes<E>(self, v: &[u8]) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                v.try_into()
                    .map_err(|_err| E::invalid_length(v.len(), &self))
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = [0u8; 64];
                for (idx, slot) in out.iter_mut().enumerate() {
                    *slot = seq
                        .next_element()?
                        .ok_or_else(|| de::Error::invalid_length(idx, &self))?;
                }
                if seq.next_element::<u8>()?.is_some() {
                    return Err(de::Error::invalid_length(65, &self));
                }
                Ok(out)
            }
        }

        if deserializer.is_human_readable() {
            deserializer.deserialize_seq(Sig64Visitor)
        } else {
            deserializer.deserialize_bytes(Sig64Visitor)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CborFields, LeaseError, Value, cbor_map, check_bounded_label, encode_canonical};

    #[test]
    fn check_bounded_label_accepts_valid_and_rejects_control_or_bidi() {
        assert!(check_bounded_label("world/alpha-1", "resource_id", 64).is_ok());
        assert!(matches!(
            check_bounded_label("   ", "resource_id", 64),
            Err(LeaseError::InvalidField {
                field: "resource_id",
                ..
            })
        ));
        assert!(matches!(
            check_bounded_label("abcdef", "resource_id", 4),
            Err(LeaseError::InvalidField {
                field: "resource_id",
                ..
            })
        ));
        assert!(matches!(
            check_bounded_label("bad\nline", "reason", 64),
            Err(LeaseError::InvalidField {
                field: "reason",
                ..
            })
        ));
        assert!(matches!(
            check_bounded_label("c1\u{0085}nel", "resource_id", 64),
            Err(LeaseError::InvalidField {
                field: "resource_id",
                ..
            })
        ));
        assert!(matches!(
            check_bounded_label("spoof\u{202E}txt", "scope_id", 64),
            Err(LeaseError::InvalidField {
                field: "scope_id",
                ..
            })
        ));
        assert!(matches!(
            check_bounded_label("iso\u{2066}label", "scope_id", 64),
            Err(LeaseError::InvalidField {
                field: "scope_id",
                ..
            })
        ));
    }

    #[test]
    fn decode_closed_rejects_unknown_wall_clock_field() {
        let map = cbor_map(vec![
            ("expires_at_ms", Value::UInt(1_700_000_000_000)),
            ("ttl_ms", Value::UInt(5_000)),
        ]);
        let encoded = encode_canonical(&map);
        assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            assert!(matches!(
                CborFields::decode_closed(&bytes, &["ttl_ms"]),
                Err(LeaseError::UnknownField { ref field }) if field == "expires_at_ms"
            ));
        }
    }
}
