//! Closed canonical CBOR codec helpers for [`super`].
//!
//! All wire structures in `id-core::graph::blob_migration` serialize as closed
//! canonical CBOR maps via [`crate::canonical_cbor`]:
//! - Optional fields are omitted when `None`; explicit `null` is rejected.
//! - Unknown keys, missing required keys, non-text keys, duplicate keys,
//!   unsorted keys, non-shortest integers/lengths, indefinite lengths, floats,
//!   tags, and trailing bytes are rejected fail-closed.
//! - Wire representations of [`BlobEncryptionProfile`] and [`BlobResidencyScope`]
//!   match `id.blob/v1` in [`super::super::blob_object`].

use std::collections::{BTreeMap, BTreeSet};

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use crate::signed_envelope::EnvelopeId;

use super::super::blob_object::{BlobDeduplicationTier, BlobEncryptionProfile, BlobResidencyScope};
use super::{BlobMigrationError, MAX_JURISDICTION_BYTES};

/// Validated view over a closed canonical CBOR text-keyed map.
pub(crate) struct CborFields {
    entries: BTreeMap<String, Value>,
}

impl CborFields {
    /// Decode `bytes` via [`decode_canonical`] and require a closed text-keyed map
    /// whose keys are all members of `allowed_keys`.
    pub(crate) fn decode_closed(
        bytes: &[u8],
        allowed_keys: &[&str],
    ) -> Result<Self, BlobMigrationError> {
        let value = decode_canonical(bytes).map_err(BlobMigrationError::Cbor)?;
        Self::from_value(value, allowed_keys)
    }

    /// Validate an already-decoded [`Value`] as a closed text-keyed map.
    pub(crate) fn from_value(
        value: Value,
        allowed_keys: &[&str],
    ) -> Result<Self, BlobMigrationError> {
        let Value::Map(pairs) = value else {
            return Err(BlobMigrationError::InvalidField {
                field: "root",
                detail: "expected canonical CBOR map".to_owned(),
            });
        };
        let mut entries = BTreeMap::new();
        for (key, val) in pairs {
            let Value::Text(name) = key else {
                return Err(BlobMigrationError::InvalidField {
                    field: "map_key",
                    detail: "map keys must be UTF-8 text strings".to_owned(),
                });
            };
            if !allowed_keys.contains(&name.as_str()) {
                return Err(BlobMigrationError::UnknownField { field: name });
            }
            if entries.insert(name.clone(), val).is_some() {
                return Err(BlobMigrationError::InvalidField {
                    field: "map_key",
                    detail: format!("duplicate key `{name}`"),
                });
            }
        }
        Ok(Self { entries })
    }

    /// Extract a required `u64` (`Value::UInt`) field.
    pub(crate) fn req_u64(&mut self, field: &'static str) -> Result<u64, BlobMigrationError> {
        match self.entries.remove(field) {
            Some(Value::UInt(v)) => Ok(v),
            Some(_) => Err(BlobMigrationError::InvalidField {
                field,
                detail: "expected unsigned integer".to_owned(),
            }),
            None => Err(BlobMigrationError::MissingField { field }),
        }
    }

    /// Extract a required UTF-8 text (`Value::Text`) field.
    pub(crate) fn req_text(&mut self, field: &'static str) -> Result<String, BlobMigrationError> {
        match self.entries.remove(field) {
            Some(Value::Text(s)) => Ok(s),
            Some(_) => Err(BlobMigrationError::InvalidField {
                field,
                detail: "expected UTF-8 text string".to_owned(),
            }),
            None => Err(BlobMigrationError::MissingField { field }),
        }
    }

    /// Extract a required fixed-length byte array (`Value::Bytes`).
    pub(crate) fn req_bytes<const N: usize>(
        &mut self,
        field: &'static str,
    ) -> Result<[u8; N], BlobMigrationError> {
        match self.entries.remove(field) {
            Some(Value::Bytes(bytes)) => {
                let len = bytes.len();
                bytes
                    .try_into()
                    .map_err(|_err| BlobMigrationError::InvalidField {
                        field,
                        detail: format!("expected {N} bytes, got {len}"),
                    })
            }
            Some(_) => Err(BlobMigrationError::InvalidField {
                field,
                detail: format!("expected {N}-byte CBOR byte string"),
            }),
            None => Err(BlobMigrationError::MissingField { field }),
        }
    }

    /// Extract an optional fixed-length byte array; omitted when absent and
    /// fails closed on explicit `null` or wrong type.
    pub(crate) fn opt_bytes<const N: usize>(
        &mut self,
        field: &'static str,
    ) -> Result<Option<[u8; N]>, BlobMigrationError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Bytes(bytes)) => {
                let len = bytes.len();
                let arr: [u8; N] =
                    bytes
                        .try_into()
                        .map_err(|_err| BlobMigrationError::InvalidField {
                            field,
                            detail: format!("expected {N} bytes, got {len}"),
                        })?;
                Ok(Some(arr))
            }
            Some(_) => Err(BlobMigrationError::InvalidField {
                field,
                detail: format!(
                    "expected {N}-byte CBOR byte string when present (null is forbidden)"
                ),
            }),
        }
    }

    /// Extract a required nested [`Value`].
    pub(crate) fn req_value(&mut self, field: &'static str) -> Result<Value, BlobMigrationError> {
        self.entries
            .remove(field)
            .ok_or(BlobMigrationError::MissingField { field })
    }

    /// Verify that no unconsumed keys remain.
    pub(crate) fn finish(self) -> Result<(), BlobMigrationError> {
        if let Some((field, _)) = self.entries.into_iter().next() {
            return Err(BlobMigrationError::UnknownField { field });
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
pub(crate) fn encode_cbor_map(entries: Vec<(&str, Value)>) -> Result<Vec<u8>, BlobMigrationError> {
    encode_canonical(&cbor_map(entries)).map_err(BlobMigrationError::Cbor)
}

/// Validate a bounded, non-blank, NUL- and control-character-free UTF-8 label.
pub(crate) fn check_bounded_label(
    value: &str,
    field: &'static str,
    max_bytes: usize,
) -> Result<(), BlobMigrationError> {
    if value.trim().is_empty() {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: "must be non-empty and not whitespace-only".to_owned(),
        });
    }
    if value.len() > max_bytes {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: format!("byte length {} exceeds limit {max_bytes}", value.len()),
        });
    }
    if value.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: "must not contain NUL or ASCII control characters".to_owned(),
        });
    }
    Ok(())
}

/// Validate a jurisdiction label using the exact `id.blob/v1` rule
/// (`1..=64` ASCII `[A-Za-z0-9\-_.]`).
pub(crate) fn is_valid_jurisdiction_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= MAX_JURISDICTION_BYTES
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Encode [`BlobEncryptionProfile`] matching `blob_object.rs`'s closed CBOR format.
pub(crate) fn encryption_to_cbor(profile: BlobEncryptionProfile) -> Value {
    match profile {
        BlobEncryptionProfile::Plaintext => {
            cbor_map(vec![("kind", Value::Text("plaintext".to_owned()))])
        }
        BlobEncryptionProfile::KeyedTenantAead { key_epoch } => cbor_map(vec![
            ("kind", Value::Text("keyed_tenant_aead".to_owned())),
            ("key_epoch", Value::UInt(key_epoch)),
        ]),
        BlobEncryptionProfile::GroupE2ee { group_epoch } => cbor_map(vec![
            ("kind", Value::Text("group_e2ee".to_owned())),
            ("group_epoch", Value::UInt(group_epoch)),
        ]),
    }
}

/// Decode a closed canonical [`BlobEncryptionProfile`] map.
pub(crate) fn encryption_from_cbor(
    value: Value,
    field: &'static str,
) -> Result<BlobEncryptionProfile, BlobMigrationError> {
    let mut fields = CborFields::from_value(value, &["kind", "key_epoch", "group_epoch"])?;
    let kind = fields.req_text("kind")?;
    let profile = match kind.as_str() {
        "plaintext" => BlobEncryptionProfile::Plaintext,
        "keyed_tenant_aead" => BlobEncryptionProfile::KeyedTenantAead {
            key_epoch: fields.req_u64("key_epoch")?,
        },
        "group_e2ee" => BlobEncryptionProfile::GroupE2ee {
            group_epoch: fields.req_u64("group_epoch")?,
        },
        other => {
            return Err(BlobMigrationError::InvalidField {
                field,
                detail: format!("unknown encryption profile `{other}`"),
            });
        }
    };
    fields.finish()?;
    Ok(profile)
}

/// Encode [`BlobResidencyScope`] matching `blob_object.rs`'s closed CBOR format.
pub(crate) fn residency_to_cbor(scope: &BlobResidencyScope) -> Value {
    match scope {
        BlobResidencyScope::Unscoped => {
            cbor_map(vec![("kind", Value::Text("unscoped".to_owned()))])
        }
        BlobResidencyScope::Scoped { jurisdictions } => cbor_map(vec![
            ("kind", Value::Text("scoped".to_owned())),
            (
                "jurisdictions",
                Value::Array(
                    jurisdictions
                        .iter()
                        .map(|j| Value::Text(j.clone()))
                        .collect(),
                ),
            ),
        ]),
    }
}

/// Decode and validate a closed canonical [`BlobResidencyScope`] map, requiring
/// strictly sorted unique valid jurisdiction labels when `Scoped`.
pub(crate) fn residency_from_cbor(
    value: Value,
    field: &'static str,
) -> Result<BlobResidencyScope, BlobMigrationError> {
    let mut fields = CborFields::from_value(value, &["kind", "jurisdictions"])?;
    let kind = fields.req_text("kind")?;
    let scope = match kind.as_str() {
        "unscoped" => BlobResidencyScope::Unscoped,
        "scoped" => {
            let Value::Array(items) = fields.req_value("jurisdictions")? else {
                return Err(BlobMigrationError::InvalidField {
                    field,
                    detail: "jurisdictions must be a CBOR array".to_owned(),
                });
            };
            let mut jurisdictions = BTreeSet::new();
            let mut prev: Option<String> = None;
            for item in items {
                let Value::Text(label) = item else {
                    return Err(BlobMigrationError::InvalidField {
                        field,
                        detail: "jurisdiction entries must be UTF-8 text".to_owned(),
                    });
                };
                if !is_valid_jurisdiction_label(&label) {
                    return Err(BlobMigrationError::InvalidField {
                        field,
                        detail: format!("invalid jurisdiction label `{label}`"),
                    });
                }
                if let Some(ref last) = prev
                    && label.as_str() <= last.as_str()
                {
                    return Err(BlobMigrationError::InvalidField {
                        field,
                        detail: format!(
                            "jurisdictions must be strictly sorted and unique (`{label}` after `{last}`)"
                        ),
                    });
                }
                prev = Some(label.clone());
                jurisdictions.insert(label);
            }
            BlobResidencyScope::Scoped { jurisdictions }
        }
        other => {
            return Err(BlobMigrationError::InvalidField {
                field,
                detail: format!("unknown residency scope `{other}`"),
            });
        }
    };
    fields.finish()?;
    scope.validate()?;
    Ok(scope)
}

/// Encode [`BlobDeduplicationTier`] as a closed canonical CBOR map.
pub(crate) fn tier_to_cbor(tier: &BlobDeduplicationTier) -> Value {
    match tier {
        BlobDeduplicationTier::LocalSingleUserPlaintext => cbor_map(vec![(
            "kind",
            Value::Text("local_single_user_plaintext".to_owned()),
        )]),
        BlobDeduplicationTier::MultiTenantPartitionedAead {
            tenant_id,
            jurisdiction,
        } => cbor_map(vec![
            (
                "kind",
                Value::Text("multi_tenant_partitioned_aead".to_owned()),
            ),
            ("tenant_id", Value::UInt(*tenant_id)),
            ("jurisdiction", Value::Text(jurisdiction.clone())),
        ]),
        BlobDeduplicationTier::PublicImmutablePlaintext => cbor_map(vec![(
            "kind",
            Value::Text("public_immutable_plaintext".to_owned()),
        )]),
    }
}

/// Decode and validate a closed canonical [`BlobDeduplicationTier`] map.
pub(crate) fn tier_from_cbor(
    value: Value,
    field: &'static str,
) -> Result<BlobDeduplicationTier, BlobMigrationError> {
    let mut fields = CborFields::from_value(value, &["kind", "tenant_id", "jurisdiction"])?;
    let kind = fields.req_text("kind")?;
    let tier = match kind.as_str() {
        "local_single_user_plaintext" => BlobDeduplicationTier::LocalSingleUserPlaintext,
        "multi_tenant_partitioned_aead" => {
            let tenant_id = fields.req_u64("tenant_id")?;
            let jurisdiction = fields.req_text("jurisdiction")?;
            if !is_valid_jurisdiction_label(&jurisdiction) {
                return Err(BlobMigrationError::InvalidField {
                    field,
                    detail: format!("invalid tier jurisdiction label `{jurisdiction}`"),
                });
            }
            BlobDeduplicationTier::MultiTenantPartitionedAead {
                tenant_id,
                jurisdiction,
            }
        }
        "public_immutable_plaintext" => BlobDeduplicationTier::PublicImmutablePlaintext,
        other => {
            return Err(BlobMigrationError::InvalidField {
                field,
                detail: format!("unknown deduplication tier `{other}`"),
            });
        }
    };
    fields.finish()?;
    Ok(tier)
}

/// Encode a `raw-blake3-256` [`ContentId`] as `[profile_token, digest_32]`.
pub(crate) fn content_id_to_cbor(
    cid: &ContentId,
    field: &'static str,
) -> Result<Value, BlobMigrationError> {
    if cid.profile() != HashProfile::RawBlake3_256 {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: format!("unsupported hash profile `{}`", cid.profile().token()),
        });
    }
    Ok(Value::Array(vec![
        Value::Text(cid.profile().token().to_owned()),
        Value::Bytes(cid.digest().to_vec()),
    ]))
}

/// Decode a `raw-blake3-256` [`ContentId`] from `[profile_token, digest_32]`.
pub(crate) fn content_id_from_cbor(
    value: Value,
    field: &'static str,
) -> Result<ContentId, BlobMigrationError> {
    let Value::Array(mut items) = value else {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: "expected 2-element CBOR array for content ID".to_owned(),
        });
    };
    if items.len() != 2 {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: format!("expected 2 elements for content ID, got {}", items.len()),
        });
    }
    let digest_val = items.pop();
    let profile_val = items.pop();
    let (Some(Value::Text(profile_tok)), Some(Value::Bytes(digest_bytes))) =
        (profile_val, digest_val)
    else {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: "expected [text, bytes] for content ID".to_owned(),
        });
    };
    let Some(profile) = HashProfile::from_token(&profile_tok) else {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: format!("unknown hash profile `{profile_tok}`"),
        });
    };
    if profile != HashProfile::RawBlake3_256 {
        return Err(BlobMigrationError::InvalidField {
            field,
            detail: format!("unsupported hash profile `{profile_tok}`"),
        });
    }
    let digest: [u8; DIGEST_BYTES] =
        digest_bytes
            .try_into()
            .map_err(|_err| BlobMigrationError::InvalidField {
                field,
                detail: format!("expected {DIGEST_BYTES}-byte digest"),
            })?;
    Ok(ContentId::new(profile, digest))
}

/// Encode an [`EnvelopeId`] via its underlying `raw-blake3-256` [`ContentId`].
pub(crate) fn envelope_id_to_cbor(
    id: &EnvelopeId,
    field: &'static str,
) -> Result<Value, BlobMigrationError> {
    content_id_to_cbor(id.content_id(), field)
}

/// Decode an [`EnvelopeId`] via its underlying `raw-blake3-256` [`ContentId`].
pub(crate) fn envelope_id_from_cbor(
    value: Value,
    field: &'static str,
) -> Result<EnvelopeId, BlobMigrationError> {
    Ok(EnvelopeId::from_content_id(content_id_from_cbor(
        value, field,
    )?))
}
