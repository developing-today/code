//! ACID `redb` persistence and crash-safe state machine for `id.blob/v1`
//! migrations (`IDEA-0654`, `IDEA-0450`, `IDEA-0519`).
//!
//! All migration tables (`blob_migrations_v1`, `blob_migration_staged_v1`,
//! `blob_migration_pins_v1`) live inside the same [`redb::Database`] owned by
//! [`BlobObjectStore`] so `Staged -> Committed` atomically publishes target
//! metadata, target ciphertext payload, the `id/succeeds` lineage edge, active
//! migration pins, and the signed [`BlobMigrationReceipt`] inside a **single**
//! `redb::WriteTransaction`.

use std::fmt;

use id_core::graph::blob_migration::{
    BlobMigrationError, BlobMigrationExecutor, BlobMigrationKeyPair, BlobMigrationPlan,
    BlobMigrationPolicyContext, BlobMigrationReceipt, MigrationPlanId, ResidencyWaiver,
    execute_blob_migration, verify_blob_migration,
};
use id_core::graph::blob_object::{BlobLineageEdge, BlobLineageKind, open_blob_object};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::ContentId;
use id_core::signed_envelope::{Envelope, EnvelopeId};
use redb::ReadableTable;

use crate::blob_object_store::{
    BLOB_MIGRATION_PINS, BLOB_MIGRATION_STAGED, BLOB_MIGRATIONS, BlobObjectStore,
    BlobObjectStoreError,
};
use crate::graph_gc::{BlobObjectId, PartitionGcBarrier};

mod codec;
pub mod scheduler;
mod types;

pub use types::{
    ActiveMigrationPin, BlobMigrationStoreError, MAX_ABORT_REASON_BYTES, MigrationRecord,
    MigrationState, UnpinSourceOutcome,
};

use codec::{
    PersistedMigrationRecord, StagedMigrationArtifact, decode_active_pin, decode_migration_record,
    decode_staged_artifact, encode_active_pin, encode_migration_record, encode_staged_artifact,
};

pub(crate) use codec::{source_pin_reason, target_pin_reason};

fn storage_err(err: impl fmt::Display) -> BlobMigrationStoreError {
    BlobMigrationStoreError::Storage(err.to_string())
}

/// Crate-internal helper allowing [`BlobObjectStore`] to decode active
/// migration pins during GC planning and atomic deletion checks.
pub(crate) fn decode_active_migration_pin_for_gc(
    key: &[u8],
    bytes: &[u8],
) -> Result<ActiveMigrationPin, BlobObjectStoreError> {
    let pin = decode_active_pin(bytes)
        .map_err(|err| BlobObjectStoreError::CorruptMigrationState(err.to_string()))?;
    if key != pin.plan_id.as_bytes().as_slice() {
        return Err(BlobObjectStoreError::CorruptMigrationState(
            "blob_migration_pins_v1 key does not match persisted plan_id".to_owned(),
        ));
    }
    Ok(pin)
}

fn ensure_key_matches_plan_id(
    key: &[u8],
    plan_id: &MigrationPlanId,
    table: &'static str,
) -> Result<(), BlobMigrationStoreError> {
    if key != plan_id.as_bytes().as_slice() {
        return Err(BlobMigrationStoreError::CorruptRecord {
            detail: format!("{table}: table key does not match persisted plan_id"),
        });
    }
    Ok(())
}

fn hydrate_record(
    persisted: PersistedMigrationRecord,
) -> Result<MigrationRecord, BlobMigrationStoreError> {
    let plan = BlobMigrationPlan::decode_and_verify(&persisted.plan_cbor)?;
    let computed_id = plan.plan_id()?;
    if computed_id != persisted.plan_id {
        return Err(BlobMigrationStoreError::CorruptRecord {
            detail: "persisted plan_id does not match plan canonical digest".to_owned(),
        });
    }
    let waiver = match persisted.waiver_cbor {
        Some(ref bytes) => Some(ResidencyWaiver::decode_and_verify(bytes)?),
        None => None,
    };
    let receipt = match persisted.receipt_cbor {
        Some(ref bytes) => {
            let r = BlobMigrationReceipt::decode_and_verify(bytes)?;
            if r.payload.plan_id != persisted.plan_id {
                return Err(BlobMigrationStoreError::CorruptRecord {
                    detail: "persisted receipt plan_id mismatch".to_owned(),
                });
            }
            Some(r)
        }
        None => None,
    };
    Ok(MigrationRecord {
        plan_id: persisted.plan_id,
        state: persisted.state,
        plan,
        waiver,
        source_blob_id: persisted.source_blob_id,
        source_content_id: persisted.source_content_id,
        target_blob_id: persisted.target_blob_id,
        target_content_id: persisted.target_content_id,
        receipt,
        created_mono_ms: persisted.created_mono_ms,
        updated_mono_ms: persisted.updated_mono_ms,
        abort_reason: persisted.abort_reason,
    })
}

fn validate_plan_and_waiver_policy(
    plan: &BlobMigrationPlan,
    waiver: Option<&ResidencyWaiver>,
    policy_ctx: &BlobMigrationPolicyContext<'_>,
) -> Result<(), BlobMigrationStoreError> {
    let relation = plan.verify()?;
    match waiver {
        Some(w) => {
            let _ = w.verify_for_plan(
                plan,
                policy_ctx.authorized_policy_issuers,
                policy_ctx.min_policy_epoch,
            )?;
        }
        None if relation.requires_waiver() => {
            return Err(BlobMigrationError::ResidencyWideningRequiresWaiver { relation }.into());
        }
        None => {}
    }
    Ok(())
}

/// Transactional ACID manager for blob migrations backed by the same `redb`
/// database as [`BlobObjectStore`].
#[derive(Debug)]
pub struct BlobMigrationStore<'a> {
    store: &'a BlobObjectStore,
}

impl<'a> BlobMigrationStore<'a> {
    /// Borrow `store` to execute ACID blob migration state transitions.
    #[must_use]
    pub const fn new(store: &'a BlobObjectStore) -> Self {
        Self { store }
    }

    /// Transition `(none) -> Planned`, validating the signed plan, authorized
    /// residency waiver, source blob integrity, and concurrent-migration guard,
    /// while pinning the source blob atomically.
    pub fn plan_migration(
        &self,
        plan: &BlobMigrationPlan,
        waiver: Option<&ResidencyWaiver>,
        policy_ctx: &BlobMigrationPolicyContext<'_>,
        now_mono_ms: u64,
    ) -> Result<MigrationRecord, BlobMigrationStoreError> {
        validate_plan_and_waiver_policy(plan, waiver, policy_ctx)?;
        let plan_id = plan.plan_id()?;
        let plan_cbor = plan.to_canonical_cbor()?;
        let waiver_cbor = match waiver {
            Some(w) => Some(w.to_canonical_cbor()?),
            None => None,
        };

        let txn = self.store.begin_write()?;
        let record_out = {
            let mut migrations = txn.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
            let existing = migrations
                .get(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?
                .map(|g| g.value().to_vec());
            if let Some(raw) = existing {
                let rec = decode_migration_record(&raw)?;
                ensure_key_matches_plan_id(plan_id.as_bytes(), &rec.plan_id, "blob_migrations_v1")?;
                if rec.state != MigrationState::Planned {
                    return Err(BlobMigrationStoreError::InvalidStateTransition {
                        plan_id,
                        from: rec.state,
                        to: MigrationState::Planned,
                    });
                }
                if rec.plan_cbor != plan_cbor || rec.waiver_cbor != waiver_cbor {
                    return Err(BlobMigrationStoreError::Conflict {
                        plan_id,
                        detail: "existing Planned record differs from supplied plan/waiver"
                            .to_owned(),
                    });
                }
                return hydrate_record(rec);
            }

            let source = BlobObjectStore::get_object_in_txn(&txn, &plan.payload.source_object_id)?
                .ok_or(BlobMigrationStoreError::SourceBlobNotFound(
                    plan.payload.source_object_id,
                ))?;
            if source.blob.logical_id != plan.payload.logical_id
                || source.blob.content_id != plan.payload.source_content_id
                || source.blob.encryption != plan.payload.source_encryption
                || source.blob.residency_scope != plan.payload.source_residency
            {
                return Err(BlobMigrationError::SourceObjectMismatch {
                    detail: "stored source blob does not match migration plan".to_owned(),
                }
                .into());
            }

            let mut active_pins = txn.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
            for entry in active_pins.iter().map_err(storage_err)? {
                let (k, v) = entry.map_err(storage_err)?;
                let pin = decode_active_pin(v.value())?;
                ensure_key_matches_plan_id(k.value(), &pin.plan_id, "blob_migration_pins_v1")?;
                if pin.plan_id != plan_id
                    && pin.source_blob_id == source.id
                    && matches!(pin.state, MigrationState::Planned | MigrationState::Staged)
                {
                    return Err(BlobMigrationStoreError::ConcurrentMigrationActive {
                        source_blob_id: source.id,
                        active_plan_id: pin.plan_id,
                    });
                }
            }

            let persisted = PersistedMigrationRecord {
                plan_id,
                state: MigrationState::Planned,
                plan_cbor,
                waiver_cbor,
                source_blob_id: source.id,
                source_content_id: source.blob.content_id,
                target_blob_id: None,
                target_content_id: None,
                receipt_cbor: None,
                created_mono_ms: now_mono_ms,
                updated_mono_ms: now_mono_ms,
                abort_reason: None,
            };
            let pin = ActiveMigrationPin {
                plan_id,
                state: MigrationState::Planned,
                source_blob_id: source.id,
                source_content_id: source.blob.content_id,
                target_blob_id: None,
                target_content_id: None,
                updated_mono_ms: now_mono_ms,
            };

            let rec_bytes = encode_migration_record(&persisted)?;
            let pin_bytes = encode_active_pin(&pin)?;
            migrations
                .insert(plan_id.as_bytes().as_slice(), rec_bytes.as_slice())
                .map_err(storage_err)?;
            active_pins
                .insert(plan_id.as_bytes().as_slice(), pin_bytes.as_slice())
                .map_err(storage_err)?;
            drop(active_pins);
            drop(migrations);

            BlobObjectStore::pin_content_in_txn(
                &txn,
                &source.blob.content_id,
                &source_pin_reason(&plan_id),
            )?;
            persisted
        };
        txn.commit().map_err(storage_err)?;
        hydrate_record(record_out)
    }

    /// Transition `Planned -> Staged`, performing AEAD re-encryption, target
    /// envelope signing, lineage verification, and receipt signing BEFORE
    /// opening the write transaction so any crypto/policy failure leaves the
    /// database untouched.
    pub fn stage_migration(
        &self,
        plan_id: &MigrationPlanId,
        policy_ctx: &BlobMigrationPolicyContext<'_>,
        keys: &BlobMigrationKeyPair<'_>,
        executor: &BlobMigrationExecutor<'_>,
        now_mono_ms: u64,
    ) -> Result<MigrationRecord, BlobMigrationStoreError> {
        let existing = self
            .get_migration(plan_id)?
            .ok_or(BlobMigrationStoreError::MigrationNotFound(*plan_id))?;
        if !matches!(
            existing.state,
            MigrationState::Planned | MigrationState::Staged
        ) {
            return Err(BlobMigrationStoreError::InvalidStateTransition {
                plan_id: *plan_id,
                from: existing.state,
                to: MigrationState::Staged,
            });
        }

        let source = self.store.get_object(&existing.source_blob_id)?.ok_or(
            BlobMigrationStoreError::SourceBlobNotFound(existing.source_blob_id),
        )?;
        let source_payload = self
            .store
            .get_verified_bytes(&existing.source_content_id)?
            .ok_or(BlobMigrationStoreError::SourcePayloadNotFound(
                existing.source_content_id,
            ))?;

        let outcome = execute_blob_migration(
            &existing.plan,
            existing.waiver.as_ref(),
            policy_ctx,
            &source,
            &source_payload,
            keys,
            executor,
        )?;

        let target_envelope_cbor = outcome
            .target_object
            .envelope
            .canonical_bytes()
            .map_err(BlobMigrationError::Envelope)?;
        let succeeds_edge_cbor = outcome
            .succeeds_edge
            .to_cbor_bytes()
            .map_err(BlobMigrationError::Blob)?;
        let receipt_cbor = outcome.receipt.to_canonical_cbor()?;

        let staged_artifact = StagedMigrationArtifact {
            plan_id: *plan_id,
            target_envelope_cbor,
            target_payload_bytes: outcome.target_payload_bytes,
            succeeds_edge_cbor,
            receipt_cbor,
            staged_mono_ms: now_mono_ms,
        };

        let txn = self.store.begin_write()?;
        let updated_persisted = {
            let mut migrations = txn.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
            let raw = migrations
                .get(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?
                .map(|g| g.value().to_vec())
                .ok_or(BlobMigrationStoreError::MigrationNotFound(*plan_id))?;
            let mut rec = decode_migration_record(&raw)?;
            ensure_key_matches_plan_id(plan_id.as_bytes(), &rec.plan_id, "blob_migrations_v1")?;

            let mut staged_tbl = txn.open_table(BLOB_MIGRATION_STAGED).map_err(storage_err)?;
            if rec.state == MigrationState::Staged {
                let stored_raw = staged_tbl
                    .get(plan_id.as_bytes().as_slice())
                    .map_err(storage_err)?
                    .map(|g| g.value().to_vec())
                    .ok_or_else(|| BlobMigrationStoreError::CorruptRecord {
                        detail: "Staged record missing staged artifact".to_owned(),
                    })?;
                let stored = decode_staged_artifact(&stored_raw)?;
                ensure_key_matches_plan_id(
                    plan_id.as_bytes(),
                    &stored.plan_id,
                    "blob_migration_staged_v1",
                )?;
                if stored.target_envelope_cbor == staged_artifact.target_envelope_cbor
                    && stored.target_payload_bytes == staged_artifact.target_payload_bytes
                    && stored.succeeds_edge_cbor == staged_artifact.succeeds_edge_cbor
                    && stored.receipt_cbor == staged_artifact.receipt_cbor
                {
                    return hydrate_record(rec);
                }
                return Err(BlobMigrationStoreError::Conflict {
                    plan_id: *plan_id,
                    detail: "staged artifact does not match recomputed target".to_owned(),
                });
            }
            if rec.state != MigrationState::Planned {
                return Err(BlobMigrationStoreError::InvalidStateTransition {
                    plan_id: *plan_id,
                    from: rec.state,
                    to: MigrationState::Staged,
                });
            }

            rec.state = MigrationState::Staged;
            rec.target_blob_id = Some(outcome.target_object.id);
            rec.target_content_id = Some(outcome.target_object.blob.content_id);
            rec.updated_mono_ms = now_mono_ms;

            let pin = ActiveMigrationPin {
                plan_id: *plan_id,
                state: MigrationState::Staged,
                source_blob_id: rec.source_blob_id,
                source_content_id: rec.source_content_id,
                target_blob_id: rec.target_blob_id,
                target_content_id: rec.target_content_id,
                updated_mono_ms: now_mono_ms,
            };

            let staged_bytes = encode_staged_artifact(&staged_artifact)?;
            let rec_bytes = encode_migration_record(&rec)?;
            let pin_bytes = encode_active_pin(&pin)?;

            staged_tbl
                .insert(plan_id.as_bytes().as_slice(), staged_bytes.as_slice())
                .map_err(storage_err)?;
            migrations
                .insert(plan_id.as_bytes().as_slice(), rec_bytes.as_slice())
                .map_err(storage_err)?;
            let mut active_pins = txn.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
            active_pins
                .insert(plan_id.as_bytes().as_slice(), pin_bytes.as_slice())
                .map_err(storage_err)?;
            drop(active_pins);
            drop(staged_tbl);
            drop(migrations);

            BlobObjectStore::pin_content_in_txn(
                &txn,
                &outcome.target_object.blob.content_id,
                &target_pin_reason(plan_id),
            )?;
            rec
        };
        txn.commit().map_err(storage_err)?;
        hydrate_record(updated_persisted)
    }

    /// Atomically commit `Staged -> Committed` in ONE `redb::WriteTransaction`,
    /// publishing `(target object + secondary indexes + target payload +
    /// id/succeeds edge + Committed record + receipt + active pins - staged)`.
    ///
    /// Re-invoking on an already-`Committed` plan returns the exact persisted
    /// [`BlobMigrationReceipt`] with zero writes and zero duplicate edges.
    pub fn commit_migration(
        &self,
        plan_id: &MigrationPlanId,
        policy_ctx: &BlobMigrationPolicyContext<'_>,
        now_mono_ms: u64,
    ) -> Result<BlobMigrationReceipt, BlobMigrationStoreError> {
        let txn = self.store.begin_write()?;
        let receipt_out = {
            let migrations = txn.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
            let raw = migrations
                .get(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?
                .map(|g| g.value().to_vec())
                .ok_or(BlobMigrationStoreError::MigrationNotFound(*plan_id))?;
            let mut rec = decode_migration_record(&raw)?;
            ensure_key_matches_plan_id(plan_id.as_bytes(), &rec.plan_id, "blob_migrations_v1")?;

            if rec.state == MigrationState::Committed {
                let receipt_bytes = rec.receipt_cbor.as_ref().ok_or_else(|| {
                    BlobMigrationStoreError::CorruptRecord {
                        detail: "Committed record missing receipt_cbor".to_owned(),
                    }
                })?;
                let receipt = BlobMigrationReceipt::decode_and_verify(receipt_bytes)?;
                ensure_key_matches_plan_id(
                    plan_id.as_bytes(),
                    &receipt.payload.plan_id,
                    "blob_migrations_v1.receipt",
                )?;
                return Ok(receipt);
            }
            if rec.state != MigrationState::Staged {
                return Err(BlobMigrationStoreError::InvalidStateTransition {
                    plan_id: *plan_id,
                    from: rec.state,
                    to: MigrationState::Committed,
                });
            }

            let staged_tbl = txn.open_table(BLOB_MIGRATION_STAGED).map_err(storage_err)?;
            let staged_raw = staged_tbl
                .get(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?
                .map(|g| g.value().to_vec())
                .ok_or_else(|| BlobMigrationStoreError::CorruptRecord {
                    detail: "Staged record missing staged artifact".to_owned(),
                })?;
            let staged = decode_staged_artifact(&staged_raw)?;
            if staged.plan_id != *plan_id {
                return Err(BlobMigrationStoreError::CorruptRecord {
                    detail: "staged artifact plan_id mismatch".to_owned(),
                });
            }
            drop(staged_tbl);
            drop(migrations);

            // Re-verify all cryptographic bindings inside the commit boundary.
            let plan = BlobMigrationPlan::decode_and_verify(&rec.plan_cbor)?;
            let waiver = match rec.waiver_cbor {
                Some(ref bytes) => Some(ResidencyWaiver::decode_and_verify(bytes)?),
                None => None,
            };
            let source = BlobObjectStore::get_object_in_txn(&txn, &rec.source_blob_id)?.ok_or(
                BlobMigrationStoreError::SourceBlobNotFound(rec.source_blob_id),
            )?;
            let target_env = Envelope::decode(&staged.target_envelope_cbor)
                .map_err(BlobMigrationError::Envelope)?;
            let target = open_blob_object(target_env, &ProfileDispatch::default())
                .map_err(BlobMigrationError::Blob)?;
            if rec.target_blob_id != Some(target.id)
                || rec.target_content_id != Some(target.blob.content_id)
            {
                return Err(BlobMigrationStoreError::CorruptRecord {
                    detail: "staged target ID/content_id does not match migration record"
                        .to_owned(),
                });
            }
            target
                .blob
                .verify_bytes(&staged.target_payload_bytes)
                .map_err(BlobMigrationError::Blob)?;

            let edge = BlobLineageEdge::from_cbor_bytes(&staged.succeeds_edge_cbor)
                .map_err(BlobMigrationError::Blob)?;
            if edge.kind != BlobLineageKind::Succeeds
                || edge.from != source.id
                || edge.to != target.id
            {
                return Err(BlobMigrationStoreError::CorruptRecord {
                    detail: "staged succeeds edge does not link source -> target".to_owned(),
                });
            }
            let receipt = BlobMigrationReceipt::decode_and_verify(&staged.receipt_cbor)?;
            verify_blob_migration(
                &plan,
                waiver.as_ref(),
                policy_ctx,
                &source,
                &target,
                &edge,
                &receipt,
            )?;

            // Single-transaction atomic publication of all 6 state updates:
            let _ =
                BlobObjectStore::put_object_in_txn(&txn, &target, &staged.target_envelope_cbor)?;
            let _ = BlobObjectStore::put_payload_in_txn(
                &txn,
                &target.blob.content_id,
                &staged.target_payload_bytes,
            )?;
            BlobObjectStore::add_lineage_in_txn(&txn, edge)?;
            BlobObjectStore::pin_content_in_txn(
                &txn,
                &source.blob.content_id,
                &source_pin_reason(plan_id),
            )?;
            BlobObjectStore::pin_content_in_txn(
                &txn,
                &target.blob.content_id,
                &target_pin_reason(plan_id),
            )?;

            rec.state = MigrationState::Committed;
            rec.receipt_cbor = Some(staged.receipt_cbor);
            rec.updated_mono_ms = now_mono_ms;

            let pin = ActiveMigrationPin {
                plan_id: *plan_id,
                state: MigrationState::Committed,
                source_blob_id: source.id,
                source_content_id: source.blob.content_id,
                target_blob_id: Some(target.id),
                target_content_id: Some(target.blob.content_id),
                updated_mono_ms: now_mono_ms,
            };

            let rec_bytes = encode_migration_record(&rec)?;
            let pin_bytes = encode_active_pin(&pin)?;

            let mut migrations = txn.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
            migrations
                .insert(plan_id.as_bytes().as_slice(), rec_bytes.as_slice())
                .map_err(storage_err)?;
            let mut active_pins = txn.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
            active_pins
                .insert(plan_id.as_bytes().as_slice(), pin_bytes.as_slice())
                .map_err(storage_err)?;
            let mut staged_tbl = txn.open_table(BLOB_MIGRATION_STAGED).map_err(storage_err)?;
            let _ = staged_tbl
                .remove(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?;

            receipt
        };
        txn.commit().map_err(storage_err)?;
        Ok(receipt_out)
    }

    /// Release active migration pins (`Committed -> SourceUnpinned`), keeping
    /// the committed [`BlobMigrationReceipt`] durably stored for idempotent replay.
    pub fn unpin_source(
        &self,
        plan_id: &MigrationPlanId,
        now_mono_ms: u64,
    ) -> Result<UnpinSourceOutcome, BlobMigrationStoreError> {
        let txn = self.store.begin_write()?;
        let outcome = {
            let mut migrations = txn.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
            let raw = migrations
                .get(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?
                .map(|g| g.value().to_vec())
                .ok_or(BlobMigrationStoreError::MigrationNotFound(*plan_id))?;
            let mut rec = decode_migration_record(&raw)?;
            ensure_key_matches_plan_id(plan_id.as_bytes(), &rec.plan_id, "blob_migrations_v1")?;

            if rec.state == MigrationState::SourceUnpinned {
                return Ok(UnpinSourceOutcome::AlreadyUnpinned);
            }
            if rec.state != MigrationState::Committed {
                return Err(BlobMigrationStoreError::InvalidStateTransition {
                    plan_id: *plan_id,
                    from: rec.state,
                    to: MigrationState::SourceUnpinned,
                });
            }

            let mut active_pins = txn.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
            let _ = active_pins
                .remove(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?;
            drop(active_pins);

            rec.state = MigrationState::SourceUnpinned;
            rec.updated_mono_ms = now_mono_ms;
            let rec_bytes = encode_migration_record(&rec)?;
            migrations
                .insert(plan_id.as_bytes().as_slice(), rec_bytes.as_slice())
                .map_err(storage_err)?;
            drop(migrations);

            let _ = BlobObjectStore::unpin_content_in_txn(
                &txn,
                &rec.source_content_id,
                &source_pin_reason(plan_id),
            )?;
            if let Some(tcid) = rec.target_content_id {
                let _ = BlobObjectStore::unpin_content_in_txn(
                    &txn,
                    &tcid,
                    &target_pin_reason(plan_id),
                )?;
            }
            UnpinSourceOutcome::Unpinned
        };
        txn.commit().map_err(storage_err)?;
        Ok(outcome)
    }

    /// Abort a `Planned` or `Staged` migration, clearing staged artifacts and
    /// migration pins while preserving source metadata, ciphertext, and all
    /// non-migration pins 100% intact.
    pub fn abort_migration(
        &self,
        plan_id: &MigrationPlanId,
        reason: &str,
        now_mono_ms: u64,
    ) -> Result<MigrationRecord, BlobMigrationStoreError> {
        if reason.trim().is_empty()
            || reason.len() > MAX_ABORT_REASON_BYTES
            || reason.bytes().any(|b| b < 0x20 || b == 0x7f)
        {
            return Err(BlobMigrationStoreError::InvalidAbortReason);
        }

        let txn = self.store.begin_write()?;
        let updated = {
            let mut migrations = txn.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
            let raw = migrations
                .get(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?
                .map(|g| g.value().to_vec())
                .ok_or(BlobMigrationStoreError::MigrationNotFound(*plan_id))?;
            let mut rec = decode_migration_record(&raw)?;
            ensure_key_matches_plan_id(plan_id.as_bytes(), &rec.plan_id, "blob_migrations_v1")?;

            if !matches!(rec.state, MigrationState::Planned | MigrationState::Staged) {
                return Err(BlobMigrationStoreError::InvalidStateTransition {
                    plan_id: *plan_id,
                    from: rec.state,
                    to: MigrationState::Aborted,
                });
            }

            let prev_target_cid = rec.target_content_id;
            let mut staged_tbl = txn.open_table(BLOB_MIGRATION_STAGED).map_err(storage_err)?;
            let _ = staged_tbl
                .remove(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?;
            drop(staged_tbl);

            let mut active_pins = txn.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
            let _ = active_pins
                .remove(plan_id.as_bytes().as_slice())
                .map_err(storage_err)?;
            drop(active_pins);

            rec.state = MigrationState::Aborted;
            rec.target_blob_id = None;
            rec.target_content_id = None;
            rec.abort_reason = Some(reason.to_owned());
            rec.updated_mono_ms = now_mono_ms;
            let rec_bytes = encode_migration_record(&rec)?;
            migrations
                .insert(plan_id.as_bytes().as_slice(), rec_bytes.as_slice())
                .map_err(storage_err)?;
            drop(migrations);

            let _ = BlobObjectStore::unpin_content_in_txn(
                &txn,
                &rec.source_content_id,
                &source_pin_reason(plan_id),
            )?;
            if let Some(tcid) = prev_target_cid {
                let _ = BlobObjectStore::unpin_content_in_txn(
                    &txn,
                    &tcid,
                    &target_pin_reason(plan_id),
                )?;
            }
            rec
        };
        txn.commit().map_err(storage_err)?;
        hydrate_record(updated)
    }

    /// Idempotent crash-recoverable orchestrator driving a migration to
    /// `Committed`:
    ///
    /// - `Committed | SourceUnpinned`: returns the exact persisted
    ///   [`BlobMigrationReceipt`] with zero writes and zero duplicate edges.
    /// - `Planned`: resumes `stage_migration` -> `commit_migration`.
    /// - `Staged`: resumes `commit_migration`.
    /// - `Aborted`: fails closed with [`BlobMigrationStoreError::InvalidStateTransition`].
    /// - `(none)`: pre-validates plan, waiver, source payload, and AEAD crypto
    ///   before writing, then executes `plan -> stage -> commit`.
    pub fn execute_migration(
        &self,
        plan: &BlobMigrationPlan,
        waiver: Option<&ResidencyWaiver>,
        policy_ctx: &BlobMigrationPolicyContext<'_>,
        keys: &BlobMigrationKeyPair<'_>,
        executor: &BlobMigrationExecutor<'_>,
        now_mono_ms: u64,
    ) -> Result<BlobMigrationReceipt, BlobMigrationStoreError> {
        let _ = plan.verify()?;
        if let Some(w) = waiver {
            w.verify()?;
        }
        let plan_id = plan.plan_id()?;
        let plan_cbor = plan.to_canonical_cbor()?;
        let waiver_cbor = match waiver {
            Some(w) => Some(w.to_canonical_cbor()?),
            None => None,
        };

        if let Some(existing) = self.get_migration(&plan_id)? {
            let existing_waiver_cbor = match existing.waiver {
                Some(ref w) => Some(w.to_canonical_cbor()?),
                None => None,
            };
            if existing.plan.to_canonical_cbor()? != plan_cbor
                || existing_waiver_cbor != waiver_cbor
            {
                return Err(BlobMigrationStoreError::Conflict {
                    plan_id,
                    detail: "stored plan or waiver does not match supplied inputs".to_owned(),
                });
            }
            return match existing.state {
                MigrationState::Committed | MigrationState::SourceUnpinned => existing
                    .receipt
                    .ok_or_else(|| BlobMigrationStoreError::CorruptRecord {
                        detail: "committed migration missing receipt".to_owned(),
                    }),
                MigrationState::Aborted => Err(BlobMigrationStoreError::InvalidStateTransition {
                    plan_id,
                    from: MigrationState::Aborted,
                    to: MigrationState::Committed,
                }),
                MigrationState::Staged => self.commit_migration(&plan_id, policy_ctx, now_mono_ms),
                MigrationState::Planned => {
                    let _ =
                        self.stage_migration(&plan_id, policy_ctx, keys, executor, now_mono_ms)?;
                    self.commit_migration(&plan_id, policy_ctx, now_mono_ms)
                }
            };
        }

        // Pre-validate crypto, waiver, and source payload BEFORE creating any
        // durable `Planned` row so mid-migration validation failures never
        // leave behind dangling pins or partial migration rows.
        validate_plan_and_waiver_policy(plan, waiver, policy_ctx)?;
        let source = self
            .store
            .get_object(&plan.payload.source_object_id)?
            .ok_or(BlobMigrationStoreError::SourceBlobNotFound(
                plan.payload.source_object_id,
            ))?;
        let source_payload = self
            .store
            .get_verified_bytes(&plan.payload.source_content_id)?
            .ok_or(BlobMigrationStoreError::SourcePayloadNotFound(
                plan.payload.source_content_id,
            ))?;
        let _ = execute_blob_migration(
            plan,
            waiver,
            policy_ctx,
            &source,
            &source_payload,
            keys,
            executor,
        )?;

        let _ = self.plan_migration(plan, waiver, policy_ctx, now_mono_ms)?;
        let _ = self.stage_migration(&plan_id, policy_ctx, keys, executor, now_mono_ms)?;
        self.commit_migration(&plan_id, policy_ctx, now_mono_ms)
    }

    /// Retrieve a verified [`MigrationRecord`] by [`MigrationPlanId`].
    pub fn get_migration(
        &self,
        plan_id: &MigrationPlanId,
    ) -> Result<Option<MigrationRecord>, BlobMigrationStoreError> {
        let read = self.store.begin_read()?;
        let table = read.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
        let Some(guard) = table
            .get(plan_id.as_bytes().as_slice())
            .map_err(storage_err)?
        else {
            return Ok(None);
        };
        let persisted = decode_migration_record(guard.value())?;
        ensure_key_matches_plan_id(plan_id.as_bytes(), &persisted.plan_id, "blob_migrations_v1")?;
        Ok(Some(hydrate_record(persisted)?))
    }

    /// Retrieve the committed [`BlobMigrationReceipt`] for `plan_id`, if committed.
    pub fn get_receipt(
        &self,
        plan_id: &MigrationPlanId,
    ) -> Result<Option<BlobMigrationReceipt>, BlobMigrationStoreError> {
        Ok(self.get_migration(plan_id)?.and_then(|r| r.receipt))
    }

    /// List all durable migration records in canonical `plan_id` order.
    pub fn list_migrations(&self) -> Result<Vec<MigrationRecord>, BlobMigrationStoreError> {
        let read = self.store.begin_read()?;
        let table = read.open_table(BLOB_MIGRATIONS).map_err(storage_err)?;
        let mut out = Vec::new();
        for entry in table.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let persisted = decode_migration_record(v.value())?;
            ensure_key_matches_plan_id(k.value(), &persisted.plan_id, "blob_migrations_v1")?;
            out.push(hydrate_record(persisted)?);
        }
        Ok(out)
    }

    /// List all currently active migration pins (`Planned | Staged | Committed`).
    pub fn active_migration_pins(
        &self,
    ) -> Result<Vec<ActiveMigrationPin>, BlobMigrationStoreError> {
        let read = self.store.begin_read()?;
        let table = read.open_table(BLOB_MIGRATION_PINS).map_err(storage_err)?;
        let mut out = Vec::new();
        for entry in table.iter().map_err(storage_err)? {
            let (k, v) = entry.map_err(storage_err)?;
            let pin = decode_active_pin(v.value())?;
            ensure_key_matches_plan_id(k.value(), &pin.plan_id, "blob_migration_pins_v1")?;
            out.push(pin);
        }
        Ok(out)
    }

    /// Return `true` iff any active migration currently pins `id` as source or target.
    pub fn is_blob_pinned_by_migration(
        &self,
        id: &EnvelopeId,
    ) -> Result<bool, BlobMigrationStoreError> {
        Ok(self
            .active_migration_pins()?
            .iter()
            .any(|p| p.source_blob_id == *id || p.target_blob_id == Some(*id)))
    }

    /// Return `true` iff any active migration currently pins `cid` as source or target payload.
    pub fn is_content_pinned_by_migration(
        &self,
        cid: &ContentId,
    ) -> Result<bool, BlobMigrationStoreError> {
        Ok(self
            .active_migration_pins()?
            .iter()
            .any(|p| p.source_content_id == *cid || p.target_content_id == Some(*cid)))
    }

    /// Synchronize a [`PartitionGcBarrier`] with the durable state of `plan_id`:
    ///
    /// - `Planned`: pins source under `ActiveMigration` & `LineageSuccessorPending`.
    /// - `Staged`: pins both source & target under `ActiveMigration` & `LineageSuccessorPending`.
    /// - `Committed`: adds live reference on target while keeping migration &
    ///   pending-lineage pins on both source and target until `SourceUnpinned`.
    /// - `SourceUnpinned`: releases migration & pending-lineage pins, optionally
    ///   removes `source_ref_to_release` from source, and tombstones source at
    ///   `(now_mono_ms, migration_epoch)` if no live references remain.
    /// - `Aborted`: releases migration & pending-lineage pins while keeping
    ///   source live and untouched.
    pub fn sync_barrier_for_migration(
        &self,
        plan_id: &MigrationPlanId,
        barrier: &mut PartitionGcBarrier,
        migration_epoch: u64,
        source_ref_to_release: Option<&str>,
        now_mono_ms: u64,
    ) -> Result<(), BlobMigrationStoreError> {
        let rec = self
            .get_migration(plan_id)?
            .ok_or(BlobMigrationStoreError::MigrationNotFound(*plan_id))?;
        let mig_id = format!("migration:{}", plan_id.to_hex());
        let src_id = BlobObjectId::from_envelope_id(rec.source_blob_id)?;
        let dst_id = rec
            .target_blob_id
            .map(BlobObjectId::from_envelope_id)
            .transpose()?;

        match rec.state {
            MigrationState::Planned => {
                barrier.pin_active_migration(&mig_id, src_id, None, migration_epoch)?;
                barrier.pin_pending_lineage(&mig_id, src_id, None, migration_epoch)?;
            }
            MigrationState::Staged => {
                barrier.pin_active_migration(&mig_id, src_id, dst_id, migration_epoch)?;
                barrier.pin_pending_lineage(&mig_id, src_id, dst_id, migration_epoch)?;
            }
            MigrationState::Committed => {
                if let Some(tid) = dst_id {
                    barrier.add_live_reference(tid, format!("migration-head:{mig_id}"))?;
                }
                barrier.pin_active_migration(&mig_id, src_id, dst_id, migration_epoch)?;
                barrier.pin_pending_lineage(&mig_id, src_id, dst_id, migration_epoch)?;
            }
            MigrationState::SourceUnpinned => {
                let _ = barrier.release_active_migration(&mig_id);
                let _ = barrier.clear_pending_lineage(&mig_id);
                if let Some(label) = source_ref_to_release {
                    let _ = barrier.remove_live_reference(src_id, label);
                }
                if !barrier.has_live_reference(&src_id) {
                    barrier.tombstone_blob(src_id, now_mono_ms, migration_epoch)?;
                }
            }
            MigrationState::Aborted => {
                let _ = barrier.release_active_migration(&mig_id);
                let _ = barrier.clear_pending_lineage(&mig_id);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use id_core::id_shape::HashProfile;
    use proptest::prelude::*;
    use tempfile::tempdir;

    fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
        prop::array::uniform32(any::<u8>())
    }

    fn arb_active_state() -> impl Strategy<Value = MigrationState> {
        prop_oneof![
            Just(MigrationState::Planned),
            Just(MigrationState::Staged),
            Just(MigrationState::Committed),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        #[test]
        fn decode_active_migration_pin_for_gc_roundtrip_and_key_tamper(
            plan_bytes in arb_bytes32(),
            other_key in prop::collection::vec(any::<u8>(), 0..=40),
            state in arb_active_state(),
            src_blob in arb_bytes32(),
            src_cid in arb_bytes32(),
            tgt_blob in arb_bytes32(),
            tgt_cid in arb_bytes32(),
            updated_mono_ms in any::<u64>(),
        ) {
            let plan_id = MigrationPlanId::new(plan_bytes);
            let has_target = !matches!(state, MigrationState::Planned);
            let pin = ActiveMigrationPin {
                plan_id,
                state,
                source_blob_id: EnvelopeId::from_content_id(ContentId::new(
                    HashProfile::RawBlake3_256,
                    src_blob,
                )),
                source_content_id: ContentId::new(HashProfile::RawBlake3_256, src_cid),
                target_blob_id: has_target.then(|| {
                    EnvelopeId::from_content_id(ContentId::new(
                        HashProfile::RawBlake3_256,
                        tgt_blob,
                    ))
                }),
                target_content_id: has_target
                    .then(|| ContentId::new(HashProfile::RawBlake3_256, tgt_cid)),
                updated_mono_ms,
            };

            let encoded = encode_active_pin(&pin).unwrap();
            let decoded =
                decode_active_migration_pin_for_gc(plan_id.as_bytes().as_slice(), &encoded)
                    .unwrap();
            prop_assert_eq!(decoded, pin);

            if other_key.as_slice() != plan_id.as_bytes().as_slice() {
                let err = decode_active_migration_pin_for_gc(&other_key, &encoded).unwrap_err();
                prop_assert!(matches!(err, BlobObjectStoreError::CorruptMigrationState(_)));
            }
        }

        #[test]
        fn ensure_key_matches_plan_id_enforces_exact_byte_equality(
            plan_bytes in arb_bytes32(),
            key in prop::collection::vec(any::<u8>(), 0..=48),
        ) {
            let plan_id = MigrationPlanId::new(plan_bytes);
            let res = ensure_key_matches_plan_id(&key, &plan_id, "blob_migrations_v1");
            if key.as_slice() == plan_id.as_bytes().as_slice() {
                prop_assert!(res.is_ok());
            } else {
                prop_assert!(matches!(res, Err(BlobMigrationStoreError::CorruptRecord { .. })), "expected CorruptRecord");
            }
        }

        #[test]
        fn empty_store_queries_are_consistent_for_arbitrary_ids(
            plan_bytes in arb_bytes32(),
            blob_bytes in arb_bytes32(),
            cid_bytes in arb_bytes32(),
        ) {
            let dir = tempdir().unwrap();
            let blob_store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
            let mig = BlobMigrationStore::new(&blob_store);

            let plan_id = MigrationPlanId::new(plan_bytes);
            let blob_id = EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                blob_bytes,
            ));
            let content_id = ContentId::new(HashProfile::RawBlake3_256, cid_bytes);

            prop_assert_eq!(mig.get_migration(&plan_id).unwrap(), None);
            prop_assert_eq!(mig.get_receipt(&plan_id).unwrap(), None);
            prop_assert!(mig.list_migrations().unwrap().is_empty());
            prop_assert!(mig.active_migration_pins().unwrap().is_empty());
            prop_assert!(!mig.is_blob_pinned_by_migration(&blob_id).unwrap());
            prop_assert!(!mig.is_content_pinned_by_migration(&content_id).unwrap());
        }
    }
}
