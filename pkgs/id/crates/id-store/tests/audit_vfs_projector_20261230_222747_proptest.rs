//! Property-based audit tests for [`id_store::vfs_projector`]
//! (`Refs #18489`, `Refs #14179`, `Refs #22863`, `Refs #4405`).
//!
//! Strictly additive integration tests covering `vfs_projector` constants,
//! `SignalKind` and `AuditProblem` tokens, `ReferenceSignal` outbox keys and
//! canonical JSON, `MaterializedRows` diff application and atomicity,
//! `ScopeState` initialization/outbox acknowledgment/empty seal, `MemoryStore`
//! compare-and-swap semantics, `FoldRecord::decode` fuzzing, and `audit`
//! traceability findings.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_store::location_index::{AccessClass, LocationIndex, LocationState};
use id_store::vfs_manifest::EpochKey;
use id_store::vfs_projector::{
    AuditProblem, FoldRecord, MAX_CHUNK, MAX_RETRIES, MaterializedRows, MemoryStore, ProjectError,
    REFERENCE_FORMAT, ReferenceSignal, RowChange, RunError, ScopeState, ScopeStore, SealError,
    SignalKind, StoreError, audit, seal_scope,
};
use id_store::vfs_rows::{PresentationTable, VfsRow};
use proptest::prelude::*;
use serde_json::Value;

fn label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,20}"
}

fn epoch_key_strategy() -> impl Strategy<Value = EpochKey> {
    prop_oneof![
        any::<u64>().prop_map(EpochKey::snapshot),
        (any::<u64>(), any::<u64>()).prop_map(|(basis, seq)| EpochKey::tombstone(basis, seq)),
    ]
}

fn signal_kind_strategy() -> impl Strategy<Value = SignalKind> {
    prop_oneof![Just(SignalKind::Assert), Just(SignalKind::Release)]
}

fn access_class_strategy() -> impl Strategy<Value = AccessClass> {
    prop_oneof![
        Just(AccessClass::Public),
        Just(AccessClass::Scope),
        Just(AccessClass::StoredUnverified),
    ]
}

fn location_state_strategy() -> impl Strategy<Value = LocationState> {
    prop_oneof![
        Just(LocationState::Fresh),
        Just(LocationState::Stale),
        Just(LocationState::Deleted),
        Just(LocationState::Unverified),
    ]
}

fn reference_signal_strategy() -> impl Strategy<Value = ReferenceSignal> {
    (
        label_strategy(),
        label_strategy(),
        epoch_key_strategy(),
        label_strategy(),
        label_strategy(),
        signal_kind_strategy(),
        label_strategy(),
    )
        .prop_map(
            |(namespace, tenant_scope, epoch, locator, content_id, kind, cause)| ReferenceSignal {
                namespace,
                tenant_scope,
                epoch,
                locator: format!("r2://{locator}"),
                content_id: format!("cid-{content_id}"),
                kind,
                cause: format!("env-{cause}"),
            },
        )
}

fn vfs_row_strategy() -> impl Strategy<Value = VfsRow> {
    (
        label_strategy(),
        label_strategy(),
        label_strategy(),
        label_strategy(),
        any::<u64>(),
        access_class_strategy(),
        location_state_strategy(),
        label_strategy(),
        label_strategy(),
        any::<u64>(),
        prop::option::of(label_strategy()),
    )
        .prop_map(
            |(
                namespace,
                tenant_scope,
                content_id,
                locator,
                observed_at,
                access_class,
                state,
                signer,
                sidecar_ref,
                asserted_generation,
                tombstone_ref,
            )| VfsRow {
                namespace,
                tenant_scope,
                content_id: format!("cid-{content_id}"),
                locator: format!("r2://{locator}"),
                locator_type: String::from("r2"),
                display_path: Some(format!("/{locator}")),
                filename: Some(locator),
                host: String::from("r2"),
                produced_by: None,
                archive_member: None,
                observed_at,
                access_class,
                state,
                occurrence_ref: None,
                source_version_ref: None,
                signer,
                metadata_artifact_id: None,
                sidecar_ref: format!("snap-{sidecar_ref}"),
                asserted_generation,
                tombstone_ref: tombstone_ref.map(|t| format!("tomb-{t}")),
            },
        )
}

#[test]
fn constants_and_tokens_are_stable_and_distinct() {
    assert_eq!(REFERENCE_FORMAT, "atlas.vfs-reference/v1");
    assert_eq!(MAX_CHUNK, 1_000);
    assert_eq!(MAX_RETRIES, 8);

    assert_eq!(SignalKind::Assert.token(), "assert");
    assert_eq!(SignalKind::Release.token(), "release");

    let problems = [
        AuditProblem::SidecarNotFolded,
        AuditProblem::SidecarLacksAssertion,
        AuditProblem::SidecarSuperseded,
        AuditProblem::LiveRowTombstoned,
        AuditProblem::TombstoneRefMissing,
        AuditProblem::TombstoneNotFolded,
        AuditProblem::TombstoneTargetMismatch,
        AuditProblem::TombstoneKindMismatch,
        AuditProblem::TombstoneBeforeAssertion,
        AuditProblem::TombstoneSuperseded,
    ];
    let tokens: BTreeSet<&str> = problems.iter().map(|p| p.token()).collect();
    assert_eq!(tokens.len(), problems.len());
    for token in tokens {
        assert!(!token.is_empty());
    }
}

#[test]
fn error_display_messages_are_non_empty() {
    let errors = [
        format!("{}", StoreError::Conflict),
        format!("{}", StoreError::Unavailable),
        format!("{}", RunError::Contended),
        format!("{}", RunError::Store(StoreError::Unavailable)),
        format!(
            "{}",
            ProjectError::BehindCursor {
                order: EpochKey::snapshot(1),
            }
        ),
        format!(
            "{}",
            SealError::Divergence {
                key: String::from("vfs-snapshots/test"),
            }
        ),
    ];
    for msg in errors {
        assert!(!msg.is_empty());
    }
}

proptest! {
    #[test]
    fn reference_signal_json_and_canonical_roundtrip(signal in reference_signal_strategy()) {
        let json_val = signal.to_json();
        let canonical = signal.canonical();

        let parsed: Result<Value, _> = serde_json::from_str(&canonical);
        let Ok(roundtrip) = parsed else {
            return Err(TestCaseError::fail("canonical() did not produce valid JSON"));
        };
        prop_assert_eq!(&roundtrip, &json_val);

        let Some(obj) = json_val.as_object() else {
            return Err(TestCaseError::fail("to_json() must be a JSON object"));
        };
        prop_assert_eq!(obj.len(), 8);
        prop_assert_eq!(obj.get("format").and_then(Value::as_str), Some(REFERENCE_FORMAT));
        prop_assert_eq!(obj.get("kind").and_then(Value::as_str), Some(signal.kind.token()));
        prop_assert_eq!(obj.get("namespace").and_then(Value::as_str), Some(signal.namespace.as_str()));
        prop_assert_eq!(obj.get("tenant_scope").and_then(Value::as_str), Some(signal.tenant_scope.as_str()));
        prop_assert_eq!(obj.get("content_id").and_then(Value::as_str), Some(signal.content_id.as_str()));
        prop_assert_eq!(obj.get("locator").and_then(Value::as_str), Some(signal.locator.as_str()));
        prop_assert_eq!(obj.get("cause").and_then(Value::as_str), Some(signal.cause.as_str()));
        let epoch_text = signal.epoch.to_text();
        prop_assert_eq!(
            obj.get("epoch").and_then(Value::as_str),
            Some(epoch_text.as_str())
        );

        let key = signal.outbox_key();
        prop_assert_eq!(key.0, signal.namespace.as_str());
        prop_assert_eq!(key.1, signal.tenant_scope.as_str());
        prop_assert_eq!(key.2, signal.epoch);
        prop_assert_eq!(key.3, signal.locator.as_str());
        prop_assert_eq!(key.4, signal.content_id.as_str());
    }

    #[test]
    fn materialized_rows_insert_update_remove_and_atomicity(
        row_a in vfs_row_strategy(),
        row_b in vfs_row_strategy(),
        new_observed_at in any::<u64>(),
    ) {
        prop_assume!(row_a.primary_key() != row_b.primary_key());

        let mut view = MaterializedRows::new();
        prop_assert!(view.is_empty());
        prop_assert_eq!(view.len(), 0);

        // Insert succeeds once, duplicate insert fails without mutating.
        prop_assert!(view.apply(&[RowChange::Inserted(row_a.clone())]));
        prop_assert_eq!(view.len(), 1);
        let snap_after_insert = view.clone();
        prop_assert!(!view.apply(&[RowChange::Inserted(row_a.clone())]));
        prop_assert_eq!(&view, &snap_after_insert);

        // Atomic failure: valid insert of row_b combined with invalid removal of missing row_b.
        prop_assert!(!view.apply(&[
            RowChange::Inserted(row_b.clone()),
            RowChange::Removed(row_b.clone()),
        ]));
        prop_assert_eq!(&view, &snap_after_insert);

        // Update with matching before succeeds; mismatched before fails.
        let mut updated_a = row_a.clone();
        updated_a.observed_at = new_observed_at;
        let update = RowChange::Updated {
            before: Box::new(row_a.clone()),
            after: Box::new(updated_a.clone()),
        };
        prop_assert!(view.apply(&[update]));
        prop_assert_eq!(view.rows(), vec![updated_a.clone()]);

        if row_a != updated_a {
            let snap_before_bad_remove = view.clone();
            prop_assert!(!view.apply(&[RowChange::Removed(row_a)]));
            prop_assert_eq!(&view, &snap_before_bad_remove);
        }

        // Exact removal returns view to empty.
        prop_assert!(view.apply(&[RowChange::Removed(updated_a)]));
        prop_assert!(view.is_empty());
    }

    #[test]
    fn materialized_rows_from_rows_sorts_by_primary_key(
        rows in prop::collection::vec(vfs_row_strategy(), 0..=16),
    ) {
        let view = MaterializedRows::from_rows(rows);
        let projected = view.rows();
        prop_assert_eq!(projected.len(), view.len());
        for (prev, next) in projected.iter().zip(projected.iter().skip(1)) {
            prop_assert!(prev.primary_key() < next.primary_key());
        }
    }

    #[test]
    fn scope_state_init_acknowledge_and_empty_seal(
        namespace in label_strategy(),
        tenant_scope in label_strategy(),
        signals in prop::collection::vec(reference_signal_strategy(), 0..=12),
        ack_mask in prop::collection::vec(any::<bool>(), 0..=12),
        key_bytes in any::<[u8; 32]>(),
    ) {
        let Ok(index) = LocationIndex::new(&namespace, &tenant_scope) else {
            return Err(TestCaseError::fail("valid labels should construct LocationIndex"));
        };
        let mut state = ScopeState::from_parts(
            index,
            PresentationTable::new(),
            BTreeMap::new(),
            Vec::new(),
            signals.clone(),
            None,
        );
        prop_assert!(state.epoch().is_none());
        prop_assert!(state.rows().is_empty());
        prop_assert!(state.unsealed().is_empty());
        prop_assert!(state.previous().is_none());
        prop_assert!(state.folded().is_empty());

        let delivered: Vec<ReferenceSignal> = signals
            .iter()
            .zip(ack_mask.iter().copied())
            .filter_map(|(sig, keep)| keep.then(|| sig.clone()))
            .collect();

        state.acknowledge(&delivered);
        let after_first_ack = state.outbox().to_vec();
        for remaining in &after_first_ack {
            prop_assert!(
                !delivered
                    .iter()
                    .any(|done| done.outbox_key() == remaining.outbox_key())
            );
        }

        // Acknowledging the same slice again is idempotent.
        state.acknowledge(&delivered);
        prop_assert_eq!(state.outbox(), after_first_ack.as_slice());

        // Sealing with nothing unsealed returns Ok(None) without mutating previous.
        let signing_key = SigningKey::from_bytes(&key_bytes);
        let sealed = state.seal("audit-signer", &signing_key);
        prop_assert_eq!(sealed, Ok(None));
        prop_assert!(state.previous().is_none());
    }

    #[test]
    fn memory_store_cas_and_empty_seal_scope(
        namespace in label_strategy(),
        tenant_scope in label_strategy(),
        key_bytes in any::<[u8; 32]>(),
    ) {
        let Ok(state) = ScopeState::new(&namespace, &tenant_scope) else {
            return Err(TestCaseError::fail("valid scope should construct ScopeState"));
        };
        let mut store = MemoryStore::new();
        let mut bucket: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let signing_key = SigningKey::from_bytes(&key_bytes);

        prop_assert!(store.load().is_none());
        prop_assert_eq!(
            seal_scope(&mut store, &mut bucket, "audit-signer", &signing_key),
            Ok(None)
        );
        prop_assert!(bucket.is_empty());

        // First commit with expected None succeeds; second with None conflicts.
        prop_assert_eq!(store.commit(None, &state), Ok(()));
        prop_assert_eq!(store.load(), Some(state.clone()));
        prop_assert_eq!(store.commit(None, &state), Err(StoreError::Conflict));

        // Commit matching current cursor succeeds; seal_scope on unsealed-empty state is Ok(None).
        let cursor = state.cursor();
        prop_assert_eq!(store.commit(Some(&cursor), &state), Ok(()));
        prop_assert_eq!(
            seal_scope(&mut store, &mut bucket, "audit-signer", &signing_key),
            Ok(None)
        );
        prop_assert!(bucket.is_empty());
    }

    #[test]
    fn audit_against_empty_folded_map_flags_missing_records_and_sorts(
        rows in prop::collection::vec(vfs_row_strategy(), 1..=10),
    ) {
        let folded: BTreeMap<String, FoldRecord> = BTreeMap::new();
        let findings = audit(&rows, &folded);

        // Findings are always sorted.
        for (prev, next) in findings.iter().zip(findings.iter().skip(1)) {
            prop_assert!(prev <= next);
        }

        // Every row must trigger at least SidecarNotFolded.
        let sidecar_missing_count = findings
            .iter()
            .filter(|f| f.problem == AuditProblem::SidecarNotFolded)
            .count();
        prop_assert_eq!(sidecar_missing_count, rows.len());

        // Non-live rows must also trigger TombstoneRefMissing or TombstoneNotFolded.
        let expected_tombstone_missing = rows
            .iter()
            .filter(|r| {
                matches!(r.state, LocationState::Stale | LocationState::Deleted)
                    && r.tombstone_ref.is_none()
            })
            .count();
        let actual_tombstone_missing = findings
            .iter()
            .filter(|f| f.problem == AuditProblem::TombstoneRefMissing)
            .count();
        prop_assert_eq!(actual_tombstone_missing, expected_tombstone_missing);

        let expected_tombstone_unfolded = rows
            .iter()
            .filter(|r| {
                matches!(r.state, LocationState::Stale | LocationState::Deleted)
                    && r.tombstone_ref.is_some()
            })
            .count();
        let actual_tombstone_unfolded = findings
            .iter()
            .filter(|f| f.problem == AuditProblem::TombstoneNotFolded)
            .count();
        prop_assert_eq!(actual_tombstone_unfolded, expected_tombstone_unfolded);
    }

    #[test]
    fn fold_record_decode_never_panics_on_arbitrary_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..=128),
        snapshot in any::<bool>(),
    ) {
        let _decoded = FoldRecord::decode(&bytes, snapshot);
    }
}
