//! Property-based tests for `id_store::graph_journal_maintenance`.
//!
//! Covers `GraphJournalMaintenanceStore` fail-closed behavior on unknown journals,
//! empty-store query invariants, `JournalPinReason` wire parsing, and
//! `JournalRetentionPin` validation and clock-regression fail-closed activity.

use id_core::graph::journal::JournalId;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::graph_journal_maintenance::{
    GraphJournalMaintenanceStore, JournalMaintenanceError, JournalPinReason, JournalRetentionPin,
    MAX_RETENTION_PIN_ID_BYTES,
};
use id_store::graph_journal_store::GraphJournalStore;
use proptest::prelude::*;
use tempfile::TempDir;

fn journal_id_strategy() -> impl Strategy<Value = JournalId> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| {
        JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
    })
}

fn pin_reason_strategy() -> impl Strategy<Value = JournalPinReason> {
    prop_oneof![
        Just(JournalPinReason::ReplicaCursor),
        Just(JournalPinReason::RollbackWindow),
        Just(JournalPinReason::AuditHold),
        Just(JournalPinReason::GcBarrier),
        Just(JournalPinReason::OperatorHold),
    ]
}

fn valid_pin_id_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![b'a'..=b'z', b'0'..=b'9', Just(b'-'), Just(b'_')],
        1..=MAX_RETENTION_PIN_ID_BYTES,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| "pin-0".to_owned()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_pin_reason_wire_roundtrip_and_invalid_rejection(
        reason in pin_reason_strategy(),
        unknown in "[A-Z0-9]{1,24}",
    ) {
        let parsed = match JournalPinReason::parse(reason.as_str()) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("parse failed: {err}"))),
        };
        prop_assert_eq!(parsed, reason);

        let err = JournalPinReason::parse(&unknown);
        prop_assert!(matches!(err, Err(JournalMaintenanceError::CorruptRecord(_))));
    }

    #[test]
    fn prop_pin_clock_regression_always_active_and_expiry_boundary(
        journal_id in journal_id_strategy(),
        pin_id in valid_pin_id_strategy(),
        retain_from_seq in 1_u64..=u64::MAX,
        reason in pin_reason_strategy(),
        created_mono_ms in 1_u64..=(u64::MAX - 10_000),
        ttl in 0_u64..=10_000,
        regressed_delta in 1_u64..=10_000,
    ) {
        let exp = created_mono_ms.saturating_add(ttl);
        let pin = JournalRetentionPin {
            journal_id,
            pin_id,
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(exp),
        };
        prop_assert!(pin.validate().is_ok());

        let regressed_now = created_mono_ms.saturating_sub(regressed_delta);
        if regressed_now < created_mono_ms {
            prop_assert!(pin.is_active_at(regressed_now));
        }
        prop_assert!(!pin.is_active_at(exp));
        if ttl > 0 {
            prop_assert!(pin.is_active_at(created_mono_ms));
            prop_assert!(pin.is_active_at(exp - 1));
        }
    }

    #[test]
    fn prop_pin_retention_rejects_invalid_pins_before_store_lookup(
        journal_id in journal_id_strategy(),
        valid_id in valid_pin_id_strategy(),
        reason in pin_reason_strategy(),
        created_mono_ms in 1_u64..=u64::MAX,
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let store = match GraphJournalStore::open(dir.path().join("journal.redb")) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("GraphJournalStore::open failed: {err}"))),
        };
        let maint = GraphJournalMaintenanceStore::new(&store);

        let zero_seq_pin = JournalRetentionPin {
            journal_id,
            pin_id: valid_id.clone(),
            retain_from_seq: 0,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            maint.pin_retention(zero_seq_pin),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let regressed_exp_pin = JournalRetentionPin {
            journal_id,
            pin_id: valid_id,
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(created_mono_ms - 1),
        };
        prop_assert!(matches!(
            maint.pin_retention(regressed_exp_pin),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));
    }

    #[test]
    fn prop_empty_store_maintenance_queries_and_unknown_journal_fail_closed(
        journal_id in journal_id_strategy(),
        pin_id in valid_pin_id_strategy(),
        reason in pin_reason_strategy(),
        retain_from_seq in 1_u64..=10_000,
    ) {
        let Ok(dir) = TempDir::new() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let store = match GraphJournalStore::open(dir.path().join("journal.redb")) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("GraphJournalStore::open failed: {err}"))),
        };
        let maint = GraphJournalMaintenanceStore::new(&store);

        let valid_pin = JournalRetentionPin {
            journal_id,
            pin_id: pin_id.clone(),
            retain_from_seq,
            reason,
            created_mono_ms: 100,
            expires_at_mono_ms: None,
        };
        prop_assert!(maint.pin_retention(valid_pin).is_err());

        let unpinned = match maint.unpin_retention(&journal_id, &pin_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("unpin_retention failed: {err}"))),
        };
        prop_assert!(!unpinned);

        let handovers = match maint.list_handovers(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_handovers failed: {err}"))),
        };
        prop_assert!(handovers.is_empty());

        let pins = match maint.list_retention_pins(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_retention_pins failed: {err}"))),
        };
        prop_assert!(pins.is_empty());

        let fences = match maint.list_writer_fences(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_writer_fences failed: {err}"))),
        };
        prop_assert!(fences.is_empty());

        let resolutions = match maint.list_fork_resolutions(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_fork_resolutions failed: {err}"))),
        };
        prop_assert!(resolutions.is_empty());

        let archived = match maint.list_archived_fork_entries(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_archived_fork_entries failed: {err}"))),
        };
        prop_assert!(archived.is_empty());

        let tombstone = match maint.get_prune_tombstone(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("get_prune_tombstone failed: {err}"))),
        };
        prop_assert!(tombstone.is_none());
    }
}
