//! Contract tests for `atlas_core::sweep_nudge`.

use atlas_core::sweep::SourceClass;
use atlas_core::sweep_nudge::{
    Nudge, COALESCE_SECONDS, HOOK_SILENT_SLOTS, MAX_FIELD_BYTES, MAX_HINT_BYTES,
};

#[test]
fn nudge_constants_validation_and_key() {
    assert_eq!(COALESCE_SECONDS, 60);
    assert_eq!(HOOK_SILENT_SLOTS, 3);
    assert_eq!(MAX_FIELD_BYTES, 128);
    assert_eq!(MAX_HINT_BYTES, 256);

    let ok = Nudge::new(
        SourceClass::SessionLogs,
        "laptop",
        "opencode",
        "sess-123",
        1_700_000_000,
    );
    assert!(ok.validate().is_ok());
    assert!(!ok.key().is_empty());

    let empty_host = Nudge::new(SourceClass::SessionLogs, "", "opencode", "sess-123", 1);
    assert!(empty_host.validate().is_err());

    let oversize_hint = Nudge::new(
        SourceClass::SessionLogs,
        "laptop",
        "opencode",
        &"x".repeat(MAX_HINT_BYTES + 1),
        1,
    );
    assert!(oversize_hint.validate().is_err());
}
