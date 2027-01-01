//! Pass-5 Batch 21 (`224803`) property-based tests for
//! `id_store::graph_journal_maintenance` (`Refs #27653`).
//!
//! Producer-complete and statically audited (`compiled_by_producer: false`).

use id_core::graph::journal::JournalId;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::graph_journal_maintenance::{
    GraphJournalMaintenanceStore, JournalMaintenanceError, JournalPinReason, JournalRetentionPin,
    MAX_RETENTION_PIN_ID_BYTES,
};
use id_store::graph_journal_store::GraphJournalStore;
use proptest::prelude::*;
use tempfile::tempdir;

fn proptest_cfg(default_cases: u32) -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|raw| raw.parse::<u32>().ok())
        .filter(|&count| count > 0)
        .unwrap_or(default_cases);
    ProptestConfig::with_cases(cases)
}

fn arb_pin_reason() -> impl Strategy<Value = JournalPinReason> {
    prop_oneof![
        Just(JournalPinReason::ReplicaCursor),
        Just(JournalPinReason::RollbackWindow),
        Just(JournalPinReason::AuditHold),
        Just(JournalPinReason::GcBarrier),
        Just(JournalPinReason::OperatorHold),
    ]
}

fn arb_journal_id() -> impl Strategy<Value = JournalId> {
    any::<[u8; 32]>().prop_map(|bytes| {
        JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
    })
}

fn arb_valid_pin_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:-]{1,64}"
}

proptest! {
    #![proptest_config(proptest_cfg(64))]

    #[test]
    fn prop_pin_reason_as_str_parse_bijection_and_reject_unknown(
        reason in arb_pin_reason(),
        unknown in "[a-z_]{1,24}".prop_filter("must not match known reason", |s| {
            !matches!(
                s.as_str(),
                "replica_cursor" | "rollback_window" | "audit_hold" | "gc_barrier" | "operator_hold"
            )
        }),
    ) {
        let wire = reason.as_str();
        let parsed = match JournalPinReason::parse(wire) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("parse failed for {wire}: {err}"))),
        };
        prop_assert_eq!(parsed, reason);

        let err = JournalPinReason::parse(&unknown);
        prop_assert!(matches!(err, Err(JournalMaintenanceError::CorruptRecord(_))));
    }

    #[test]
    fn prop_retention_pin_validate_boundaries(
        journal_id in arb_journal_id(),
        pin_id in arb_valid_pin_id(),
        retain_from_seq in 1u64..=100_000,
        reason in arb_pin_reason(),
        created_mono_ms in 1u64..=1_000_000,
        delta_ms in 0u64..=1_000_000,
        over_len in (MAX_RETENTION_PIN_ID_BYTES + 1)..=(MAX_RETENTION_PIN_ID_BYTES + 24),
    ) {
        let valid_pin = JournalRetentionPin {
            journal_id,
            pin_id: pin_id.clone(),
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: created_mono_ms.checked_add(delta_ms),
        };
        prop_assert!(valid_pin.validate().is_ok());

        // Blank pin_id is rejected.
        let mut blank = valid_pin.clone();
        blank.pin_id = "   ".to_owned();
        prop_assert!(matches!(blank.validate(), Err(JournalMaintenanceError::InvalidPin(_))));

        // Oversized pin_id is rejected.
        let mut oversized = valid_pin.clone();
        oversized.pin_id = "p".repeat(over_len);
        prop_assert!(matches!(oversized.validate(), Err(JournalMaintenanceError::InvalidPin(_))));

        // Control character in pin_id is rejected.
        let mut with_ctrl = valid_pin.clone();
        with_ctrl.pin_id = format!("{pin_id}\n");
        prop_assert!(matches!(with_ctrl.validate(), Err(JournalMaintenanceError::InvalidPin(_))));

        // retain_from_seq == 0 is rejected.
        let mut zero_seq = valid_pin.clone();
        zero_seq.retain_from_seq = 0;
        prop_assert!(matches!(zero_seq.validate(), Err(JournalMaintenanceError::InvalidPin(_))));

        // Regressive expiry (expires_at_mono_ms < created_mono_ms) is rejected.
        let mut regressive = valid_pin;
        regressive.expires_at_mono_ms = Some(created_mono_ms - 1);
        prop_assert!(matches!(regressive.validate(), Err(JournalMaintenanceError::InvalidPin(_))));
    }

    #[test]
    fn prop_retention_pin_is_active_at_fail_closed_and_half_open(
        journal_id in arb_journal_id(),
        pin_id in arb_valid_pin_id(),
        retain_from_seq in 1u64..=10_000,
        reason in arb_pin_reason(),
        created_mono_ms in 1u64..=1_000_000,
        ttl_ms in 0u64..=1_000_000,
        now_mono_ms in 0u64..=2_500_000,
    ) {
        // Indefinite pin is always active regardless of clock tick.
        let indefinite = JournalRetentionPin {
            journal_id,
            pin_id: pin_id.clone(),
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(indefinite.is_active_at(now_mono_ms));

        // Bounded pin fails closed when now_mono_ms < created_mono_ms,
        // and uses half-open [created_mono_ms, expires_at_mono_ms) otherwise.
        let expires_at = created_mono_ms.saturating_add(ttl_ms);
        let bounded = JournalRetentionPin {
            journal_id,
            pin_id,
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(expires_at),
        };
        let expected_active = now_mono_ms < created_mono_ms || now_mono_ms < expires_at;
        prop_assert_eq!(bounded.is_active_at(now_mono_ms), expected_active);
    }

    #[test]
    fn prop_maintenance_store_unknown_journal_fail_closed_and_empty_reads(
        journal_id in arb_journal_id(),
        pin_id in arb_valid_pin_id(),
        retain_from_seq in 1u64..=10_000,
        reason in arb_pin_reason(),
        created_mono_ms in 0u64..=1_000_000,
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let db_path = dir.path().join("journal.redb");
        let store = match GraphJournalStore::open(&db_path) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("open failed: {err}"))),
        };
        let maint = GraphJournalMaintenanceStore::new(&store);

        let pin = JournalRetentionPin {
            journal_id,
            pin_id: pin_id.clone(),
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };

        // Pinning or querying active policy for an unknown journal fails closed.
        let pin_res = maint.pin_retention(pin);
        prop_assert!(matches!(pin_res, Err(JournalMaintenanceError::GenesisNotFound(id)) if id == journal_id));

        let policy_res = maint.active_checkpoint_policy(&journal_id);
        prop_assert!(matches!(policy_res, Err(JournalMaintenanceError::GenesisNotFound(id)) if id == journal_id));

        // Unpinning returns Ok(false), and list/get queries return empty/None.
        let unpinned = match maint.unpin_retention(&journal_id, &pin_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("unpin failed: {err}"))),
        };
        prop_assert!(!unpinned);

        let pins = match maint.list_retention_pins(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_retention_pins failed: {err}"))),
        };
        prop_assert!(pins.is_empty());

        let handovers = match maint.list_handovers(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("list_handovers failed: {err}"))),
        };
        prop_assert!(handovers.is_empty());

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

        let tombstone = match maint.get_prune_tombstone(&journal_id) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("get_prune_tombstone failed: {err}"))),
        };
        prop_assert!(tombstone.is_none());
    }
}
