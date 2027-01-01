//! Property-based audit suite for `id_sync::log_sync` (Refs #4406, #25105).
//!
//! Covers `Outcome::completed_session` boundary fidelity across `0`, `u32::MAX`,
//! and `u64::MAX`, `Tally::default` and wire ALPN/deadline invariants, and
//! panic-free `Display` / `Debug` context preservation across all `SyncError`
//! variants.

use std::time::Duration;

use id_core::sync_method::SyncMethod;
use id_sync::log_sync::{Outcome, SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally};
use p2panda_sync::protocols::LogSyncMetrics;
use proptest::prelude::*;

fn arb_sync_method() -> impl Strategy<Value = SyncMethod> {
    prop_oneof![Just(SyncMethod::Log), Just(SyncMethod::Range)]
}

#[test]
fn log_sync_constants_and_default_tally_invariants() {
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
    #[test]
    fn outcome_completed_session_preserves_boundary_counts_and_metadata(
        method in arb_sync_method(),
        sent_ops in prop_oneof![Just(0_u32), Just(u32::MAX), any::<u32>()],
        recv_ops in prop_oneof![Just(0_u32), Just(u32::MAX), any::<u32>()],
        completed_ms in prop_oneof![Just(0_u64), Just(u64::MAX), any::<u64>()],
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
                sent_operations: sent_ops,
                received_operations: recv_ops,
                ..LogSyncMetrics::default()
            },
        };

        let completed = outcome.completed_session(completed_ms);
        prop_assert_eq!(completed.completed_ms, completed_ms);
        prop_assert_eq!(completed.method, method);
        prop_assert_eq!(completed.sent, u64::from(sent_ops));
        prop_assert_eq!(completed.received, u64::from(recv_ops));
    }

    #[test]
    fn sync_error_display_and_debug_preserve_all_variant_details(
        detail in "[a-zA-Z0-9 _.:/-]{1,64}",
        secs in 0_u64..=86_400_u64,
        requested in arb_sync_method(),
        answered in arb_sync_method(),
    ) {
        let timeout_err = SyncError::Timeout(Duration::from_secs(secs));
        let timeout_rendered = format!("{timeout_err}");
        prop_assert!(timeout_rendered.contains("did not finish within"));
        let timeout_debug = format!("{timeout_err:?}");
        prop_assert!(!timeout_debug.is_empty());

        let string_variants = [
            SyncError::Connect(detail.clone()),
            SyncError::Stream(detail.clone()),
            SyncError::Frame(detail.clone()),
            SyncError::Range(detail.clone()),
            SyncError::Store(detail.clone()),
            SyncError::LogSync(detail.clone()),
        ];
        for err in &string_variants {
            let rendered = format!("{err}");
            prop_assert!(rendered.contains(&detail));
            let err_debug = format!("{err:?}");
            prop_assert!(!err_debug.is_empty());
        }

        let refused_msg = format!("{}", SyncError::Refused(requested));
        let requested_debug = format!("{requested:?}");
        prop_assert!(refused_msg.contains(&requested_debug));

        let pull_refused_msg = format!("{}", SyncError::PullRefused);
        prop_assert!(pull_refused_msg.contains("pull policy"));

        let mismatch_msg = format!("{}", SyncError::Mismatch { requested, answered });
        let requested_debug = format!("{requested:?}");
        let answered_debug = format!("{answered:?}");
        prop_assert!(mismatch_msg.contains(&requested_debug));
        prop_assert!(mismatch_msg.contains(&answered_debug));
    }
}
