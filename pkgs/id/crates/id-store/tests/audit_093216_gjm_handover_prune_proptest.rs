//! Property-based audit tests for `id_store::graph_journal_maintenance::handover_prune`
//! (`GraphJournalMaintenanceStore` retention pins, handover queries, prune tombstones,
//! and fail-closed monotonic clock / missing-genesis invariants).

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

fn journal_id_from_bytes(bytes: [u8; 32]) -> JournalId {
    JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
}

fn reason_from_idx(idx: u8) -> JournalPinReason {
    match idx % 5 {
        0 => JournalPinReason::ReplicaCursor,
        1 => JournalPinReason::RollbackWindow,
        2 => JournalPinReason::AuditHold,
        3 => JournalPinReason::GcBarrier,
        _ => JournalPinReason::OperatorHold,
    }
}

proptest! {
    #![proptest_config(proptest_cfg(32))]

    #[test]
    fn prop_pin_retention_rejects_invalid_pins_before_genesis_lookup(
        jid_bytes in any::<[u8; 32]>(),
        reason_idx in any::<u8>(),
        created_ms in 1_u64..1_000_000,
        delta in 1_u64..100_000,
        bad_kind in 0_u8..5,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let store = GraphJournalStore::open(dir.path().join("gjm_invalid.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let maint = GraphJournalMaintenanceStore::new(&store);
        let jid = journal_id_from_bytes(jid_bytes);

        let pin = match bad_kind {
            0 => JournalRetentionPin {
                journal_id: jid,
                pin_id: "   ".to_owned(),
                retain_from_seq: 1,
                reason: reason_from_idx(reason_idx),
                created_mono_ms: created_ms,
                expires_at_mono_ms: None,
            },
            1 => JournalRetentionPin {
                journal_id: jid,
                pin_id: "a".repeat(MAX_RETENTION_PIN_ID_BYTES + 1),
                retain_from_seq: 1,
                reason: reason_from_idx(reason_idx),
                created_mono_ms: created_ms,
                expires_at_mono_ms: None,
            },
            2 => JournalRetentionPin {
                journal_id: jid,
                pin_id: "pin\nctrl".to_owned(),
                retain_from_seq: 1,
                reason: reason_from_idx(reason_idx),
                created_mono_ms: created_ms,
                expires_at_mono_ms: None,
            },
            3 => JournalRetentionPin {
                journal_id: jid,
                pin_id: "valid-pin".to_owned(),
                retain_from_seq: 0,
                reason: reason_from_idx(reason_idx),
                created_mono_ms: created_ms,
                expires_at_mono_ms: None,
            },
            _ => JournalRetentionPin {
                journal_id: jid,
                pin_id: "regressive-expiry".to_owned(),
                retain_from_seq: 1,
                reason: reason_from_idx(reason_idx),
                created_mono_ms: created_ms.saturating_add(delta),
                expires_at_mono_ms: Some(created_ms),
            },
        };

        prop_assert!(matches!(pin.validate(), Err(JournalMaintenanceError::InvalidPin(_))));
        let res = maint.pin_retention(pin);
        prop_assert!(matches!(res, Err(JournalMaintenanceError::InvalidPin(_))));
    }

    #[test]
    fn prop_pin_retention_valid_pin_fails_closed_on_missing_genesis(
        jid_bytes in any::<[u8; 32]>(),
        pin_suffix in 0_u64..100_000,
        retain_from_seq in 1_u64..10_000,
        reason_idx in any::<u8>(),
        created_ms in 0_u64..1_000_000,
        ttl in prop::option::of(0_u64..100_000),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let store = GraphJournalStore::open(dir.path().join("gjm_missing.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let maint = GraphJournalMaintenanceStore::new(&store);
        let jid = journal_id_from_bytes(jid_bytes);

        let pin = JournalRetentionPin {
            journal_id: jid,
            pin_id: format!("pin-{pin_suffix}"),
            retain_from_seq,
            reason: reason_from_idx(reason_idx),
            created_mono_ms: created_ms,
            expires_at_mono_ms: ttl.map(|d| created_ms.saturating_add(d)),
        };

        prop_assert!(pin.validate().is_ok());
        let res = maint.pin_retention(pin);
        prop_assert!(matches!(res, Err(JournalMaintenanceError::GenesisNotFound(found)) if found == jid));
    }

    #[test]
    fn prop_missing_journal_queries_and_unpin_are_consistent(
        jid_bytes in any::<[u8; 32]>(),
        pin_suffix in 0_u64..100_000,
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let store = GraphJournalStore::open(dir.path().join("gjm_queries.redb"))
            .map_err(|err| TestCaseError::fail(format!("open: {err}")))?;
        let maint = GraphJournalMaintenanceStore::new(&store);
        let jid = journal_id_from_bytes(jid_bytes);

        let removed = maint
            .unpin_retention(&jid, &format!("pin-{pin_suffix}"))
            .map_err(|err| TestCaseError::fail(format!("unpin: {err}")))?;
        prop_assert!(!removed);

        let pins = maint
            .list_retention_pins(&jid)
            .map_err(|err| TestCaseError::fail(format!("list_retention_pins: {err}")))?;
        prop_assert!(pins.is_empty());

        let handovers = maint
            .list_handovers(&jid)
            .map_err(|err| TestCaseError::fail(format!("list_handovers: {err}")))?;
        prop_assert!(handovers.is_empty());

        let tombstone = maint
            .get_prune_tombstone(&jid)
            .map_err(|err| TestCaseError::fail(format!("get_prune_tombstone: {err}")))?;
        prop_assert!(tombstone.is_none());

        let policy_res = maint.active_checkpoint_policy(&jid);
        prop_assert!(matches!(policy_res, Err(JournalMaintenanceError::GenesisNotFound(found)) if found == jid));
    }

    #[test]
    fn prop_retention_pin_is_active_at_fail_closed_clock_regression_and_expiry(
        jid_bytes in any::<[u8; 32]>(),
        created_ms in 0_u64..10_000_000,
        ttl in prop::option::of(0_u64..10_000_000),
        now_ms in 0_u64..25_000_000,
        reason_idx in any::<u8>(),
    ) {
        let pin = JournalRetentionPin {
            journal_id: journal_id_from_bytes(jid_bytes),
            pin_id: "clock-check".to_owned(),
            retain_from_seq: 1,
            reason: reason_from_idx(reason_idx),
            created_mono_ms: created_ms,
            expires_at_mono_ms: ttl.map(|d| created_ms.saturating_add(d)),
        };

        let active = pin.is_active_at(now_ms);
        if now_ms < created_ms {
            prop_assert!(active);
        } else {
            match pin.expires_at_mono_ms {
                None => prop_assert!(active),
                Some(exp) => prop_assert_eq!(active, now_ms < exp),
            }
        }
    }

    #[test]
    fn prop_pin_reason_wire_roundtrip_and_unknown_rejection(
        idx in any::<u8>(),
        unknown in "[a-z_]{1,24}".prop_filter("not a valid reason", |s| {
            !matches!(
                s.as_str(),
                "replica_cursor"
                    | "rollback_window"
                    | "audit_hold"
                    | "gc_barrier"
                    | "operator_hold"
            )
        }),
    ) {
        let reason = reason_from_idx(idx);
        let parsed = JournalPinReason::parse(reason.as_str())
            .map_err(|err| TestCaseError::fail(format!("parse valid reason: {err}")))?;
        prop_assert_eq!(parsed, reason);

        let err_res = JournalPinReason::parse(&unknown);
        prop_assert!(matches!(err_res, Err(JournalMaintenanceError::CorruptRecord(_))));
    }
}
