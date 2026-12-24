//! Property-based invariants for [`id_sync::fanout_answer`] and
//! [`id_sync::announcement`] (`#11414`, `#10705`, `#4406`, `#20785`).
//!
//! Covers:
//! - `HopStatus` exact tri-partition (`is_answer`, `is_policy_exclusion`,
//!   `leaves_partial`), `FanoutCollector` hop ordering, deadline enforcement,
//!   error paths (`DuplicatePeer`, `UnknownPeer`, `AlreadyRecorded`,
//!   `StatusNeedsResponse`), `finish` vs `finish_at_limit` completeness, and
//!   JSON round-trips.
//! - `Announcement` field-cap validation, lifetime bounds, monotonic `seq`
//!   progression per `world_id`, and `SignedAnnouncement` sign/verify/expiry
//!   and wrong-key refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_TAGS, Occupancy,
    SignedAnnouncement, Subject, Visibility,
};
use id_sync::fanout_answer::{Completeness, FanoutAnswer, FanoutCollector, FanoutError, HopStatus};
use proptest::prelude::*;

fn arb_non_answer_status() -> impl Strategy<Value = HopStatus> {
    prop_oneof![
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hop_status_partition_and_fanout_completeness_invariants(
        local_items in prop::collection::vec(any::<u64>(), 0..=4),
        remote_a_items in prop::collection::vec(any::<u64>(), 0..=4),
        status_b in arb_non_answer_status(),
        local_at in 100u64..=10_000u64,
        budget_ms in 10u64..=5_000u64,
        arrive_late in any::<bool>(),
    ) {
        // Every HopStatus variant belongs to exactly one of the three classes.
        for st in [
            HopStatus::Answered,
            HopStatus::Empty,
            HopStatus::NotPermitted,
            HopStatus::Ineligible,
            HopStatus::Timeout,
            HopStatus::Unavailable,
            HopStatus::Refused,
            HopStatus::BudgetExhausted,
            HopStatus::ResultEvicted,
        ] {
            let count = u8::from(st.is_answer())
                + u8::from(st.is_policy_exclusion())
                + u8::from(st.leaves_partial());
            prop_assert_eq!(count, 1);
        }

        let deadline = local_at.saturating_add(budget_ms);

        // Local-only collector produces v1 local answer with completeness = None.
        let local_only = FanoutCollector::new(
            "local".to_owned(),
            local_items.clone(),
            local_at,
            deadline,
        )
        .finish();
        prop_assert_eq!(local_only.results, local_items.clone());
        prop_assert_eq!(local_only.completeness, None);
        prop_assert!(local_only.provenance.is_empty());
        prop_assert!(local_only.unanswered_peers.is_empty());

        // Multi-peer collector verifies duplicate/unknown/status guards & completeness.
        let mut col = FanoutCollector::new(
            "local".to_owned(),
            local_items.clone(),
            local_at,
            deadline,
        );
        col.plan("peer-a", vec!["local".to_owned(), "peer-a".to_owned()])
            .expect("peer-a plans");
        col.plan("peer-b", vec!["local".to_owned(), "peer-b".to_owned()])
            .expect("peer-b plans");
        col.plan("peer-c", vec!["local".to_owned(), "peer-c".to_owned()])
            .expect("peer-c plans");

        // Duplicate planning and unknown peer recording fail closed.
        prop_assert_eq!(
            col.plan("peer-a", vec!["local".to_owned()]),
            Err(FanoutError::DuplicatePeer("peer-a".to_owned()))
        );
        prop_assert_eq!(
            col.record_status("peer-unknown", HopStatus::Timeout, local_at),
            Err(FanoutError::UnknownPeer("peer-unknown".to_owned()))
        );
        prop_assert_eq!(
            col.record_status("peer-a", HopStatus::Answered, local_at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            col.record_status("peer-a", HopStatus::Empty, local_at),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        let a_at = if arrive_late {
            deadline
        } else {
            deadline.saturating_sub(1)
        };
        col.record_answer(
            "peer-a",
            remote_a_items.clone(),
            "sig-a".to_owned(),
            None,
            a_at,
        )
        .expect("peer-a records");

        // Recording a second time for the same peer fails closed.
        prop_assert_eq!(
            col.record_status("peer-a", HopStatus::Refused, local_at),
            Err(FanoutError::AlreadyRecorded("peer-a".to_owned()))
        );

        col.record_status("peer-b", status_b, local_at)
            .expect("peer-b records");

        // Leave peer-c unrecorded and finish normally: peer-c becomes Timeout -> Partial.
        let answer = col.finish();
        prop_assert_eq!(answer.completeness, Some(Completeness::Partial));
        prop_assert_eq!(answer.provenance.len(), 4);
        prop_assert_eq!(answer.provenance[3].status, HopStatus::Timeout);

        if arrive_late {
            prop_assert_eq!(answer.provenance[1].status, HopStatus::Timeout);
            prop_assert_eq!(answer.results.clone(), local_items);
        } else {
            let mut expected_results = local_items;
            expected_results.extend(remote_a_items);
            prop_assert_eq!(answer.results.clone(), expected_results);
        }

        // JSON round-trip preserves exact FanoutAnswer equality.
        let json = serde_json::to_string(&answer).expect("answer serializes");
        let decoded: FanoutAnswer<u64> = serde_json::from_str(&json).expect("answer deserializes");
        prop_assert_eq!(decoded, answer);
    }

    #[test]
    fn fanout_finish_at_limit_omits_unasked_remotes(
        local_items in prop::collection::vec(any::<u64>(), 1..=3),
        remote_items in prop::collection::vec(any::<u64>(), 1..=3),
        local_at in 100u64..=10_000u64,
    ) {
        let deadline = local_at.saturating_add(1_000);
        let mut col = FanoutCollector::new("local".to_owned(), local_items, local_at, deadline);
        col.plan("peer-1", vec!["local".to_owned(), "peer-1".to_owned()])
            .expect("peer-1 plans");
        col.plan("peer-2", vec!["local".to_owned(), "peer-2".to_owned()])
            .expect("peer-2 plans");

        col.record_answer(
            "peer-1",
            remote_items,
            "sig-1".to_owned(),
            None,
            local_at.saturating_add(10),
        )
        .expect("peer-1 records");

        // peer-2 was never asked; finish_at_limit omits it and reports Complete.
        let ans = col.finish_at_limit();
        prop_assert_eq!(ans.completeness, Some(Completeness::Complete));
        prop_assert_eq!(ans.provenance.len(), 2);
        prop_assert!(ans.unanswered_peers.is_empty());
    }

    #[test]
    fn announcement_sign_verify_lifetime_and_monotonic_seq_invariants(
        seed_a in 1u8..=120u8,
        seed_b in 121u8..=240u8,
        node_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..=10_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq_1 in 0u64..=1_000_000u64,
        seq_delta in 1u64..=1_000u64,
    ) {
        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);

        let ann1 = Announcement {
            world_id: key_a.verifying_key().to_bytes(),
            name: "Alpha World".to_owned(),
            description: "Valid announcement".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["coop".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(lifetime),
            seq: seq_1,
            facts_hash: None,
        };

        // Signing with wrong key fails closed.
        prop_assert!(SignedAnnouncement::sign(&key_b, ann1.clone()).is_err());

        // Signing with matching world key verifies before expiry and fails at expiry.
        let signed = SignedAnnouncement::sign(&key_a, ann1.clone()).expect("valid signs");
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(issued_at.saturating_add(lifetime)).is_err());

        // Monotonic sequence rule: strictly higher seq for same world succeeds; equal fails.
        let mut ann2 = ann1.clone();
        ann2.seq = seq_1.saturating_add(seq_delta);
        prop_assert!(ann2.accepts_after(Some(&ann1)).is_ok());
        prop_assert!(ann1.accepts_after(Some(&ann1)).is_err());
        prop_assert!(ann1.accepts_after(Some(&ann2)).is_err());

        // Different world_id fails accepts_after even with higher seq.
        let mut ann_other = ann2.clone();
        ann_other.world_id = key_b.verifying_key().to_bytes();
        prop_assert!(ann_other.accepts_after(Some(&ann1)).is_err());

        // Field-cap violations fail validate().
        let mut long_name = ann1.clone();
        long_name.name = "a".repeat(MAX_NAME_CHARS + 1);
        prop_assert!(long_name.validate().is_err());

        let mut long_desc = ann1.clone();
        long_desc.description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
        prop_assert!(long_desc.validate().is_err());

        let mut too_many_tags = ann1.clone();
        too_many_tags.tags = vec!["t".to_owned(); MAX_TAGS + 1];
        prop_assert!(too_many_tags.validate().is_err());

        let mut over_lifetime = ann1;
        over_lifetime.expires_at = issued_at.saturating_add(MAX_LIFETIME_SECONDS + 1);
        prop_assert!(over_lifetime.validate().is_err());
    }
}
