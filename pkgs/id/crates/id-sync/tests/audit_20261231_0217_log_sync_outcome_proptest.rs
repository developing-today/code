//! Property-based tests for `id_sync::log_sync`: `SYNC_ALPN`/`SYNC_ALPN_V2`
//! separation, `Tally` default/equality, `Outcome::completed_session` metric
//! projection, and `SyncError` display formatting.

use std::time::Duration;

use id_core::sync_method::SyncMethod;
use id_sync::log_sync::{
    Outcome, SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally,
};
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

#[test]
fn log_sync_constants_and_default_tally() {
    assert_eq!(SYNC_ALPN, b"/id-sync/1");
    assert_eq!(SYNC_ALPN_V2, b"/id-sync/2");
    assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));

    let tally = Tally::default();
    assert_eq!(tally.accepted, 0);
    assert_eq!(tally.duplicates, 0);
    assert_eq!(tally.held, 0);
    assert_eq!(tally.refused, 0);
    assert_eq!(tally.forks, 0);
    assert_eq!(tally.voided, 0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn outcome_completed_session_preserves_metrics_method_and_timestamp(
        is_log in any::<bool>(),
        completed_ms in any::<u64>(),
        sent_ops in any::<u32>(),
        recv_ops in any::<u32>(),
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
        let method = if is_log {
            SyncMethod::Log
        } else {
            SyncMethod::Range
        };
        let outcome = Outcome {
            method,
            received: Tally {
                accepted,
                duplicates,
                held,
                refused,
                forks,
                voided,
            },
            metrics: LogSyncMetrics {
                sent_operations: sent_ops,
                received_operations: recv_ops,
                ..LogSyncMetrics::default()
            },
        };

        let session = outcome.completed_session(completed_ms);
        prop_assert_eq!(session.completed_ms, completed_ms);
        prop_assert_eq!(session.method, method);
        prop_assert_eq!(session.sent, u64::from(sent_ops));
        prop_assert_eq!(session.received, u64::from(recv_ops));
    }

    #[test]
    fn sync_error_display_is_non_empty_and_preserves_details(
        secs in 1u64..3_600,
        detail in "[a-zA-Z0-9 _:/\-]{1,48}",
    ) {
        let errors = [
            SyncError::Timeout(Duration::from_secs(secs)),
            SyncError::Connect(detail.clone()),
            SyncError::Stream(detail.clone()),
            SyncError::Frame(detail.clone()),
            SyncError::Refused(SyncMethod::Range),
            SyncError::PullRefused,
            SyncError::Mismatch {
                requested: SyncMethod::Log,
                answered: SyncMethod::Range,
            },
            SyncError::Range(detail.clone()),
            SyncError::Store(detail.clone()),
            SyncError::LogSync(detail.clone()),
        ];

        for err in &errors {
            prop_assert!(!err.to_string().is_empty());
        }
        prop_assert!(errors[1].to_string().contains(&detail));
        prop_assert!(errors[2].to_string().contains(&detail));
        prop_assert!(errors[3].to_string().contains(&detail));
        prop_assert!(errors[7].to_string().contains(&detail));
        prop_assert!(errors[8].to_string().contains(&detail));
        prop_assert!(errors[9].to_string().contains(&detail));
    }
}
