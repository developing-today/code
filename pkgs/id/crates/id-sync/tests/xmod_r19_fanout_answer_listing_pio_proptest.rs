//! Cross-module property-based tests for `fanout_answer`, `listing`, and `pio`
//! (Refs #6287, #9111, #10249, #10279, #11414, #18855, #21531).

#![expect(clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::fanout_answer::{Completeness, FanoutCollector, FanoutError, HopStatus};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::pio::{Interest, PioAnnouncement, bind_hash, overlap, read_cap_hash, reconcile};
use proptest::prelude::*;

fn status_from_idx(idx: u8) -> HopStatus {
    match idx % 9 {
        0 => HopStatus::Answered,
        1 => HopStatus::Empty,
        2 => HopStatus::NotPermitted,
        3 => HopStatus::Ineligible,
        4 => HopStatus::Timeout,
        5 => HopStatus::Unavailable,
        6 => HopStatus::Refused,
        7 => HopStatus::BudgetExhausted,
        _ => HopStatus::ResultEvicted,
    }
}

proptest! {
    #[test]
    fn fanout_collector_completeness_provenance_and_deadline(
        local_results in prop::collection::vec(any::<u32>(), 0..4),
        remote_specs in prop::collection::vec((0u8..9, any::<bool>()), 1..6),
        deadline in 1_000u64..100_000,
    ) {
        let mut collector = FanoutCollector::new(
            "local-peer".to_owned(),
            local_results.clone(),
            500,
            deadline,
        );

        let mut expected_partial = false;
        let mut expected_unanswered = Vec::new();
        let mut expected_results = local_results;

        for (i, (status_idx, late)) in remote_specs.iter().enumerate() {
            let peer_id = format!("peer-{i}");
            collector
                .plan(&peer_id, vec![peer_id.clone()])
                .expect("unique peer plans cleanly");
            // Duplicate plan must fail with DuplicatePeer.
            prop_assert_eq!(
                collector.plan(&peer_id, vec![peer_id.clone()]),
                Err(FanoutError::DuplicatePeer(peer_id.clone()))
            );

            let status = status_from_idx(*status_idx);
            if status.is_answer() {
                // record_status must refuse answer statuses.
                prop_assert_eq!(
                    collector.record_status(&peer_id, status, 600),
                    Err(FanoutError::StatusNeedsResponse(status))
                );
                let at = if *late { deadline } else { deadline - 1 };
                let payload = if status == HopStatus::Answered {
                    vec![i as u32 + 100]
                } else {
                    Vec::new()
                };
                collector
                    .record_answer(&peer_id, payload.clone(), format!("sig-{i}"), None, at)
                    .expect("record_answer succeeds");
                if *late {
                    expected_partial = true;
                    expected_unanswered.push(peer_id.clone());
                } else {
                    expected_results.extend(payload);
                }
            } else {
                collector
                    .record_status(&peer_id, status, deadline - 1)
                    .expect("record_status succeeds");
                if status.leaves_partial() {
                    expected_partial = true;
                    expected_unanswered.push(peer_id.clone());
                }
            }

            // Re-recording the same peer must fail with AlreadyRecorded.
            prop_assert_eq!(
                collector.record_status(&peer_id, HopStatus::Timeout, deadline),
                Err(FanoutError::AlreadyRecorded(peer_id))
            );
        }

        // Unknown peer must fail with UnknownPeer.
        prop_assert_eq!(
            collector.record_status("unknown-peer", HopStatus::Unavailable, deadline),
            Err(FanoutError::UnknownPeer("unknown-peer".to_owned()))
        );

        let answer = collector.finish();
        prop_assert_eq!(answer.results, expected_results);
        prop_assert_eq!(answer.unanswered_peers, expected_unanswered);
        prop_assert_eq!(answer.provenance.len(), remote_specs.len() + 1);
        prop_assert_eq!(answer.provenance[0].hop_index, 0);
        prop_assert_eq!(
            answer.completeness,
            Some(if expected_partial {
                Completeness::Partial
            } else {
                Completeness::Complete
            })
        );
    }

    #[test]
    fn listing_verify_enforces_visibility_expiry_and_facts_binding(
        key_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,24}",
        issued_at in 1_000u64..100_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in any::<u64>(),
        listed in any::<bool>(),
        is_app in any::<bool>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let world_id = signing_key.verifying_key().to_bytes();
        let expires_at = issued_at + lifetime;
        let visibility = if listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let subject = if is_app {
            Subject::Program { content_hash }
        } else {
            Subject::Endpoint {
                node_id,
                relay: None,
            }
        };

        let ann = Announcement {
            world_id,
            name: name.clone(),
            description: "property test announcement".to_owned(),
            subject: subject.clone(),
            occupancy: Occupancy::HasRoom,
            tags: vec!["proptest".to_owned()],
            visibility,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        };
        let signed = SignedAnnouncement::sign(&signing_key, ann).expect("valid announcement signs");

        // Direct lookup always succeeds while within [issued_at, expires_at).
        let direct = verify_listing(&signed, None, ListingSource::Direct, issued_at)
            .expect("direct unbound listing verifies");
        prop_assert_eq!(direct.world_id(), world_id);
        prop_assert_eq!(direct.operator(), None);
        prop_assert_eq!(direct.facts, ListingFacts::Unbound);
        if is_app {
            prop_assert_eq!(direct.subject, ListingSubject::App { content_hash });
        } else {
            prop_assert_eq!(direct.subject, ListingSubject::World { node_id });
        }

        // Registry lookup requires Visibility::Listed.
        let reg_res = verify_listing(&signed, None, ListingSource::Registry, issued_at);
        if listed {
            prop_assert!(reg_res.is_ok());
        } else {
            prop_assert_eq!(reg_res, Err(ListingRefusal::UnlistedInRegistry));
            prop_assert_eq!(ListingRefusal::UnlistedInRegistry.code(), "listing.unlisted_in_registry");
        }

        // Expired announcement must be refused.
        prop_assert!(matches!(
            verify_listing(&signed, None, ListingSource::Direct, expires_at + 1),
            Err(ListingRefusal::Announcement(_))
        ));

        // Binding a facts_hash with no supplied facts must fail with FactsOnApp (apps) or FactsMissing (worlds).
        let ann_with_facts = Announcement {
            world_id,
            name,
            description: "bound facts announcement".to_owned(),
            subject,
            occupancy: Occupancy::NearFull,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq: seq.wrapping_add(1),
            facts_hash: Some([0xab; 32]),
        };
        let signed_bound = SignedAnnouncement::sign(&signing_key, ann_with_facts)
            .expect("bound announcement signs");
        let bound_res = verify_listing(&signed_bound, None, ListingSource::Direct, issued_at);
        if is_app {
            prop_assert_eq!(bound_res, Err(ListingRefusal::FactsOnApp));
        } else {
            prop_assert_eq!(bound_res, Err(ListingRefusal::FactsMissing));
        }
    }

    #[test]
    fn pio_overlap_filters_by_epoch_and_preserves_sorted_unique_binds(
        ns in "[a-z]{1,8}",
        topic_a in "[a-z]{1,8}",
        topic_b in "[a-z]{1,8}",
        cap_bytes in prop::collection::vec(any::<u8>(), 1..32),
        epoch in 0u64..10_000,
    ) {
        let cap_hash = read_cap_hash(&cap_bytes);
        prop_assert_eq!(cap_hash, read_cap_hash(&cap_bytes));

        let interest_a = Interest {
            namespace: ns.clone(),
            topic: topic_a,
        };
        let interest_b = Interest {
            namespace: ns,
            topic: topic_b,
        };
        let bind_a = bind_hash(&interest_a, &cap_hash);
        let ann_match = PioAnnouncement::new(&interest_a, &cap_hash, epoch);
        let ann_dup = PioAnnouncement::new(&interest_a, &cap_hash, epoch);
        let ann_wrong_epoch = PioAnnouncement::new(&interest_b, &cap_hash, epoch.wrapping_add(1));

        let shared = overlap(
            &[(interest_a, cap_hash), (interest_b, cap_hash)],
            &[ann_match, ann_dup, ann_wrong_epoch],
            epoch,
        );
        prop_assert_eq!(shared, vec![bind_a]);
    }

    #[test]
    fn pio_reconcile_computes_exact_symmetric_difference(
        local_vec in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        remote_vec in prop::collection::vec(any::<[u8; 32]>(), 0..24),
        leaf_size in 1u64..=16,
    ) {
        let local: BTreeSet<[u8; 32]> = local_vec.into_iter().collect();
        let remote: BTreeSet<[u8; 32]> = remote_vec.into_iter().collect();

        let rec = reconcile(&local, &remote, leaf_size);
        let expected_only_local: BTreeSet<[u8; 32]> = local.difference(&remote).copied().collect();
        let expected_only_remote: BTreeSet<[u8; 32]> = remote.difference(&local).copied().collect();

        prop_assert_eq!(rec.only_local, expected_only_local);
        prop_assert_eq!(rec.only_remote, expected_only_remote);
        prop_assert!(rec.rounds >= 1);
        if local == remote {
            prop_assert_eq!(rec.rounds, 1);
        }
    }
}
