//! Integration oracle verifying `SyncSupport` implementations `LogSyncOnly`
//! and `LogAndRange`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_method::{LogAndRange, LogSyncOnly, SyncMethod, SyncSupport};

#[test]
fn log_sync_only_refuses_range_while_log_and_range_supports_both() {
    assert!(LogSyncOnly.supports(SyncMethod::Log));
    assert!(!LogSyncOnly.supports(SyncMethod::Range));

    assert!(LogAndRange.supports(SyncMethod::Log));
    assert!(LogAndRange.supports(SyncMethod::Range));
}
