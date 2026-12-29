#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_store::graph_journal_maintenance::types`
//! (`JournalPinReason`, `JournalRetentionPin`, `MAX_RETENTION_PIN_ID_BYTES`).

use id_core::graph::journal::JournalId;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::graph_journal_maintenance::{
    JournalMaintenanceError, JournalPinReason, JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES,
};
use proptest::prelude::*;

fn journal_id_from_bytes(bytes: [u8; 32]) -> JournalId {
    JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, bytes))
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
    .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

proptest! {
    #[test]
    fn pin_reason_as_str_and_parse_round_trip(reason in pin_reason_strategy()) {
        let wire = reason.as_str();
        let parsed = JournalPinReason::parse(wire).unwrap();
        prop_assert_eq!(parsed, reason);
    }

    #[test]
    fn pin_reason_parse_rejects_unknown_strings(
        raw in "[A-Z]{1,16}",
    ) {
        let res = JournalPinReason::parse(&raw);
        prop_assert!(matches!(res, Err(JournalMaintenanceError::CorruptRecord(_))));
    }

    #[test]
    fn valid_retention_pin_accepts_and_obeys_monotonic_expiry(
        jid_bytes in any::<[u8; 32]>(),
        pin_id in valid_pin_id_strategy(),
        retain_from_seq in 1u64..=10_000_000u64,
        reason in pin_reason_strategy(),
        created_mono_ms in 10u64..1_000_000u64,
        ttl in 1u64..1_000_000u64,
    ) {
        let expires_at = created_mono_ms + ttl;
        let pin = JournalRetentionPin {
            journal_id: journal_id_from_bytes(jid_bytes),
            pin_id,
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(expires_at),
        };
        prop_assert!(pin.validate().is_ok());

        // Fail-closed on clock regression before created_mono_ms.
        prop_assert!(pin.is_active_at(created_mono_ms - 1));
        prop_assert!(pin.is_active_at(0));

        // Active during [created_mono_ms, expires_at).
        prop_assert!(pin.is_active_at(created_mono_ms));
        prop_assert!(pin.is_active_at(expires_at - 1));

        // Inactive at and after expires_at.
        prop_assert!(!pin.is_active_at(expires_at));
        prop_assert!(!pin.is_active_at(expires_at.saturating_add(100)));
    }

    #[test]
    fn indefinite_retention_pin_is_always_active(
        jid_bytes in any::<[u8; 32]>(),
        pin_id in valid_pin_id_strategy(),
        retain_from_seq in 1u64..=1_000_000u64,
        reason in pin_reason_strategy(),
        created_mono_ms in any::<u64>(),
        now_mono_ms in any::<u64>(),
    ) {
        let pin = JournalRetentionPin {
            journal_id: journal_id_from_bytes(jid_bytes),
            pin_id,
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(pin.validate().is_ok());
        prop_assert!(pin.is_active_at(now_mono_ms));
    }

    #[test]
    fn retention_pin_rejects_zero_seq_oversized_or_regressive_expiry(
        jid_bytes in any::<[u8; 32]>(),
        extra_bytes in 1usize..32,
        created_mono_ms in 1u64..1_000_000u64,
    ) {
        let jid = journal_id_from_bytes(jid_bytes);

        let zero_seq = JournalRetentionPin {
            journal_id: jid,
            pin_id: "valid-pin".to_owned(),
            retain_from_seq: 0,
            reason: JournalPinReason::AuditHold,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            zero_seq.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let too_long = JournalRetentionPin {
            journal_id: jid,
            pin_id: "a".repeat(MAX_RETENTION_PIN_ID_BYTES + extra_bytes),
            retain_from_seq: 1,
            reason: JournalPinReason::OperatorHold,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            too_long.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let regressive = JournalRetentionPin {
            journal_id: jid,
            pin_id: "valid-pin".to_owned(),
            retain_from_seq: 1,
            reason: JournalPinReason::RollbackWindow,
            created_mono_ms,
            expires_at_mono_ms: Some(created_mono_ms - 1),
        };
        prop_assert!(matches!(
            regressive.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));
    }
}
