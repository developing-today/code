//! Closed canonical CBOR persistence codec for `id-store::blob_migration`
//! tables (`blob_migrations_v1`, `blob_migration_staged_v1`, `blob_migration_pins_v1`).

use std::collections::BTreeMap;

use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::graph::blob_migration::MigrationPlanId;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::EnvelopeId;

use super::{ActiveMigrationPin, BlobMigrationStoreError, MigrationState};

pub(crate) const SCHEMA_MIGRATION_RECORD: &str = "id.blob-migration-record/v1";
pub(crate) const SCHEMA_MIGRATION_STAGED: &str = "id.blob-migration-staged/v1";
pub(crate) const SCHEMA_MIGRATION_PIN: &str = "id.blob-migration-pin/v1";

/// Deterministic `BLOB_PINS` mirror reason string for an active migration's source payload.
pub(crate) fn source_pin_reason(plan_id: &MigrationPlanId) -> String {
    format!("migration:{}:source", plan_id.to_hex())
}

/// Deterministic `BLOB_PINS` mirror reason string for an active migration's target payload.
pub(crate) fn target_pin_reason(plan_id: &MigrationPlanId) -> String {
    format!("migration:{}:target", plan_id.to_hex())
}

/// Persisted canonical record stored in `blob_migrations_v1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PersistedMigrationRecord {
    pub(crate) plan_id: MigrationPlanId,
    pub(crate) state: MigrationState,
    pub(crate) plan_cbor: Vec<u8>,
    pub(crate) waiver_cbor: Option<Vec<u8>>,
    pub(crate) source_blob_id: EnvelopeId,
    pub(crate) source_content_id: ContentId,
    pub(crate) target_blob_id: Option<EnvelopeId>,
    pub(crate) target_content_id: Option<ContentId>,
    pub(crate) receipt_cbor: Option<Vec<u8>>,
    pub(crate) created_mono_ms: u64,
    pub(crate) updated_mono_ms: u64,
    pub(crate) abort_reason: Option<String>,
}

/// Isolated staged migration artifact stored in `blob_migration_staged_v1`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StagedMigrationArtifact {
    pub(crate) plan_id: MigrationPlanId,
    pub(crate) target_envelope_cbor: Vec<u8>,
    pub(crate) target_payload_bytes: Vec<u8>,
    pub(crate) succeeds_edge_cbor: Vec<u8>,
    pub(crate) receipt_cbor: Vec<u8>,
    pub(crate) staged_mono_ms: u64,
}

struct StoreCborMap {
    entries: BTreeMap<String, Value>,
}

impl StoreCborMap {
    fn decode_closed(bytes: &[u8], allowed: &[&str]) -> Result<Self, BlobMigrationStoreError> {
        let value = decode_canonical(bytes)?;
        let Value::Map(pairs) = value else {
            return Err(BlobMigrationStoreError::CorruptRecord {
                detail: "expected canonical CBOR map".to_owned(),
            });
        };
        let mut entries = BTreeMap::new();
        for (k, v) in pairs {
            let Value::Text(name) = k else {
                return Err(BlobMigrationStoreError::CorruptRecord {
                    detail: "map keys must be UTF-8 text".to_owned(),
                });
            };
            if !allowed.contains(&name.as_str()) {
                return Err(BlobMigrationStoreError::CorruptRecord {
                    detail: format!("unknown field `{name}`"),
                });
            }
            if entries.insert(name, v).is_some() {
                return Err(BlobMigrationStoreError::CorruptRecord {
                    detail: "duplicate map key".to_owned(),
                });
            }
        }
        Ok(Self { entries })
    }

    fn req_text(&mut self, field: &str) -> Result<String, BlobMigrationStoreError> {
        match self.entries.remove(field) {
            Some(Value::Text(s)) => Ok(s),
            _ => Err(BlobMigrationStoreError::CorruptRecord {
                detail: format!("missing or invalid text field `{field}`"),
            }),
        }
    }

    fn opt_text(&mut self, field: &str) -> Result<Option<String>, BlobMigrationStoreError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Text(s)) => Ok(Some(s)),
            Some(_) => Err(BlobMigrationStoreError::CorruptRecord {
                detail: format!("invalid optional text field `{field}`"),
            }),
        }
    }

    fn req_u64(&mut self, field: &str) -> Result<u64, BlobMigrationStoreError> {
        match self.entries.remove(field) {
            Some(Value::UInt(v)) => Ok(v),
            _ => Err(BlobMigrationStoreError::CorruptRecord {
                detail: format!("missing or invalid u64 field `{field}`"),
            }),
        }
    }

    fn req_vec(&mut self, field: &str) -> Result<Vec<u8>, BlobMigrationStoreError> {
        match self.entries.remove(field) {
            Some(Value::Bytes(b)) => Ok(b),
            _ => Err(BlobMigrationStoreError::CorruptRecord {
                detail: format!("missing or invalid bytes field `{field}`"),
            }),
        }
    }

    fn opt_vec(&mut self, field: &str) -> Result<Option<Vec<u8>>, BlobMigrationStoreError> {
        match self.entries.remove(field) {
            None => Ok(None),
            Some(Value::Bytes(b)) => Ok(Some(b)),
            Some(_) => Err(BlobMigrationStoreError::CorruptRecord {
                detail: format!("invalid optional bytes field `{field}`"),
            }),
        }
    }

    fn req_bytes32(&mut self, field: &str) -> Result<[u8; DIGEST_BYTES], BlobMigrationStoreError> {
        let vec = self.req_vec(field)?;
        vec.try_into()
            .map_err(|_err| BlobMigrationStoreError::CorruptRecord {
                detail: format!("field `{field}` must be 32 bytes"),
            })
    }

    fn opt_bytes32(
        &mut self,
        field: &str,
    ) -> Result<Option<[u8; DIGEST_BYTES]>, BlobMigrationStoreError> {
        match self.opt_vec(field)? {
            None => Ok(None),
            Some(vec) => {
                let arr: [u8; DIGEST_BYTES] =
                    vec.try_into()
                        .map_err(|_err| BlobMigrationStoreError::CorruptRecord {
                            detail: format!("field `{field}` must be 32 bytes"),
                        })?;
                Ok(Some(arr))
            }
        }
    }

    fn finish(self) -> Result<(), BlobMigrationStoreError> {
        if let Some((k, _)) = self.entries.into_iter().next() {
            return Err(BlobMigrationStoreError::CorruptRecord {
                detail: format!("unconsumed field `{k}`"),
            });
        }
        Ok(())
    }
}

fn cbor_map_bytes(entries: Vec<(&str, Value)>) -> Result<Vec<u8>, BlobMigrationStoreError> {
    let map = Value::Map(
        entries
            .into_iter()
            .map(|(k, v)| (Value::Text(k.to_owned()), v))
            .collect(),
    );
    encode_canonical(&map).map_err(BlobMigrationStoreError::Cbor)
}

fn raw_envelope_id(digest: [u8; DIGEST_BYTES]) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, digest))
}

fn raw_cid(digest: [u8; DIGEST_BYTES]) -> ContentId {
    ContentId::new(HashProfile::RawBlake3_256, digest)
}

pub(crate) fn encode_migration_record(
    rec: &PersistedMigrationRecord,
) -> Result<Vec<u8>, BlobMigrationStoreError> {
    let mut entries = vec![
        ("schema", Value::Text(SCHEMA_MIGRATION_RECORD.to_owned())),
        ("plan_id", Value::Bytes(rec.plan_id.as_bytes().to_vec())),
        ("state", Value::Text(rec.state.as_str().to_owned())),
        ("plan_cbor", Value::Bytes(rec.plan_cbor.clone())),
        (
            "source_blob_id",
            Value::Bytes(rec.source_blob_id.content_id().digest().to_vec()),
        ),
        (
            "source_content_id",
            Value::Bytes(rec.source_content_id.digest().to_vec()),
        ),
        ("created_mono_ms", Value::UInt(rec.created_mono_ms)),
        ("updated_mono_ms", Value::UInt(rec.updated_mono_ms)),
    ];
    if let Some(ref w) = rec.waiver_cbor {
        entries.push(("waiver_cbor", Value::Bytes(w.clone())));
    }
    if let Some(tid) = rec.target_blob_id {
        entries.push((
            "target_blob_id",
            Value::Bytes(tid.content_id().digest().to_vec()),
        ));
    }
    if let Some(tcid) = rec.target_content_id {
        entries.push(("target_content_id", Value::Bytes(tcid.digest().to_vec())));
    }
    if let Some(ref r) = rec.receipt_cbor {
        entries.push(("receipt_cbor", Value::Bytes(r.clone())));
    }
    if let Some(ref reason) = rec.abort_reason {
        entries.push(("abort_reason", Value::Text(reason.clone())));
    }
    cbor_map_bytes(entries)
}

pub(crate) fn decode_migration_record(
    bytes: &[u8],
) -> Result<PersistedMigrationRecord, BlobMigrationStoreError> {
    const ALLOWED: &[&str] = &[
        "schema",
        "plan_id",
        "state",
        "plan_cbor",
        "waiver_cbor",
        "source_blob_id",
        "source_content_id",
        "target_blob_id",
        "target_content_id",
        "receipt_cbor",
        "created_mono_ms",
        "updated_mono_ms",
        "abort_reason",
    ];
    let mut map = StoreCborMap::decode_closed(bytes, ALLOWED)?;
    let schema = map.req_text("schema")?;
    if schema != SCHEMA_MIGRATION_RECORD {
        return Err(BlobMigrationStoreError::CorruptRecord {
            detail: format!("unexpected migration record schema `{schema}`"),
        });
    }
    let state_str = map.req_text("state")?;
    let state = MigrationState::from_str_tag(&state_str).ok_or_else(|| {
        BlobMigrationStoreError::CorruptRecord {
            detail: format!("unknown migration state `{state_str}`"),
        }
    })?;
    let rec = PersistedMigrationRecord {
        plan_id: MigrationPlanId::new(map.req_bytes32("plan_id")?),
        state,
        plan_cbor: map.req_vec("plan_cbor")?,
        waiver_cbor: map.opt_vec("waiver_cbor")?,
        source_blob_id: raw_envelope_id(map.req_bytes32("source_blob_id")?),
        source_content_id: raw_cid(map.req_bytes32("source_content_id")?),
        target_blob_id: map.opt_bytes32("target_blob_id")?.map(raw_envelope_id),
        target_content_id: map.opt_bytes32("target_content_id")?.map(raw_cid),
        receipt_cbor: map.opt_vec("receipt_cbor")?,
        created_mono_ms: map.req_u64("created_mono_ms")?,
        updated_mono_ms: map.req_u64("updated_mono_ms")?,
        abort_reason: map.opt_text("abort_reason")?,
    };
    map.finish()?;
    Ok(rec)
}

pub(crate) fn encode_staged_artifact(
    staged: &StagedMigrationArtifact,
) -> Result<Vec<u8>, BlobMigrationStoreError> {
    cbor_map_bytes(vec![
        ("schema", Value::Text(SCHEMA_MIGRATION_STAGED.to_owned())),
        ("plan_id", Value::Bytes(staged.plan_id.as_bytes().to_vec())),
        (
            "target_envelope_cbor",
            Value::Bytes(staged.target_envelope_cbor.clone()),
        ),
        (
            "target_payload_bytes",
            Value::Bytes(staged.target_payload_bytes.clone()),
        ),
        (
            "succeeds_edge_cbor",
            Value::Bytes(staged.succeeds_edge_cbor.clone()),
        ),
        ("receipt_cbor", Value::Bytes(staged.receipt_cbor.clone())),
        ("staged_mono_ms", Value::UInt(staged.staged_mono_ms)),
    ])
}

pub(crate) fn decode_staged_artifact(
    bytes: &[u8],
) -> Result<StagedMigrationArtifact, BlobMigrationStoreError> {
    const ALLOWED: &[&str] = &[
        "schema",
        "plan_id",
        "target_envelope_cbor",
        "target_payload_bytes",
        "succeeds_edge_cbor",
        "receipt_cbor",
        "staged_mono_ms",
    ];
    let mut map = StoreCborMap::decode_closed(bytes, ALLOWED)?;
    let schema = map.req_text("schema")?;
    if schema != SCHEMA_MIGRATION_STAGED {
        return Err(BlobMigrationStoreError::CorruptRecord {
            detail: format!("unexpected staged migration schema `{schema}`"),
        });
    }
    let artifact = StagedMigrationArtifact {
        plan_id: MigrationPlanId::new(map.req_bytes32("plan_id")?),
        target_envelope_cbor: map.req_vec("target_envelope_cbor")?,
        target_payload_bytes: map.req_vec("target_payload_bytes")?,
        succeeds_edge_cbor: map.req_vec("succeeds_edge_cbor")?,
        receipt_cbor: map.req_vec("receipt_cbor")?,
        staged_mono_ms: map.req_u64("staged_mono_ms")?,
    };
    map.finish()?;
    Ok(artifact)
}

pub(crate) fn encode_active_pin(
    pin: &ActiveMigrationPin,
) -> Result<Vec<u8>, BlobMigrationStoreError> {
    if !matches!(
        pin.state,
        MigrationState::Planned | MigrationState::Staged | MigrationState::Committed
    ) {
        return Err(BlobMigrationStoreError::CorruptRecord {
            detail: format!(
                "active migration pin cannot hold terminal state {:?}",
                pin.state
            ),
        });
    }
    let mut entries = vec![
        ("schema", Value::Text(SCHEMA_MIGRATION_PIN.to_owned())),
        ("plan_id", Value::Bytes(pin.plan_id.as_bytes().to_vec())),
        ("state", Value::Text(pin.state.as_str().to_owned())),
        (
            "source_blob_id",
            Value::Bytes(pin.source_blob_id.content_id().digest().to_vec()),
        ),
        (
            "source_content_id",
            Value::Bytes(pin.source_content_id.digest().to_vec()),
        ),
        ("updated_mono_ms", Value::UInt(pin.updated_mono_ms)),
    ];
    if let Some(tid) = pin.target_blob_id {
        entries.push((
            "target_blob_id",
            Value::Bytes(tid.content_id().digest().to_vec()),
        ));
    }
    if let Some(tcid) = pin.target_content_id {
        entries.push(("target_content_id", Value::Bytes(tcid.digest().to_vec())));
    }
    cbor_map_bytes(entries)
}

pub(crate) fn decode_active_pin(
    bytes: &[u8],
) -> Result<ActiveMigrationPin, BlobMigrationStoreError> {
    const ALLOWED: &[&str] = &[
        "schema",
        "plan_id",
        "state",
        "source_blob_id",
        "source_content_id",
        "target_blob_id",
        "target_content_id",
        "updated_mono_ms",
    ];
    let mut map = StoreCborMap::decode_closed(bytes, ALLOWED)?;
    let schema = map.req_text("schema")?;
    if schema != SCHEMA_MIGRATION_PIN {
        return Err(BlobMigrationStoreError::CorruptRecord {
            detail: format!("unexpected migration pin schema `{schema}`"),
        });
    }
    let state_str = map.req_text("state")?;
    let state = MigrationState::from_str_tag(&state_str).ok_or_else(|| {
        BlobMigrationStoreError::CorruptRecord {
            detail: format!("unknown migration pin state `{state_str}`"),
        }
    })?;
    if !matches!(
        state,
        MigrationState::Planned | MigrationState::Staged | MigrationState::Committed
    ) {
        return Err(BlobMigrationStoreError::CorruptRecord {
            detail: format!("invalid active migration pin state `{state_str}`"),
        });
    }
    let pin = ActiveMigrationPin {
        plan_id: MigrationPlanId::new(map.req_bytes32("plan_id")?),
        state,
        source_blob_id: raw_envelope_id(map.req_bytes32("source_blob_id")?),
        source_content_id: raw_cid(map.req_bytes32("source_content_id")?),
        target_blob_id: map.opt_bytes32("target_blob_id")?.map(raw_envelope_id),
        target_content_id: map.opt_bytes32("target_content_id")?.map(raw_cid),
        updated_mono_ms: map.req_u64("updated_mono_ms")?,
    };
    map.finish()?;
    Ok(pin)
}
