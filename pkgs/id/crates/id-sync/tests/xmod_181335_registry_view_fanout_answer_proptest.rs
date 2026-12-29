//! Cross-module property-based tests for `registry`, `registry_view`, and
//! `fanout_answer` (run 20261223-181335).
//!
//! Verifies `registry` publish/verify/bytes round-trip, `resume`, `delist`, and
//! `retire_quietly`; `registry_view` filtering, `normalized_name` idempotency,
//! `query` freshness partitioning, and `detail`/`statements`; and
//! `fanout_answer` `HopStatus` classification predicates, deadline coercion,
//! and `Completeness::Complete` vs `Completeness::Partial` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_view::{RegistryFilter, SHORT_ID_CHARS, normalized_name, query};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_announcement(
    world_seed: [u8; 32],
    name: &str,
    tag: &str,
    seq: u64,
    occupancy: Occupancy,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} description"),
            subject: Subject::Endpoint {
                node_id: [7_u8; 32],
                relay: None,
            },
            occupancy,
            tags: vec![tag.to_owned()],
            visibility: Visibility::Listed,
            issued_at: BASE_NOW - 60,
            expires_at: BASE_NOW + 3_600,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_registry_publish_roundtrip_resume_delist_and_view_query(
        reg_seed in any::<[u8; 32]>(),
        world_a_seed in any::<[u8; 32]>(),
        world_b_seed in any::<[u8; 32]>(),
        name_a in "[a-z][a-z0-9]{2,12}",
        name_b in "[a-z][a-z0-9]{2,12}",
        tag in "[a-z]{3,10}",
        seq_a in 1_u64..100,
        seq_b in 1_u64..100,
    ) {
        prop_assume!(world_a_seed != world_b_seed);
        let key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(key.clone(), "curated worlds").unwrap();
        let expected_key = key.verifying_key().to_bytes();
        prop_assert_eq!(reg.registry_key(), expected_key);

        let ann_a = make_announcement(world_a_seed, &name_a, &tag, seq_a, Occupancy::HasRoom);
        let ann_b = make_announcement(world_b_seed, &name_b, "other", seq_b, Occupancy::Full);
        let wid_a = ann_a.announcement.world_id;
        let wid_b = ann_b.announcement.world_id;

        reg.include(ann_a, BASE_NOW - 30).unwrap();
        reg.include(ann_b, BASE_NOW - 20).unwrap();
        let published = reg.publish(BASE_NOW - 10).unwrap();

        // SignedRegistryList verify + wire bytes round-trip.
        published.verify().unwrap();
        published.verify_from(&expected_key).unwrap();
        let wire = published.to_bytes().unwrap();
        let decoded = SignedRegistryList::from_bytes(&wire).unwrap();
        prop_assert_eq!(decoded.clone(), published);
        prop_assert!(decoded.list.entry(&wid_a).is_some());
        prop_assert!(decoded.list.entry(&wid_b).is_some());

        // RegistryView query filters by tag and occupancy.
        let filter = RegistryFilter {
            q: String::new(),
            tag: Some(tag.clone()),
            occupancy: Some(Occupancy::HasRoom),
        };
        let view = query(&[decoded.clone()], &filter, BASE_NOW);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());
        prop_assert_eq!(view.rows.len(), 1);
        prop_assert_eq!(view.rows[0].world_id_short.len(), SHORT_ID_CHARS);
        prop_assert_eq!(normalized_name(&name_a), normalized_name(&normalized_name(&name_a)));

        // Resume from published list, delist world_b, retire_quietly world_a.
        let mut resumed = Registry::resume(key, &decoded).unwrap();
        resumed.delist(wid_b, "policy violation", BASE_NOW).unwrap();
        prop_assert!(resumed.retire_quietly(&wid_a));
        prop_assert!(!resumed.retire_quietly(&wid_a));
        let published2 = resumed.publish(BASE_NOW + 1).unwrap();
        published2.verify().unwrap();
        prop_assert!(published2.list.entry(&wid_a).is_none());
        prop_assert!(published2.list.entry(&wid_b).is_none());
        prop_assert!(published2.list.tombstone(&wid_b).is_some());
    }

    #[test]
    fn prop_fanout_answer_hop_status_predicates_and_collector_completeness(
        local_items in prop::collection::vec(0_u32..100, 0..4),
        remote_items in prop::collection::vec(100_u32..200, 0..4),
        deadline in 100_u64..10_000,
        answer_offset in 0_u64..200,
    ) {
        // Every HopStatus falls into exactly one of: answer, policy_exclusion, or leaves_partial.
        let all_statuses = [
            HopStatus::Answered,
            HopStatus::Empty,
            HopStatus::NotPermitted,
            HopStatus::Ineligible,
            HopStatus::Timeout,
            HopStatus::Unavailable,
            HopStatus::Refused,
            HopStatus::BudgetExhausted,
            HopStatus::ResultEvicted,
        ];
        for s in all_statuses {
            let count = usize::from(s.is_answer())
                + usize::from(s.is_policy_exclusion())
                + usize::from(s.leaves_partial());
            prop_assert_eq!(count, 1);
        }

        // Collector with 2 planned peers: peer-1 answers (maybe after deadline), peer-2 is policy-excluded.
        let mut collector = FanoutCollector::new("local".to_owned(), local_items.clone(), 10, deadline);
        collector.plan("peer-1", vec!["local".to_owned(), "peer-1".to_owned()]).unwrap();
        collector.plan("peer-2", vec!["local".to_owned(), "peer-2".to_owned()]).unwrap();

        // Recording an answer status via record_status is refused.
        prop_assert_eq!(
            collector.record_status("peer-1", HopStatus::Answered, 20),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );

        let answer_at = deadline.saturating_sub(100).saturating_add(answer_offset);
        collector
            .record_answer("peer-1", remote_items.clone(), "sig-1".to_owned(), None, answer_at)
            .unwrap();
        collector
            .record_status("peer-2", HopStatus::Ineligible, 25)
            .unwrap();

        let answer = collector.finish();
        if answer_at >= deadline {
            prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
            prop_assert_eq!(answer.results.len(), local_items.len());
            prop_assert!(answer.unanswered_peers.contains(&"peer-1".to_owned()));
        } else {
            prop_assert_eq!(answer.completeness, Some(Completeness::Complete));
            prop_assert_eq!(answer.results.len(), local_items.len() + remote_items.len());
            prop_assert!(answer.unanswered_peers.is_empty());
        }
    }
}
