//! Property-based tests spanning `hosted_graph_sync`, `fanout_answer`,
//! and `host` (`id-sync`, Wave 2).

use id_sync::fanout_answer::{Completeness, FanoutCollector, HopStatus};
use id_sync::host::{Availability, EnvelopeReceived};
use id_sync::hosted_graph_sync::HostedGraphSyncCoordinator;
use proptest::prelude::*;

#[path = "support/property.rs"]
mod property;
use property::failed;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn hosted_graph_sync_commit_queue_and_summary_invariants(
        item_a in "[a-z0-9-]{1,16}",
        item_b in "[a-z0-9-]{1,16}",
        bytes_a in prop::collection::vec(any::<u8>(), 1..64),
        bytes_b in prop::collection::vec(any::<u8>(), 1..64),
        now_ms in 1_u64..1_000_000,
    ) {
        prop_assume!(item_a != item_b);
        let mut coord = HostedGraphSyncCoordinator::new("bind-1", "https://hosted.example");
        prop_assert_eq!(coord.binding_id(), "bind-1");
        prop_assert_eq!(coord.hosted_url(), "https://hosted.example");
        prop_assert_eq!(coord.pending_count(), 0);

        let r1 = coord.record_local_commit(item_a.clone(), bytes_a, now_ms);
        let r1_again = coord.record_local_commit(item_a.clone(), vec![0xff], now_ms + 1);
        prop_assert_eq!(r1.item_id, r1_again.item_id);
        prop_assert_eq!(r1.state, r1_again.state);

        let queued = coord.queue_for_sync(&item_a, now_ms + 2);
        prop_assert!(queued.is_some());

        let _ = coord.commit_and_queue(item_b.clone(), bytes_b, now_ms + 3);
        prop_assert_eq!(coord.all_custody().len(), 2);
        prop_assert!(coord.custody_of(&item_a).is_some());
        prop_assert!(coord.custody_of(&item_b).is_some());
        let summary = coord.summary();
        prop_assert!(summary.pending >= 1);
    }

    #[test]
    fn fanout_collector_completeness_and_host_availability(
        local_items in prop::collection::vec(any::<u32>(), 0..8),
        remote_items in prop::collection::vec(any::<u32>(), 0..8),
        t0 in 1_u64..10_000,
        val in any::<u64>(),
    ) {
        let mut ok_collector =
            FanoutCollector::new("local".to_owned(), local_items.clone(), t0, t0 + 100);
        ok_collector
            .plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()])
            .map_err(failed("plan peer-a"))?;
        ok_collector
            .record_answer("peer-a", remote_items, "sig-peer-a".to_owned(), None, t0 + 10)
            .map_err(failed("record answer"))?;
        let complete = ok_collector.finish();
        prop_assert_eq!(complete.completeness, Some(Completeness::Complete));

        let mut partial_collector =
            FanoutCollector::new("local".to_owned(), local_items, t0, t0 + 100);
        partial_collector
            .plan("peer-b", vec!["local".to_owned(), "peer-b".to_owned()])
            .map_err(failed("plan peer-b"))?;
        partial_collector
            .record_status("peer-b", HopStatus::Timeout, t0 + 100)
            .map_err(failed("record timeout"))?;
        let partial = partial_collector.finish();
        prop_assert_eq!(partial.completeness, Some(Completeness::Partial));
        prop_assert!(HopStatus::Timeout.leaves_partial());
        prop_assert!(HopStatus::Answered.is_answer());
        prop_assert!(HopStatus::Ineligible.is_policy_exclusion());

        let avail = Availability::Available(val);
        prop_assert!(avail.is_available());
        prop_assert!(!avail.is_busy());
        prop_assert_eq!(avail.map(|x| x.wrapping_add(1)).into_option(), Some(val.wrapping_add(1)));

        let busy: Availability<u64> = Availability::Busy;
        prop_assert!(busy.is_busy());
        prop_assert_eq!(busy.into_option(), None);

        prop_assert!(EnvelopeReceived::Applied.is_applied());
        prop_assert!(EnvelopeReceived::Duplicate.is_duplicate());
    }
}
