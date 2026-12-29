#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_store::graph_journal_maintenance::types`.
//!
//! Verifies canonical wire-string roundtrip and rejection on `JournalPinReason`,
//! strict validation boundaries on `JournalRetentionPin::validate`, and
//! fail-closed monotonic clock-regression / half-open expiry semantics on
//! `JournalRetentionPin::is_active_at`.

use id_store::graph_journal_maintenance::{
    JournalMaintenanceError, JournalPinReason, JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES,
};
use id_store::id_shape::{ContentId, HashProfile};
use id_store::signed_envelope::EnvelopeId;
use proptest::prelude::*;

const ALL_REASONS: [JournalPinReason; 5] = [
    JournalPinReason::ReplicaCursor,
    JournalPinReason::RollbackWindow,
    JournalPinReason::AuditHold,
    JournalPinReason::GcBarrier,
    JournalPinReason::OperatorHold,
];

fn arb_reason() -> impl Strategy<Value = JournalPinReason> {
    (0usize..ALL_REASONS.len()).prop_map(|i| ALL_REASONS[i])
}

fn arb_journal_id() -> impl Strategy<Value = EnvelopeId> {
    any::<[u8; 32]>().prop_map(|digest| {
        EnvelopeId::from_content_id(ContentId::new(HashProfile::AtlasChunkSha256Utf8, digest))
    })
}

fn arb_valid_pin_id() -> impl Strategy<Value = String> {
    "[A-Za-z0-9._:/-]{1,128}".prop_filter("non-blank and bounded", |s| {
        !s.trim().is_empty()
            && s.len() <= MAX_RETENTION_PIN_ID_BYTES
            && !s.chars().any(char::is_control)
    })
}

proptest! {
    #[test]
    fn prop_pin_reason_str_roundtrip_and_unknown_rejected(
        reason in arb_reason(),
        unknown in ".*".prop_filter("not a known wire reason", |s| {
            !ALL_REASONS.iter().any(|r| r.as_str() == s)
        }),
    ) {
        let wire = reason.as_str();
        let parsed = JournalPinReason::parse(wire).unwrap();
        prop_assert_eq!(parsed, reason);

        let err = JournalPinReason::parse(&unknown).unwrap_err();
        prop_assert!(matches!(err, JournalMaintenanceError::CorruptRecord(_)));
    }

    #[test]
    fn prop_retention_pin_validate_accepts_valid_inputs(
        journal_id in arb_journal_id(),
        pin_id in arb_valid_pin_id(),
        retain_from_seq in 1u64..=u64::MAX,
        reason in arb_reason(),
        created_mono_ms in 0u64..=(u64::MAX / 2),
        ttl_opt in prop::option::of(0u64..=(u64::MAX / 2)),
    ) {
        let pin = JournalRetentionPin {
            journal_id,
            pin_id,
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: ttl_opt.map(|ttl| created_mono_ms + ttl),
        };
        prop_assert!(pin.validate().is_ok());
    }

    #[test]
    fn prop_retention_pin_validate_rejects_invalid_boundaries(
        journal_id in arb_journal_id(),
        valid_id in arb_valid_pin_id(),
        reason in arb_reason(),
        created_mono_ms in 1u64..=10_000_000,
        underflow_delta in 1u64..=10_000_000,
        extra_bytes in 1usize..=64,
        ws_len in 0usize..=16,
    ) {
        let blank_pin = JournalRetentionPin {
            journal_id,
            pin_id: " ".repeat(ws_len),
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            blank_pin.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let oversize_pin = JournalRetentionPin {
            journal_id,
            pin_id: "a".repeat(MAX_RETENTION_PIN_ID_BYTES + extra_bytes),
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            oversize_pin.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let control_pin = JournalRetentionPin {
            journal_id,
            pin_id: format!("pin\n{valid_id}"),
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            control_pin.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let zero_seq_pin = JournalRetentionPin {
            journal_id,
            pin_id: valid_id.clone(),
            retain_from_seq: 0,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            zero_seq_pin.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let regressed_expiry = created_mono_ms.saturating_sub(underflow_delta).min(created_mono_ms - 1);
        let bad_expiry_pin = JournalRetentionPin {
            journal_id,
            pin_id: valid_id,
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(regressed_expiry),
        };
        prop_assert!(matches!(
            bad_expiry_pin.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));
    }

    #[test]
    fn prop_retention_pin_is_active_at_fail_closed_and_half_open(
        journal_id in arb_journal_id(),
        pin_id in arb_valid_pin_id(),
        reason in arb_reason(),
        created_mono_ms in 0u64..=(u64::MAX / 2),
        ttl_opt in prop::option::of(0u64..=(u64::MAX / 2)),
        now_mono_ms in any::<u64>(),
    ) {
        let expires_at_mono_ms = ttl_opt.map(|ttl| created_mono_ms + ttl);
        let pin = JournalRetentionPin {
            journal_id,
            pin_id,
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms,
        };
        prop_assert!(pin.validate().is_ok());

        let active = pin.is_active_at(now_mono_ms);
        if now_mono_ms < created_mono_ms {
            prop_assert!(active, "clock regression must fail closed (active = true)");
        } else {
            match expires_at_mono_ms {
                None => prop_assert!(active),
                Some(exp) => prop_assert_eq!(active, now_mono_ms < exp),
            }
        }
    }
}
