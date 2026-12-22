//! Property-based tests for `id_store::graph_journal_maintenance::types`.
//!
//! Validates `JournalPinReason` wire-string bijection and unknown-token
//! rejection, `JournalRetentionPin::validate` UTF-8 byte-length/control-char/
//! blank/sequence/expiry boundaries, and `JournalRetentionPin::is_active_at`
//! fail-closed clock-regression and half-open interval semantics.
//!
//! Refs #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_core::hash_profile::HashProfile;
use id_core::id_shape::ContentId;
use id_core::signed_envelope::EnvelopeId;
use id_store::graph_journal_maintenance::{
    JournalMaintenanceError, JournalPinReason, JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES,
};
use proptest::prelude::*;

fn test_journal_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn arb_reason() -> impl Strategy<Value = JournalPinReason> {
    prop_oneof![
        Just(JournalPinReason::ReplicaCursor),
        Just(JournalPinReason::RollbackWindow),
        Just(JournalPinReason::AuditHold),
        Just(JournalPinReason::GcBarrier),
        Just(JournalPinReason::OperatorHold),
    ]
}

proptest! {
    #[test]
    fn pin_reason_wire_string_roundtrip_and_unknown_rejection(
        reason in arb_reason(),
        arbitrary in ".*",
    ) {
        let wire = reason.as_str();
        prop_assert_eq!(JournalPinReason::parse(wire).unwrap(), reason);

        // Whitespace-padded or uppercased variants must fail closed as CorruptRecord.
        let padded = format!(" {wire} ");
        prop_assert!(matches!(
            JournalPinReason::parse(&padded),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ));
        let upper = wire.to_ascii_uppercase();
        prop_assert!(matches!(
            JournalPinReason::parse(&upper),
            Err(JournalMaintenanceError::CorruptRecord(_))
        ));

        let known = [
            "replica_cursor",
            "rollback_window",
            "audit_hold",
            "gc_barrier",
            "operator_hold",
        ];
        if !known.contains(&arbitrary.as_str()) {
            prop_assert!(matches!(
                JournalPinReason::parse(&arbitrary),
                Err(JournalMaintenanceError::CorruptRecord(_))
            ));
        }
    }

    #[test]
    fn retention_pin_validate_enforces_all_boundaries(
        seed in any::<u8>(),
        pin_id in ".*",
        retain_from_seq in 0u64..=10u64,
        reason in arb_reason(),
        created_mono_ms in any::<u64>(),
        expires_at_mono_ms in prop::option::of(any::<u64>()),
    ) {
        let pin = JournalRetentionPin {
            journal_id: test_journal_id(seed),
            pin_id: pin_id.clone(),
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms,
        };

        let expected_valid = !pin_id.trim().is_empty()
            && pin_id.len() <= MAX_RETENTION_PIN_ID_BYTES
            && !pin_id.chars().any(char::is_control)
            && retain_from_seq >= 1
            && expires_at_mono_ms.is_none_or(|exp| exp >= created_mono_ms);

        match pin.validate() {
            Ok(()) => prop_assert!(expected_valid),
            Err(JournalMaintenanceError::InvalidPin(_)) => prop_assert!(!expected_valid),
            Err(other) => prop_assert!(false, "unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn retention_pin_utf8_byte_cap_is_exact_at_128_bytes(
        multi_byte_count in 1usize..=40usize,
    ) {
        // 'é' is 2 UTF-8 bytes; 64 copies = 128 bytes (valid), 65 copies = 130 bytes (invalid).
        let exact_128 = "a".repeat(MAX_RETENTION_PIN_ID_BYTES);
        let over_128 = "a".repeat(MAX_RETENTION_PIN_ID_BYTES + 1);
        let base = |id: String| JournalRetentionPin {
            journal_id: test_journal_id(1),
            pin_id: id,
            retain_from_seq: 1,
            reason: JournalPinReason::OperatorHold,
            created_mono_ms: 100,
            expires_at_mono_ms: None,
        };

        prop_assert!(base(exact_128).validate().is_ok());
        prop_assert!(matches!(
            base(over_128).validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        // 4-byte UTF-8 scalar ('🦀'): 32 copies = 128 bytes (valid), 33 copies = 132 bytes (invalid).
        let crabs = "\u{1F980}".repeat(multi_byte_count);
        let res = base(crabs.clone()).validate();
        if crabs.len() <= MAX_RETENTION_PIN_ID_BYTES {
            prop_assert!(res.is_ok());
        } else {
            prop_assert!(matches!(res, Err(JournalMaintenanceError::InvalidPin(_))));
        }
    }

    #[test]
    fn retention_pin_is_active_at_fails_closed_on_clock_regression_and_uses_half_open_expiry(
        created_mono_ms in any::<u64>(),
        delta in prop::option::of(0u64..=10_000u64),
        now_mono_ms in any::<u64>(),
    ) {
        let expires_at_mono_ms = delta.map(|d| created_mono_ms.saturating_add(d));
        let pin = JournalRetentionPin {
            journal_id: test_journal_id(9),
            pin_id: "pin-valid".to_owned(),
            retain_from_seq: 1,
            reason: JournalPinReason::AuditHold,
            created_mono_ms,
            expires_at_mono_ms,
        };
        prop_assert!(pin.validate().is_ok());

        let active = pin.is_active_at(now_mono_ms);
        if now_mono_ms < created_mono_ms {
            // Clock regression ALWAYS fails closed (pin remains active).
            prop_assert!(active);
        } else {
            match expires_at_mono_ms {
                None => prop_assert!(active),
                Some(exp) => prop_assert_eq!(active, now_mono_ms < exp),
            }
        }
    }
}
