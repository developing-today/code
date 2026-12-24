//! Property-based tests for `registry_view` and `fanout_answer` (Run 30).

use id_sync::fanout_answer::{
    Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus,
};
use id_sync::registry_view::{RegistryFilter, SHORT_ID_CHARS, normalized_name, query};
use proptest::prelude::*;

fn arb_hop_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
        Just(HopStatus::Answered),
        Just(HopStatus::Empty),
        Just(HopStatus::NotPermitted),
        Just(HopStatus::Ineligible),
        Just(HopStatus::Timeout),
        Just(HopStatus::Unavailable),
        Just(HopStatus::Refused),
        Just(HopStatus::BudgetExhausted),
        Just(HopStatus::ResultEvicted),
    ]
}

proptest! {
    #[test]
    fn hop_status_partition_and_json_roundtrip(status in arb_hop_status()) {
        // Every HopStatus belongs to exactly one of: answer, policy exclusion, or leaves_partial.
        let count = usize::from(status.is_answer())
            + usize::from(status.is_policy_exclusion())
            + usize::from(status.leaves_partial());
        prop_assert_eq!(count, 1);

        let encoded = serde_json::to_string(&status).expect("serialize HopStatus");
        let decoded: HopStatus = serde_json::from_str(&encoded).expect("deserialize HopStatus");
        prop_assert_eq!(decoded, status);
    }

    #[test]
    fn fanout_collector_deadline_and_completeness_invariants(
        local_items in prop::collection::vec(any::<u32>(), 0..8),
        remote_items in prop::collection::vec(any::<u32>(), 0..8),
        deadline in 100u64..10_000,
        delta in 0u64..200
    ) {
        let mut collector = FanoutCollector::new(
            "local-peer".to_owned(),
            local_items.clone(),
            10,
            deadline,
        );
        collector.plan("peer-a", vec!["peer-a".to_owned()]).expect("plan peer-a");
        prop_assert_eq!(
            collector.plan("peer-a", vec!["peer-a".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("unknown-peer", HopStatus::Timeout, 20),
            Err(FanoutError::UnknownPeer("unknown-peer".to_owned()))
        );

        let arrival = deadline.saturating_sub(50).saturating_add(delta);
        collector
            .record_answer("peer-a", remote_items.clone(), "sig-a".to_owned(), None, arrival)
            .expect("record answer");
        prop_assert_eq!(
            collector.record_status("peer-a", HopStatus::Unavailable, arrival),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );

        let answer: FanoutAnswer<u32> = collector.finish();
        if arrival >= deadline {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert_eq!(answer.results.clone(), local_items);
            prop_assert!(answer.unanswered_peers.contains(&"peer-a".to_owned()));
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert_eq!(answer.results.len(), local_items.len() + remote_items.len());
            prop_assert!(answer.unanswered_peers.is_empty());
        }

        let json = serde_json::to_string(&answer).expect("serialize FanoutAnswer");
        let parsed: FanoutAnswer<u32> = serde_json::from_str(&json).expect("deserialize FanoutAnswer");
        prop_assert_eq!(parsed, answer);
    }

    #[test]
    fn registry_view_normalized_name_is_idempotent_and_case_insensitive(
        raw in "[a-zA-Z0-9 _-]{0,48}"
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(&once, &twice);
        prop_assert_eq!(normalized_name(&raw.to_uppercase()), once);
        prop_assert_eq!(SHORT_ID_CHARS, 12);
    }

    #[test]
    fn registry_view_empty_query_roundtrips_filter_and_timestamp(
        q in "[a-z0-9 ]{0,24}",
        tag in proptest::option::of("[a-z0-9-]{1,16}"),
        now in any::<u64>()
    ) {
        let filter = RegistryFilter {
            q,
            tag,
            occupancy: None,
        };
        let view = query(&[], &filter, now);
        prop_assert_eq!(view.now, now);
        prop_assert_eq!(&view.filter, &filter);
        prop_assert!(view.lists.is_empty());
        prop_assert!(view.refused.is_empty());
        prop_assert!(view.rows.is_empty());
        prop_assert!(view.list("missing").is_none());

        let json = serde_json::to_string(&view).expect("serialize RegistryView");
        let back: id_sync::registry_view::RegistryView =
            serde_json::from_str(&json).expect("deserialize RegistryView");
        prop_assert_eq!(back, view);
    }
}
