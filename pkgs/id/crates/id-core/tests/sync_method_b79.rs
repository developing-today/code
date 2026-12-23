#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::sync_method::{
    CROSSOVER_PER_THOUSAND, Estimate, LogAndRange, LogSyncOnly, SyncMethod, SyncSupport, choose,
};

#[test]
fn choose_switches_between_log_and_range_at_crossover() {
    let small_diff = Estimate {
        chains: 1_000,
        difference: 10,
        last_completed_sync_ms: Some(1_000),
    };
    // The documented rule (sync_method module docs): LogSync when the
    // estimated difference exceeds 0.035 * chains, Range otherwise.
    assert_eq!(choose(&small_diff), SyncMethod::Range);

    let large_diff = Estimate {
        chains: 1_000,
        difference: 500,
        last_completed_sync_ms: Some(1_000),
    };
    assert_eq!(choose(&large_diff), SyncMethod::Log);
    assert_eq!(CROSSOVER_PER_THOUSAND, 35);
}

#[test]
fn sync_support_implementations_report_expected_methods() {
    assert!(LogSyncOnly.supports(SyncMethod::Log));
    assert!(!LogSyncOnly.supports(SyncMethod::Range));
    assert!(LogAndRange.supports(SyncMethod::Log));
    assert!(LogAndRange.supports(SyncMethod::Range));
}
