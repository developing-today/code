//! Cross-module property-based tests for `registry`, `registry_view`, and `fanout_answer`.
//!
//! Run 36 (`20261223-161531`) — producer-complete, statically audited.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::hex::hex_encode;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::registry::Registry;
use id_sync::registry_view::{
    RegistryFilter, SHORT_ID_CHARS, detail, normalized_name, query, statements,
};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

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

fn make_signed_announcement(
    seed: [u8; 32],
    name: String,
    description: String,
    tags: Vec<String>,
    occupancy: Occupancy,
    visibility: Visibility,
    issued_at: u64,
    seq: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name,
        description,
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy,
        tags,
        visibility,
        issued_at,
        expires_at: issued_at + 3600,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).expect("valid announcement")
}

proptest! {
    #[test]
    fn registry_publish_cbor_roundtrip_and_delist_tombstone(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        unlisted_seed in any::<[u8; 32]>(),
        name in "[A-Za-z][A-Za-z0-9 ]{0,20}",
        desc in "[A-Za-z0-9 .,_-]{1,32}",
        reason in "[A-Za-z0-9 .,_-]{1,40}",
        policy in "[A-Za-z0-9 .,_-]{1,48}",
        occ in arb_occupancy(),
        now in 10_000u64..100_000,
    ) {
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(reg_key, policy).expect("valid registry");

        // Unlisted worlds must be refused at inclusion.
        let unlisted = make_signed_announcement(
            unlisted_seed,
            "Private".to_owned(),
            "Not listed".to_owned(),
            vec![],
            occ,
            Visibility::Unlisted,
            now,
            1,
        );
        prop_assert!(reg.include(unlisted, now).is_err());

        // Listed world is included and survives CBOR roundtrip + verification.
        let listed = make_signed_announcement(
            world_seed,
            name,
            desc,
            vec!["alpha".to_owned()],
            occ,
            Visibility::Listed,
            now,
            1,
        );
        let world_id = listed.announcement.world_id;
        reg.include(listed, now).expect("include listed world");

        let published = reg.publish(now).expect("publish registry list");
        prop_assert!(published.verify().is_ok());
        prop_assert!(published.verify_from(&reg.registry_key()).is_ok());
        prop_assert!(published.list.entry(&world_id).is_some());
        prop_assert!(published.list.tombstone(&world_id).is_none());

        let bytes = published.to_bytes().expect("encode CBOR");
        let decoded = id_sync::registry::SignedRegistryList::from_bytes(&bytes).expect("decode CBOR");
        prop_assert_eq!(decoded, published);

        // Delisting moves world from entries to tombstones with stated reason.
        reg.delist(world_id, &reason, now + 1).expect("delist world");
        let after = reg.publish(now + 1).expect("publish after delist");
        prop_assert!(after.verify().is_ok());
        prop_assert!(after.list.entry(&world_id).is_none());
        let tomb = after.list.tombstone(&world_id).expect("tombstone present");
        prop_assert_eq!(tomb.reason.as_str(), reason.as_str());
    }

    #[test]
    fn registry_view_query_detail_and_statements_consistency(
        reg_seed in any::<[u8; 32]>(),
        world_a_seed in any::<[u8; 32]>(),
        world_b_seed in any::<[u8; 32]>(),
        name_a in "[A-Za-z][A-Za-z0-9]{1,12}",
        name_b in "[A-Za-z][A-Za-z0-9]{1,12}",
        tag_a in "[a-z]{2,8}",
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        policy in "[A-Za-z0-9 .,_-]{1,32}",
        now in 20_000u64..80_000,
    ) {
        prop_assume!(world_a_seed != world_b_seed);
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(reg_key, policy.clone()).expect("registry");

        let ann_a = make_signed_announcement(
            world_a_seed,
            name_a.clone(),
            "first world".to_owned(),
            vec![tag_a.clone()],
            occ_a,
            Visibility::Listed,
            now,
            1,
        );
        let ann_b = make_signed_announcement(
            world_b_seed,
            name_b,
            "second world".to_owned(),
            vec!["other".to_owned()],
            occ_b,
            Visibility::Listed,
            now,
            1,
        );
        let world_a_hex = hex_encode(&ann_a.announcement.world_id);
        reg.include(ann_a, now).expect("include A");
        reg.include(ann_b, now).expect("include B");
        let list = reg.publish(now).expect("publish");

        // Unfiltered query shows both worlds with full/short IDs and matching attribution count.
        let view = query(std::slice::from_ref(&list), &RegistryFilter::default(), now + 5);
        prop_assert_eq!(view.lists.len(), 1);
        prop_assert!(view.refused.is_empty());
        prop_assert_eq!(view.rows.len(), 2);
        for row in &view.rows {
            prop_assert_eq!(row.world_id.len(), 64);
            prop_assert_eq!(row.world_id_short.as_str(), &row.world_id[..SHORT_ID_CHARS]);
            prop_assert_eq!(row.attribution.len(), view.lists.len());
        }

        // Tag + occupancy filter keeps world A.
        let filt = RegistryFilter {
            q: name_a.to_lowercase(),
            tag: Some(tag_a.to_uppercase()),
            occupancy: Some(occ_a),
        };
        let filtered = query(std::slice::from_ref(&list), &filt, now + 5);
        prop_assert!(filtered.rows.iter().any(|r| r.world_id == world_a_hex));

        // normalized_name is idempotent and case-insensitive.
        let norm = normalized_name(&name_a);
        prop_assert_eq!(normalized_name(&norm), norm.clone());
        prop_assert_eq!(normalized_name(&name_a.to_uppercase()), norm);

        // detail and statements match the served list.
        let det = detail(std::slice::from_ref(&list), &world_a_hex, now + 5).expect("detail");
        prop_assert_eq!(det.rows.len(), 1);
        prop_assert_eq!(det.rows[0].world_id.as_str(), world_a_hex.as_str());

        let (stmts, refused) = statements(std::slice::from_ref(&list), now + 5);
        prop_assert!(refused.is_empty());
        prop_assert_eq!(stmts.len(), 1);
        prop_assert_eq!(stmts[0].policy.as_str(), policy.as_str());
    }

    #[test]
    fn fanout_collector_completeness_and_local_v1_compat(
        local_results in prop::collection::vec(any::<u32>(), 0..5),
        outcomes in prop::collection::vec(
            prop_oneof![
                Just(None),
                arb_non_answer_status().prop_map(Some),
            ],
            0..8,
        ),
        deadline in 10_000u64..50_000,
    ) {
        let mut collector = FanoutCollector::new(
            "local-peer".to_owned(),
            local_results.clone(),
            deadline - 100,
            deadline,
        );

        let mut expect_partial = false;
        let mut expected_unanswered = 0usize;

        for (idx, maybe_status) in outcomes.iter().enumerate() {
            let peer = format!("peer-{idx}");
            collector
                .plan(&peer, vec!["local-peer".to_owned(), peer.clone()])
                .expect("unique peer");
            match maybe_status {
                None => {
                    collector
                        .record_answer(
                            &peer,
                            vec![idx as u32],
                            format!("sig-{idx}"),
                            None,
                            deadline - 1,
                        )
                        .expect("record answer before deadline");
                }
                Some(status) => {
                    collector
                        .record_status(&peer, *status, deadline - 1)
                        .expect("record non-answer status");
                    if status.leaves_partial() {
                        expect_partial = true;
                        expected_unanswered += 1;
                    }
                }
            }
        }

        let answer = collector.finish();
        if outcomes.is_empty() {
            // Local-only v1 compatibility: completeness is None, provenance/unanswered empty.
            prop_assert!(answer.completeness.is_none());
            prop_assert!(answer.provenance.is_empty());
            prop_assert!(answer.unanswered_peers.is_empty());
            prop_assert_eq!(answer.results.clone(), local_results);
            let json = serde_json::to_string(&answer).expect("serialize local answer");
            prop_assert!(!json.contains("completeness"));
            prop_assert!(!json.contains("provenance"));
            prop_assert!(!json.contains("unanswered_peers"));
        } else {
            let expected_comp = if expect_partial {
                Completeness::Partial
            } else {
                Completeness::Complete
            };
            prop_assert_eq!(answer.completeness, Some(expected_comp));
            prop_assert_eq!(answer.provenance.len(), outcomes.len() + 1);
            prop_assert_eq!(answer.unanswered_peers.len(), expected_unanswered);
        }
    }

    #[test]
    fn fanout_collector_deadline_cutoff_and_error_guards(
        deadline in 5_000u64..20_000,
        late_offset in 0u64..1_000,
    ) {
        let mut collector: FanoutCollector<u32> =
            FanoutCollector::new("origin".to_owned(), vec![1], deadline - 50, deadline);
        collector
            .plan("p1", vec!["origin".to_owned(), "p1".to_owned()])
            .expect("plan p1");
        prop_assert_eq!(
            collector.plan("p1", vec![]),
            Err(FanoutError::DuplicatePeer("p1".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("unknown", HopStatus::Unavailable, deadline - 1),
            Err(FanoutError::UnknownPeer("unknown".to_owned()))
        );
        prop_assert_eq!(
            collector.record_status("p1", HopStatus::Answered, deadline - 1),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Answered))
        );
        prop_assert_eq!(
            collector.record_status("p1", HopStatus::Empty, deadline - 1),
            Err(FanoutError::StatusNeedsResponse(HopStatus::Empty))
        );

        // Response arriving at or after deadline is recorded as Timeout and results are dropped.
        let late_at = deadline.saturating_add(late_offset);
        collector
            .record_answer("p1", vec![99], "sig".to_owned(), None, late_at)
            .expect("late answer becomes timeout");
        prop_assert_eq!(
            collector.record_status("p1", HopStatus::Unavailable, deadline - 1),
            Err(FanoutError::AlreadyRecorded("p1".to_owned()))
        );

        let ans = collector.finish();
        prop_assert_eq!(ans.completeness, Some(Completeness::Partial));
        prop_assert_eq!(ans.results, vec![1]);
        prop_assert_eq!(ans.unanswered_peers, vec!["p1".to_owned()]);
        prop_assert_eq!(ans.provenance[1].status, HopStatus::Timeout);
    }
}
