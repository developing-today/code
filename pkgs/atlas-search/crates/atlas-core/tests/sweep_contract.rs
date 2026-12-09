//! Contract tests for `atlas_core::sweep`.

use atlas_core::sweep::{
    ReasonCode, SourceClass, Trigger, DEAD_LETTER_STRIKES, LOCK_TTL_SECONDS, MAX_REPORT_ROWS,
    OVERSIZE_BYTES,
};

#[test]
fn sweep_constants_source_classes_and_reason_codes() {
    assert_eq!(OVERSIZE_BYTES, 256 * 1024 * 1024);
    assert_eq!(LOCK_TTL_SECONDS, 7200);
    assert_eq!(DEAD_LETTER_STRIKES, 3);
    assert_eq!(MAX_REPORT_ROWS, 100);
    assert_eq!(SourceClass::ALL.len(), 6);

    for cls in SourceClass::ALL {
        assert_eq!(SourceClass::from_name(cls.name()), Some(cls));
        assert!(!cls.question().is_empty());
    }
    assert_eq!(SourceClass::from_name("unknown"), None);
    assert_eq!(SourceClass::BootRecords.trigger(), Trigger::EventDriven);
    assert_eq!(SourceClass::ChatLogs.trigger(), Trigger::Scheduled);
    assert_eq!(SourceClass::CodeRepo.trigger(), Trigger::Existing);

    for code in [
        ReasonCode::NoQuestion,
        ReasonCode::DuplicateContent,
        ReasonCode::Oversize,
        ReasonCode::SecretTierHeld,
        ReasonCode::SupersededVersion,
    ] {
        assert!(!code.name().is_empty());
    }
}
