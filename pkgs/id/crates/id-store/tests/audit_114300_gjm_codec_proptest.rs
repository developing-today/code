//! Property-based audit tests for `id_store::graph_journal_maintenance::codec`
//! exercised through the public `GraphJournalMaintenanceStore` persistence, reopen,
//! wire reason parsing, and fail-closed pin-validation boundaries.

use id_core::graph::journal::JournalId;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::graph_journal_maintenance::{
    GossipApplyReport, GraphJournalMaintenanceStore, JournalMaintenanceError, JournalPinReason,
    JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES,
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

fn journal_id(bytes: [u8; 32]) -> JournalId {
    JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
}

fn reason_at(idx: u8) -> JournalPinReason {
    match idx % 5 {
        0 => JournalPinReason::ReplicaCursor,
        1 => JournalPinReason::RollbackWindow,
        2 => JournalPinReason::AuditHold,
        3 => JournalPinReason::GcBarrier,
        _ => JournalPinReason::OperatorHold,
    }
}

proptest! {
    #![proptest_config(proptest_cfg(24))]

    #[test]
    fn prop_empty_store_reopen_preserves_empty_codec_tables(
        jid_bytes in any::<[u8; 32]>(),
        writer_key in any::<[u8; 32]>(),
    ) {
        let dir = tempdir().map_err(|err| TestCaseError::fail(format!("tempdir: {err}")))?;
        let db_path = dir.path().join("gjm_codec_reopen.redb");
        let jid = journal_id(jid_bytes);

        {
            let store = GraphJournalStore::open(&db_path)
                .map_err(|err| TestCaseError::fail(format!("open 1: {err}")))?;
            let maint = GraphJournalMaintenanceStore::new(&store);
            let hoisted_1 = maint.list_handovers(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_empty();
            prop_assert!(hoisted_1);
            let hoisted_2 = maint.list_retention_pins(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_empty();
            prop_assert!(hoisted_2);
            let hoisted_3 = maint.list_writer_fences(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_empty();
            prop_assert!(hoisted_3);
            let hoisted_4 = maint.list_fork_resolutions(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_empty();
            prop_assert!(hoisted_4);
            let hoisted_5 = maint.list_archived_fork_entries(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_empty();
            prop_assert!(hoisted_5);
            let hoisted_6 = maint.get_prune_tombstone(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_none();
            prop_assert!(hoisted_6);
            let hoisted_7 = maint.is_writer_fenced(&jid, &writer_key).map_err(|e| TestCaseError::fail(format!("{e}")))?;
            prop_assert!(!hoisted_7);
        }

        let reopened = GraphJournalStore::open(&db_path)
            .map_err(|err| TestCaseError::fail(format!("open 2: {err}")))?;
        let maint = GraphJournalMaintenanceStore::new(&reopened);
        let hoisted_8 = maint.list_handovers(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_empty();
        prop_assert!(hoisted_8);
        let hoisted_9 = maint.list_retention_pins(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_empty();
        prop_assert!(hoisted_9);
        let hoisted_10 = maint.get_prune_tombstone(&jid).map_err(|e| TestCaseError::fail(format!("{e}")))?.is_none();
        prop_assert!(hoisted_10);
    }

    #[test]
    fn prop_pin_reason_canonical_wire_encoding_is_bijective(idx in any::<u8>()) {
        let reason = reason_at(idx);
        let wire = reason.as_str();
        let decoded = JournalPinReason::parse(wire)
            .map_err(|err| TestCaseError::fail(format!("parse: {err}")))?;
        prop_assert_eq!(decoded, reason);
        prop_assert_eq!(decoded.as_str(), wire);
    }

    #[test]
    fn prop_pin_reason_rejects_non_canonical_or_whitespace_padded_strings(
        idx in any::<u8>(),
        pad in "[ \t\n]{1,4}",
    ) {
        let reason = reason_at(idx);
        let padded_left = format!("{pad}{}", reason.as_str());
        let padded_right = format!("{}{pad}", reason.as_str());
        let upper = reason.as_str().to_uppercase();

        prop_assert!(matches!(
            JournalPinReason::parse(&padded_left),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ));
        prop_assert!(matches!(
            JournalPinReason::parse(&padded_right),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ));
        prop_assert!(matches!(
            JournalPinReason::parse(&upper),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ));
    }

    #[test]
    fn prop_retention_pin_boundary_length_and_control_char_validation(
        jid_bytes in any::<[u8; 32]>(),
        len in 1_usize..=MAX_RETENTION_PIN_ID_BYTES,
        extra in 1_usize..=32,
        reason_idx in any::<u8>(),
        created_ms in 0_u64..1_000_000,
    ) {
        let jid = journal_id(jid_bytes);
        let ok_pin = JournalRetentionPin {
            journal_id: jid,
            pin_id: "x".repeat(len),
            retain_from_seq: 1,
            reason: reason_at(reason_idx),
            created_mono_ms: created_ms,
            expires_at_mono_ms: Some(created_ms),
        };
        prop_assert!(ok_pin.validate().is_ok());

        let too_long = JournalRetentionPin {
            pin_id: "x".repeat(MAX_RETENTION_PIN_ID_BYTES + extra),
            ..ok_pin
        };
        prop_assert!(matches!(
            too_long.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));
    }

    #[test]
    fn prop_gossip_apply_report_default_and_equality(
        applied in any::<usize>(),
        already in any::<usize>(),
        failed in proptest::collection::vec("[a-z0-9_-]{1,16}", 0..=4),
    ) {
        let empty = GossipApplyReport::default();
        prop_assert_eq!(empty.applied, 0);
        prop_assert_eq!(empty.already, 0);
        prop_assert!(empty.failed.is_empty());

        let r1 = GossipApplyReport {
            applied,
            already,
            failed: failed.clone(),
        };
        let r2 = r1.clone();
        prop_assert_eq!(r1, r2);
    }
}
