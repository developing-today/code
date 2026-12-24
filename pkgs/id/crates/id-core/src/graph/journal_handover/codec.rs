//! Closed canonical CBOR codec helpers for [`super`].
//!
//! All wire records serialize as closed canonical CBOR text-keyed maps via
//! [`crate::canonical_cbor`]:
//! - Optional fields are omitted when `None`; explicit CBOR `null` fails closed.
//! - Unknown keys, missing required keys, non-text keys, duplicate keys,
//!   unsorted keys, non-shortest integers/lengths, indefinite lengths, floats,
//!   tags, and trailing bytes are rejected fail-closed.
//! - Witness key arrays and signature arrays are strictly sorted ascending by
//!   32-byte key with zero duplicates.

use std::collections::{BTreeMap, BTreeSet};

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use crate::signed_envelope::EnvelopeId;

use super::super::journal::{JournalCheckpointPolicy, MAX_WITNESS_SIGS};
use super::{HandoverError, HandoverWitnessSig, validate_checkpoint_policy};

/// Validated view over a closed canonical CBOR text-keyed map.
pub(crate) struct CborFields {
    entries: BTreeMap<String, Value>,
}

impl CborFields {
    /// Decode `bytes` via [`decode_canonical`] and require a closed text-keyed map.
    pub(crate) fn decode_closed(
        bytes: &[u8],
        allowed_keys: &[&str],
    ) -> Result<Self, HandoverError> {
        let value = decode_canonical(bytes).map_err(HandoverError::Cbor)?;
        Self::from_value(value, allowed_keys)
    }

    /// Validate an already-decoded [`Value`] as a closed text-keyed map.
    pub(crate) fn from_value(value: Value, allowed_keys: &[&str]) -> Result<Self, HandoverError> {
        let Value::Map(pairs) = value else {
            return Err(HandoverError::InvalidField {
                field: "root",
                detail: "expected canonical CBOR map".to_owned(),
            });
        };
        let mut entries = BTreeMap::new();
        for (key, val) in pairs {
            let Value::Text(name) = key else {
                return Err(HandoverError::InvalidField {
                    field: "map_key",
                    detail: "map keys must be UTF-8 text strings".to_owned(),
                });
            };
            if !allowed_keys.contains(&name.as_str()) {
                return Err(HandoverError::UnknownField { field: name });
            }
            if entries.insert(name.clone(), val).is_some() {
                return Err(HandoverError::InvalidField {
                    field: "map_key",
                    detail: format!("duplicate key `{name}`"),
                });
            }
        }
        Ok(Self { entries })
    }

    /// Extract a required `u64` (`Value::UInt`) field.
    pub(crate) fn req_u64(&mut self, field: &'static str) -> Result<u64, HandoverError> {
        match self.entries.remove(field) {
            Some(Value::UInt(v)) => Ok(v),
            Some(_) => Err(HandoverError::InvalidField {
                field,
                detail: "expected unsigned integer".to_owned(),
            }),
            None => Err(HandoverError::MissingField { field }),
        }
    }

    /// Extract a required UTF-8 text (`Value::Text`) field.
    pub(crate) fn req_text(&mut self, field: &'static str) -> Result<String, HandoverError> {
        match self.entries.remove(field) {
            Some(Value::Text(s)) => Ok(s),
            Some(_) => Err(HandoverError::InvalidField {
                field,
                detail: "expected UTF-8 text string".to_owned(),
            }),
            None => Err(HandoverError::MissingField { field }),
        }
    }

    /// Extract a required fixed-length byte array (`Value::Bytes`).
    pub(crate) fn req_bytes<const N: usize>(
        &mut self,
        field: &'static str,
    ) -> Result<[u8; N], HandoverError> {
        match self.entries.remove(field) {
            Some(Value::Bytes(bytes)) => {
                let len = bytes.len();
                bytes
                    .try_into()
                    .map_err(|_err| HandoverError::InvalidField {
                        field,
                        detail: format!("expected {N} bytes, got {len}"),
                    })
            }
            Some(_) => Err(HandoverError::InvalidField {
                field,
                detail: format!("expected {N}-byte CBOR byte string"),
            }),
            None => Err(HandoverError::MissingField { field }),
        }
    }

    /// Extract an optional fixed-length byte array; omitted when absent and
    /// fails closed on explicit `null` or wrong type.
    pub(crate) fn opt_bytes<const N: usize>(
        &mut self,
        field: &'static str,
    ) -> Result<Option<[u8; N]>, HandoverError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Bytes(bytes)) => {
                let len = bytes.len();
                let arr: [u8; N] =
                    bytes
                        .try_into()
                        .map_err(|_err| HandoverError::InvalidField {
                            field,
                            detail: format!("expected {N} bytes, got {len}"),
                        })?;
                Ok(Some(arr))
            }
            Some(_) => Err(HandoverError::InvalidField {
                field,
                detail: format!(
                    "expected {N}-byte CBOR byte string when present (null is forbidden)"
                ),
            }),
        }
    }

    /// Extract a required nested [`Value`].
    pub(crate) fn req_value(&mut self, field: &'static str) -> Result<Value, HandoverError> {
        self.entries
            .remove(field)
            .ok_or(HandoverError::MissingField { field })
    }

    /// Extract a required CBOR array (`Value::Array`).
    pub(crate) fn req_array(&mut self, field: &'static str) -> Result<Vec<Value>, HandoverError> {
        match self.entries.remove(field) {
            Some(Value::Array(items)) => Ok(items),
            Some(_) => Err(HandoverError::InvalidField {
                field,
                detail: "expected CBOR array".to_owned(),
            }),
            None => Err(HandoverError::MissingField { field }),
        }
    }

    /// Verify that no unconsumed keys remain.
    pub(crate) fn finish(self) -> Result<(), HandoverError> {
        if let Some((field, _)) = self.entries.into_iter().next() {
            return Err(HandoverError::UnknownField { field });
        }
        Ok(())
    }
}

/// Build a canonical CBOR [`Value::Map`] from static key names.
pub(crate) fn cbor_map(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_owned()), v))
            .collect(),
    )
}

/// Encode static-keyed entries as canonical CBOR bytes.
pub(crate) fn encode_cbor_map(entries: Vec<(&str, Value)>) -> Result<Vec<u8>, HandoverError> {
    encode_canonical(&cbor_map(entries)).map_err(HandoverError::Cbor)
}

/// Validate a bounded, non-blank, NUL- and control-character-free UTF-8 label.
pub(crate) fn check_bounded_label(
    value: &str,
    field: &'static str,
    max_bytes: usize,
) -> Result<(), HandoverError> {
    if value.trim().is_empty() {
        return Err(HandoverError::InvalidField {
            field,
            detail: "must be non-empty and not whitespace-only".to_owned(),
        });
    }
    if value.len() > max_bytes {
        return Err(HandoverError::InvalidField {
            field,
            detail: format!("byte length {} exceeds limit {max_bytes}", value.len()),
        });
    }
    if value.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(HandoverError::InvalidField {
            field,
            detail: "must not contain NUL or ASCII control characters".to_owned(),
        });
    }
    Ok(())
}

/// Verify an [`EnvelopeId`] uses `HashProfile::RawBlake3_256`.
pub(crate) fn check_raw_blake3_id(
    id: &EnvelopeId,
    field: &'static str,
) -> Result<(), HandoverError> {
    if id.content_id().profile() != HashProfile::RawBlake3_256 {
        return Err(HandoverError::InvalidField {
            field,
            detail: "must use raw-blake3-256 profile".to_owned(),
        });
    }
    Ok(())
}

/// Construct a `RawBlake3_256` [`EnvelopeId`] from raw 32-byte digest bytes.
pub(crate) const fn envelope_id_from_bytes(bytes: [u8; DIGEST_BYTES]) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
}

/// Encode a [`JournalCheckpointPolicy`] as a closed canonical CBOR map value.
pub(crate) fn checkpoint_policy_to_cbor(policy: &JournalCheckpointPolicy) -> Value {
    cbor_map(vec![
        ("max_entries", Value::UInt(policy.max_entries)),
        ("quorum_m", Value::UInt(u64::from(policy.quorum_m))),
        (
            "witness_keys",
            Value::Array(
                policy
                    .witness_keys
                    .iter()
                    .map(|key| Value::Bytes(key.to_vec()))
                    .collect(),
            ),
        ),
    ])
}

/// Encode a validated [`JournalCheckpointPolicy`] as canonical CBOR bytes.
pub(crate) fn encode_checkpoint_policy_bytes(
    policy: &JournalCheckpointPolicy,
) -> Result<Vec<u8>, HandoverError> {
    encode_canonical(&checkpoint_policy_to_cbor(policy)).map_err(HandoverError::Cbor)
}

/// Decode a closed canonical CBOR [`JournalCheckpointPolicy`], rejecting
/// unsorted or duplicate `witness_keys`.
pub(crate) fn checkpoint_policy_from_cbor(
    value: Value,
    field: &'static str,
) -> Result<JournalCheckpointPolicy, HandoverError> {
    let mut fields = CborFields::from_value(value, &["max_entries", "quorum_m", "witness_keys"])?;
    let max_entries = fields.req_u64("max_entries")?;
    let quorum_u64 = fields.req_u64("quorum_m")?;
    let quorum_m = u16::try_from(quorum_u64).map_err(|_err| HandoverError::InvalidField {
        field: "quorum_m",
        detail: "quorum_m out of u16 range".to_owned(),
    })?;
    let raw_keys = fields.req_array("witness_keys")?;
    fields.finish()?;

    if raw_keys.len() > MAX_WITNESS_SIGS {
        return Err(HandoverError::InvalidField {
            field: "witness_keys",
            detail: format!(
                "witness_keys count {} exceeds maximum {MAX_WITNESS_SIGS}",
                raw_keys.len()
            ),
        });
    }

    let mut witness_keys = BTreeSet::new();
    let mut prev_key: Option<[u8; 32]> = None;
    for item in raw_keys {
        let Value::Bytes(bytes) = item else {
            return Err(HandoverError::InvalidField {
                field: "witness_keys",
                detail: "witness key must be a 32-byte CBOR byte string".to_owned(),
            });
        };
        let len = bytes.len();
        let key: [u8; 32] = bytes
            .try_into()
            .map_err(|_err| HandoverError::InvalidField {
                field: "witness_keys",
                detail: format!("witness key must be 32 bytes, got {len}"),
            })?;
        if let Some(prev) = prev_key {
            if key == prev {
                return Err(HandoverError::DuplicateWitness);
            }
            if key < prev {
                return Err(HandoverError::InvalidField {
                    field: "witness_keys",
                    detail: "witness_keys must be sorted strictly ascending".to_owned(),
                });
            }
        }
        if !witness_keys.insert(key) {
            return Err(HandoverError::DuplicateWitness);
        }
        prev_key = Some(key);
    }

    let policy = JournalCheckpointPolicy {
        max_entries,
        quorum_m,
        witness_keys,
    };
    validate_checkpoint_policy(&policy, field)?;
    Ok(policy)
}

/// Encode witness signatures canonically sorted ascending by `key`, rejecting
/// duplicates or out-of-range counts.
pub(crate) fn witness_sigs_to_cbor(
    sigs: &[HandoverWitnessSig],
    field: &'static str,
) -> Result<Value, HandoverError> {
    if sigs.len() > MAX_WITNESS_SIGS {
        return Err(HandoverError::InvalidField {
            field,
            detail: format!(
                "signature count {} exceeds maximum {MAX_WITNESS_SIGS}",
                sigs.len()
            ),
        });
    }
    let mut sorted = sigs.to_vec();
    sorted.sort_by_key(|sig| sig.key);
    let mut seen = BTreeSet::new();
    let mut items = Vec::with_capacity(sorted.len());
    for sig in sorted {
        if !seen.insert(sig.key) {
            return Err(HandoverError::DuplicateWitness);
        }
        items.push(cbor_map(vec![
            ("key", Value::Bytes(sig.key.to_vec())),
            ("signature", Value::Bytes(sig.signature.to_vec())),
        ]));
    }
    Ok(Value::Array(items))
}

/// Decode a strictly sorted, duplicate-free array of [`HandoverWitnessSig`].
pub(crate) fn witness_sigs_from_cbor(
    items: Vec<Value>,
    field: &'static str,
) -> Result<Vec<HandoverWitnessSig>, HandoverError> {
    if items.len() > MAX_WITNESS_SIGS {
        return Err(HandoverError::InvalidField {
            field,
            detail: format!(
                "signature count {} exceeds maximum {MAX_WITNESS_SIGS}",
                items.len()
            ),
        });
    }
    let mut out = Vec::with_capacity(items.len());
    let mut prev_key: Option<[u8; 32]> = None;
    for item in items {
        let mut fields = CborFields::from_value(item, &["key", "signature"])?;
        let key = fields.req_bytes::<32>("key")?;
        let signature = fields.req_bytes::<64>("signature")?;
        fields.finish()?;
        if let Some(prev) = prev_key {
            if key == prev {
                return Err(HandoverError::DuplicateWitness);
            }
            if key < prev {
                return Err(HandoverError::InvalidField {
                    field,
                    detail: "witness signatures must be sorted strictly ascending by key"
                        .to_owned(),
                });
            }
        }
        prev_key = Some(key);
        out.push(HandoverWitnessSig { key, signature });
    }
    Ok(out)
}
