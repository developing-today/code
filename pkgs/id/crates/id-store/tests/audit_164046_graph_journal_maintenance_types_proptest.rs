//! Property-based audit tests for `id_store::graph_journal_maintenance::types`.
//!
//! Covers `JournalPinReason` canonical wire string bijection and rejection of
//! unknown values, `JournalRetentionPin::validate` length/control-char/sequence/
//! expiry invariants, `JournalRetentionPin::is_active_at` fail-closed clock
//! regression and strict `<` expiry boundary, and error/outcome formatting.
//!
//! Refs #4405.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::journal::JournalId;
use id_core::graph::journal_handover::HandoverId;
use id_core::id_shape::{ContentId, HashProfile};
use id_store::graph_journal_maintenance::{
    HandoverOutcome, JournalMaintenanceError, JournalPinReason, JournalRetentionPin,
    MAX_RETENTION_PIN_ID_BYTES,
};
use proptest::prelude::*;

fn arb_pin_reason() -> impl Strategy<Value = JournalPinReason> {
    prop_oneof![
        Just(JournalPinReason::ReplicaCursor),
        Just(JournalPinReason::RollbackWindow),
        Just(JournalPinReason::AuditHold),
        Just(JournalPinReason::GcBarrier),
        Just(JournalPinReason::OperatorHold),
    ]
}

fn arb_valid_pin_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.:/-]{1,64}"
}

proptest! {
    /// Every `JournalPinReason` round-trips through `as_str` / `parse`, and any
    /// non-canonical wire string fails with `JournalMaintenanceError::CorruptRecord`.
    #[test]
    fn pin_reason_as_str_parse_bijection_and_unknown_rejection(
        reason in arb_pin_reason(),
        other in "[a-zA-Z0-9_ -]{0,32}",
    ) {
        let wire = reason.as_str();
        let parsed = JournalPinReason::parse(wire).unwrap();
        prop_assert_eq!(parsed, reason);

        let canonical = [
            "replica_cursor",
            "rollback_window",
            "audit_hold",
            "gc_barrier",
            "operator_hold",
        ];
        if !canonical.contains(&other.as_str()) {
            let err = JournalPinReason::parse(&other);
            prop_assert!(matches!(err, Err(JournalMaintenanceError::CorruptRecord(_))));
        }
    }

    /// `JournalRetentionPin::validate` enforces `1..=MAX_RETENTION_PIN_ID_BYTES`,
    /// rejects blank/whitespace-only IDs, and rejects any ASCII/Unicode control
    /// characters in `pin_id`.
    #[test]
    fn retention_pin_validate_enforces_pin_id_bounds_and_control_chars(
        journal_bytes in any::<[u8; 32]>(),
        valid_id in arb_valid_pin_id(),
        extra_len in 1_usize..64_usize,
        ctrl_code in prop_oneof![0_u8..32_u8, Just(127_u8)],
        retain_from_seq in 1_u64..u64::MAX,
        created_mono_ms in 0_u64..1_000_000_u64,
        reason in arb_pin_reason(),
    ) {
        let journal_id = JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, journal_bytes));
        let valid_pin = JournalRetentionPin {
            journal_id,
            pin_id: valid_id.clone(),
            retain_from_seq,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(valid_pin.validate().is_ok());

        // Exact max boundary (128 ASCII bytes) is accepted.
        let exact_max = JournalRetentionPin {
            pin_id: "a".repeat(MAX_RETENTION_PIN_ID_BYTES),
            ..valid_pin.clone()
        };
        prop_assert!(exact_max.validate().is_ok());

        // Strictly above max boundary is rejected.
        let too_long = JournalRetentionPin {
            pin_id: "a".repeat(MAX_RETENTION_PIN_ID_BYTES + extra_len),
            ..valid_pin.clone()
        };
        prop_assert!(matches!(
            too_long.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        // Blank / whitespace-only pin_id is rejected.
        let blank = JournalRetentionPin {
            pin_id: "   \t  ".to_owned(),
            ..valid_pin.clone()
        };
        prop_assert!(matches!(
            blank.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        // Control character embedded in pin_id is rejected.
        let mut with_ctrl = valid_id;
        with_ctrl.push(char::from(ctrl_code));
        let ctrl_pin = JournalRetentionPin {
            pin_id: with_ctrl,
            ..valid_pin
        };
        prop_assert!(matches!(
            ctrl_pin.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));
    }

    /// `JournalRetentionPin::validate` rejects `retain_from_seq == 0` and any
    /// regressive expiry `expires_at_mono_ms < created_mono_ms`, while accepting
    /// `expires_at_mono_ms >= created_mono_ms`.
    #[test]
    fn retention_pin_validate_rejects_zero_seq_and_regressive_expiry(
        journal_bytes in any::<[u8; 32]>(),
        pin_id in arb_valid_pin_id(),
        created_mono_ms in 1_u64..10_000_000_u64,
        delta in 1_u64..1_000_000_u64,
        reason in arb_pin_reason(),
    ) {
        let journal_id = JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, journal_bytes));

        let zero_seq = JournalRetentionPin {
            journal_id,
            pin_id: pin_id.clone(),
            retain_from_seq: 0,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(matches!(
            zero_seq.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let regressive_exp = created_mono_ms.saturating_sub(delta).min(created_mono_ms - 1);
        let regressive = JournalRetentionPin {
            journal_id,
            pin_id: pin_id.clone(),
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(regressive_exp),
        };
        prop_assert!(matches!(
            regressive.validate(),
            Err(JournalMaintenanceError::InvalidPin(_))
        ));

        let valid_exp = created_mono_ms.saturating_add(delta);
        let valid_bounded = JournalRetentionPin {
            journal_id,
            pin_id,
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(valid_exp),
        };
        prop_assert!(valid_bounded.validate().is_ok());
    }

    /// `JournalRetentionPin::is_active_at` fails closed whenever `now_mono_ms < created_mono_ms`,
    /// stays always-active when `expires_at_mono_ms` is `None`, and uses a strict
    /// half-open expiry `[created_mono_ms, exp)` when bounded.
    #[test]
    fn retention_pin_is_active_at_fails_closed_on_clock_regression_and_boundary(
        journal_bytes in any::<[u8; 32]>(),
        pin_id in arb_valid_pin_id(),
        created_mono_ms in 1_u64..10_000_000_u64,
        ttl in 0_u64..10_000_000_u64,
        now_mono_ms in 0_u64..25_000_000_u64,
        reason in arb_pin_reason(),
    ) {
        let journal_id = JournalId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, journal_bytes));
        let exp = created_mono_ms.saturating_add(ttl);

        let indefinite = JournalRetentionPin {
            journal_id,
            pin_id: pin_id.clone(),
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: None,
        };
        prop_assert!(indefinite.is_active_at(now_mono_ms));

        let bounded = JournalRetentionPin {
            journal_id,
            pin_id,
            retain_from_seq: 1,
            reason,
            created_mono_ms,
            expires_at_mono_ms: Some(exp),
        };
        // Clock regression always fails closed (active).
        prop_assert!(bounded.is_active_at(created_mono_ms - 1));
        prop_assert!(bounded.is_active_at(0));

        // Exact expiry boundary is inactive (strict `<`).
        prop_assert!(!bounded.is_active_at(exp));
        if ttl > 0 {
            prop_assert!(bounded.is_active_at(exp - 1));
        }

        let expected = if now_mono_ms < created_mono_ms {
            true
        } else {
            now_mono_ms < exp
        };
        prop_assert_eq!(bounded.is_active_at(now_mono_ms), expected);
    }

    /// `HandoverOutcome` equality and `JournalMaintenanceError` `Display`/`Debug`
    /// formatting remain deterministic and panic-free across boundary values.
    #[test]
    fn maintenance_error_display_and_handover_outcome_equality(
        id_bytes in any::<[u8; 32]>(),
        epoch in any::<u64>(),
        retain_seq in 1_u64..u64::MAX,
        req_seq in 1_u64..u64::MAX,
        pin_id in arb_valid_pin_id(),
        reason in arb_pin_reason(),
    ) {
        let handover_id = HandoverId::new(id_bytes);
        let applied = HandoverOutcome::Applied {
            handover_id,
            active_epoch: epoch,
        };
        let already = HandoverOutcome::AlreadyApplied {
            handover_id,
            active_epoch: epoch,
        };
        prop_assert_eq!(&applied.clone(), &applied);
        prop_assert_ne!(&applied, &already);

        let pinned_err = JournalMaintenanceError::PrefixPinned {
            pin_id: pin_id.clone(),
            reason,
            retain_from_seq: retain_seq,
            requested_prune_seq: req_seq,
        };
        let msg = pinned_err.to_string();
        prop_assert!(msg.contains(&pin_id));
        prop_assert!(msg.contains(&req_seq.to_string()));

        let reg_err = JournalMaintenanceError::PruneRegression {
            existing_seq: retain_seq,
            requested_seq: req_seq,
        };
        prop_assert!(reg_err.to_string().contains(&retain_seq.to_string()));
    }
}
