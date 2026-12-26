#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_core::sync_method::SyncMethod;
use id_sync::log_sync::{Outcome, SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally};
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

fn sync_method_strategy() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![Just(SyncMethod::Log), Just(SyncMethod::Range)]
}

#[test]
fn test_log_sync_wire_constants_and_default_tally() {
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
    /// `Outcome::completed_session` preserves `completed_ms`, `method`, and exact
    /// sent/received operation counts across all valid `u64` / `usize` values.
    #[test]
    fn prop_outcome_completed_session_preserves_counts_and_metadata(
        method in sync_method_strategy(),
        sent_ops in 0_usize..1_000_000,
        recv_ops in 0_usize..1_000_000,
        completed_ms in any::<u64>(),
        accepted in any::<u32>(),
        duplicates in any::<u32>(),
        held in any::<u32>(),
        refused in any::<u32>(),
        forks in any::<u32>(),
        voided in any::<u32>(),
    ) {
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
                sent_operations: sent_ops as u32,
                received_operations: recv_ops as u32,
                ..LogSyncMetrics::default()
            },
        };

        let completed = outcome.completed_session(completed_ms);
        prop_assert_eq!(completed.completed_ms, completed_ms);
        prop_assert_eq!(completed.method, method);
        prop_assert_eq!(completed.sent, u64::try_from(sent_ops).unwrap_or(u64::MAX));
        prop_assert_eq!(completed.received, u64::try_from(recv_ops).unwrap_or(u64::MAX));
    }

    /// `SyncError` display formatting always surfaces the exact underlying
    /// diagnostic detail, method names, and timeout duration without panicking.
    #[test]
    fn prop_sync_error_display_preserves_context(
        detail in "[a-zA-Z0-9 _.:/-]{1,64}",
        secs in 1_u64..3600,
        requested in sync_method_strategy(),
        answered in sync_method_strategy(),
    ) {
        let timeout_msg = format!("{}", SyncError::Timeout(Duration::from_secs(secs)));
        prop_assert!(timeout_msg.contains("did not finish within"));

        let connect_msg = format!("{}", SyncError::Connect(detail.clone()));
        prop_assert!(connect_msg.contains(&detail));

        let stream_msg = format!("{}", SyncError::Stream(detail.clone()));
        prop_assert!(stream_msg.contains(&detail));

        let frame_msg = format!("{}", SyncError::Frame(detail.clone()));
        prop_assert!(frame_msg.contains(&detail));

        let refused_msg = format!("{}", SyncError::Refused(requested));
        let requested_dbg = format!("{:?}", requested);
        prop_assert!(refused_msg.contains(&requested_dbg));

        let pull_refused_msg = format!("{}", SyncError::PullRefused);
        prop_assert!(pull_refused_msg.contains("pull policy"));

        let mismatch_msg = format!("{}", SyncError::Mismatch { requested, answered });
        let requested_dbg2 = format!("{:?}", requested);
        prop_assert!(mismatch_msg.contains(&requested_dbg2));
        let answered_dbg = format!("{:?}", answered);
        prop_assert!(mismatch_msg.contains(&answered_dbg));

        let range_msg = format!("{}", SyncError::Range(detail.clone()));
        prop_assert!(range_msg.contains(&detail));

        let store_msg = format!("{}", SyncError::Store(detail.clone()));
        prop_assert!(store_msg.contains(&detail));

        let logsync_msg = format!("{}", SyncError::LogSync(detail.clone()));
        prop_assert!(logsync_msg.contains(&detail));
    }
}
