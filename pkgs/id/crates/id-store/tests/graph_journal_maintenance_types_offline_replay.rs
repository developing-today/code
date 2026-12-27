//! Defensive offline-replay verification tests for `id_store::graph_journal_maintenance::types`.
//!
//! Covers `JournalRetentionPin` monotonic clock-regression fail-closed semantics,
//! bounded `pin_id` validation, `retain_from_seq` non-zero invariants, expiry
//! ordering checks, and `JournalPinReason` canonical wire roundtrips (`#27653`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

use id_store::graph_journal_maintenance::{
    JournalMaintenanceError, JournalPinReason, JournalRetentionPin, MAX_RETENTION_PIN_ID_BYTES,
};

fn journal_id(seed: u8) -> EnvelopeId {
    EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [seed; 32]))
}

fn valid_pin() -> JournalRetentionPin {
    JournalRetentionPin {
        journal_id: journal_id(0x11),
        pin_id: "replica-cursor-alpha".to_owned(),
        retain_from_seq: 10,
        reason: JournalPinReason::ReplicaCursor,
        created_mono_ms: 5_000,
        expires_at_mono_ms: Some(15_000),
    }
}

#[test]
fn offline_replay_pin_fails_closed_on_monotonic_clock_regression() {
    let pin = valid_pin();
    pin.validate().unwrap();

    // Clock regression (now_mono_ms < created_mono_ms) must ALWAYS treat the pin as active.
    assert!(pin.is_active_at(0));
    assert!(pin.is_active_at(4_999));

    // Active within [created_mono_ms, expires_at_mono_ms), inactive at and after expiry.
    assert!(pin.is_active_at(5_000));
    assert!(pin.is_active_at(14_999));
    assert!(!pin.is_active_at(15_000));
    assert!(!pin.is_active_at(u64::MAX));
}

#[test]
fn offline_replay_indefinite_pin_remains_active_across_entire_monotonic_range() {
    let mut pin = valid_pin();
    pin.expires_at_mono_ms = None;
    pin.validate().unwrap();

    assert!(pin.is_active_at(0));
    assert!(pin.is_active_at(pin.created_mono_ms));
    assert!(pin.is_active_at(u64::MAX));
}

#[test]
fn offline_replay_rejects_blank_control_and_oversized_pin_ids() {
    let mut blank = valid_pin();
    blank.pin_id = "   \t  ".to_owned();
    assert!(matches!(
        blank.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    let mut ctrl = valid_pin();
    ctrl.pin_id = "pin\u{0000}null".to_owned();
    assert!(matches!(
        ctrl.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    let mut exact = valid_pin();
    exact.pin_id = "p".repeat(MAX_RETENTION_PIN_ID_BYTES);
    assert!(exact.validate().is_ok());

    let mut too_long = valid_pin();
    too_long.pin_id = "p".repeat(MAX_RETENTION_PIN_ID_BYTES + 1);
    assert!(matches!(
        too_long.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));
}

#[test]
fn offline_replay_rejects_zero_retain_from_seq() {
    let mut pin = valid_pin();
    pin.retain_from_seq = 0;
    assert!(matches!(
        pin.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    pin.retain_from_seq = 1;
    assert!(pin.validate().is_ok());
}

#[test]
fn offline_replay_rejects_regressive_expiry_before_creation_tick() {
    let mut regressive = valid_pin();
    regressive.created_mono_ms = 5_000;
    regressive.expires_at_mono_ms = Some(4_999);
    assert!(matches!(
        regressive.validate(),
        Err(JournalMaintenanceError::InvalidPin(_))
    ));

    // Equal expiry (created == expires) is valid and immediately expired at created_mono_ms,
    // while still failing closed if the clock regresses below created_mono_ms.
    let mut instant = valid_pin();
    instant.created_mono_ms = 5_000;
    instant.expires_at_mono_ms = Some(5_000);
    assert!(instant.validate().is_ok());
    assert!(instant.is_active_at(4_999));
    assert!(!instant.is_active_at(5_000));
}

#[test]
fn offline_replay_pin_reason_wire_roundtrip_and_unknown_rejection() {
    let all = [
        JournalPinReason::ReplicaCursor,
        JournalPinReason::RollbackWindow,
        JournalPinReason::AuditHold,
        JournalPinReason::GcBarrier,
        JournalPinReason::OperatorHold,
    ];
    for reason in all {
        assert_eq!(JournalPinReason::parse(reason.as_str()).unwrap(), reason);
    }

    assert!(matches!(
        JournalPinReason::parse("unknown_reason"),
        Err(JournalMaintenanceError::CorruptRecord(_))
    ));
    assert!(matches!(
        JournalPinReason::parse(""),
        Err(JournalMaintenanceError::CorruptRecord(_))
    ));
}
