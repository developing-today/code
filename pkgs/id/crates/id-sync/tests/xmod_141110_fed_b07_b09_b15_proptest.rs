//! Cross-module property-based tests for `b07_conflict_report`,
//! `b09_anti_entropy`, and `b15_peer_priority` (Run 34, 20261223-141110).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b07_conflict_report::{
    VERSION_DOMAIN, VersionHeader, conflict_key,
};
use id_sync::federation::slices::b09_anti_entropy::{Inventory, diverged_objects, divergence};
use id_sync::federation::slices::b15_peer_priority::{
    Answer, Next, RemoteEntry, RoutingAdvice, Search, SearchError, SkipReason, Source, StopReason,
    plan,
};
use id_sync::federation::slices::b20_request_identity::RequestId;
use id_sync::federation::slices::b31_peer_classes::{PeerClass, PeerPolicy};
use proptest::prelude::*;

fn make_policy(
    peer_id: &str,
    class: PeerClass,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::new(),
        relay_granted: false,
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `VersionHeader::encode` canonicalizes and deduplicates parents,
    /// round-trips cleanly via `decode`, and rejects corrupted domains,
    /// invalid `resolves` tags, and truncated payloads.
    #[test]
    fn b07_version_header_encode_decode_roundtrip_and_corruption(
        object_id in any::<[u8; 32]>(),
        resolves in prop::option::of(any::<[u8; 32]>()),
        parents in prop::collection::vec(any::<[u8; 32]>(), 0..8),
        body in prop::collection::vec(any::<u8>(), 0..64),
        bad_tag in 2u8..=u8::MAX,
    ) {
        let header = VersionHeader {
            object_id,
            resolves,
            parents: parents.clone(),
            body: body.clone(),
        };
        let encoded = header.encode();
        let decoded = VersionHeader::decode(&encoded).expect("canonical encoding decodes");

        let expected_parents: Vec<[u8; 32]> = parents
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        prop_assert_eq!(decoded.object_id, object_id);
        prop_assert_eq!(decoded.resolves, resolves);
        prop_assert_eq!(decoded.parents, expected_parents);
        prop_assert_eq!(decoded.body.clone(), body);

        // Wrong domain prefix must fail.
        let mut wrong_domain = encoded.clone();
        wrong_domain[0] ^= 0xFF;
        prop_assert_eq!(VersionHeader::decode(&wrong_domain), None);

        // Invalid resolves tag must fail.
        let tag_offset = VERSION_DOMAIN.len() + 32;
        let mut wrong_tag = encoded.clone();
        wrong_tag[tag_offset] = bad_tag;
        prop_assert_eq!(VersionHeader::decode(&wrong_tag), None);

        // Any truncation before the body starts must fail.
        let header_prefix_len = encoded.len() - decoded.body.len();
        if header_prefix_len > 0 {
            prop_assert_eq!(VersionHeader::decode(&encoded[..header_prefix_len - 1]), None);
        }
    }

    /// `b07_conflict_report::conflict_key` is invariant under permutations and
    /// duplicate `EventId` entries.
    #[test]
    fn b07_conflict_key_order_and_duplicate_invariance(
        ids in prop::collection::vec(any::<[u8; 32]>(), 1..10),
    ) {
        let k_orig = conflict_key(&ids);
        let mut rev = ids.clone();
        rev.reverse();
        prop_assert_eq!(k_orig, conflict_key(&rev));

        let mut doubled = ids.clone();
        doubled.extend_from_slice(&ids);
        prop_assert_eq!(k_orig, conflict_key(&doubled));

        let mut sorted_dedup = ids;
        sorted_dedup.sort();
        sorted_dedup.dedup();
        prop_assert_eq!(k_orig, conflict_key(&sorted_dedup));
    }

    /// `b09_anti_entropy::Inventory` summary, `diverged_objects`, and
    /// `divergence` are reflexive (zero divergence against self) and symmetric
    /// (`missing_local` on `(a, b)` equals `missing_remote` on `(b, a)`).
    #[test]
    fn b09_inventory_summary_and_divergence_symmetry(
        a_entries in prop::collection::vec((any::<[u8; 32]>(), prop::collection::btree_set(any::<[u8; 32]>(), 1..5)), 0..6),
        b_entries in prop::collection::vec((any::<[u8; 32]>(), prop::collection::btree_set(any::<[u8; 32]>(), 1..5)), 0..6),
    ) {
        let mut a_map: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for (obj, vers) in a_entries {
            a_map.entry(obj).or_default().extend(vers);
        }
        let mut b_map: BTreeMap<[u8; 32], BTreeSet<[u8; 32]>> = BTreeMap::new();
        for (obj, vers) in b_entries {
            b_map.entry(obj).or_default().extend(vers);
        }

        let inv_a = Inventory::from_object_versions(a_map.clone());
        let inv_b = Inventory::from_object_versions(b_map.clone());

        prop_assert!(divergence(&inv_a, &inv_a).is_empty());
        prop_assert!(diverged_objects(&inv_a.summary(), &inv_a.summary()).is_empty());

        let div_ab = divergence(&inv_a, &inv_b);
        let div_ba = divergence(&inv_b, &inv_a);
        prop_assert_eq!(div_ab.len(), div_ba.len());
        for (ab, ba) in div_ab.iter().zip(div_ba.iter()) {
            prop_assert_eq!(ab.object_id, ba.object_id);
            prop_assert_eq!(&ab.missing_local, &ba.missing_remote);
            prop_assert_eq!(&ab.missing_remote, &ba.missing_local);
        }
    }

    /// `b15_peer_priority::plan` orders eligible peers by `(down, priority, position)`,
    /// records exact `SkipReason`s, and `Search` enforces local-first,
    /// remote-answer matching, and clean termination.
    #[test]
    fn b15_plan_and_search_state_machine_invariants(
        req_bytes in any::<[u8; 32]>(),
        priorities in prop::collection::vec(0u32..50, 1..6),
        down_flags in prop::collection::vec(any::<bool>(), 1..6),
        now in 100u64..1_000,
    ) {
        let count = priorities.len().min(down_flags.len());
        let mut remotes = Vec::new();
        let mut policies = BTreeMap::new();
        let mut disabled = BTreeSet::new();
        let mut advice = RoutingAdvice::default();

        for i in 0..count {
            let pid = format!("peer-{i}");
            remotes.push(RemoteEntry {
                peer_id: pid.clone(),
                priority: priorities[i],
            });
            policies.insert(
                pid.clone(),
                make_policy(&pid, PeerClass::AcceptSignedFrom, Some(50), Some(2_000)),
            );
            if down_flags[i] {
                advice.down.insert(pid);
            }
        }
        // Add one duplicate, one send-only, one disabled, and one policy-missing peer.
        remotes.push(RemoteEntry {
            peer_id: "peer-0".to_owned(),
            priority: 0,
        });
        remotes.push(RemoteEntry {
            peer_id: "send-only".to_owned(),
            priority: 0,
        });
        policies.insert(
            "send-only".to_owned(),
            make_policy("send-only", PeerClass::SendOnly, None, None),
        );
        remotes.push(RemoteEntry {
            peer_id: "disabled-peer".to_owned(),
            priority: 0,
        });
        policies.insert(
            "disabled-peer".to_owned(),
            make_policy("disabled-peer", PeerClass::FullyTrusted, None, None),
        );
        disabled.insert("disabled-peer".to_owned());
        remotes.push(RemoteEntry {
            peer_id: "no-policy".to_owned(),
            priority: 0,
        });

        let p = plan(
            RequestId(req_bytes),
            &remotes,
            &policies,
            &disabled,
            Some(&advice),
            now,
        );
        prop_assert_eq!(p.order.len(), count);
        prop_assert_eq!(p.skipped.len(), 4);
        prop_assert!(p.skipped.contains(&("peer-0".to_owned(), SkipReason::DuplicateEntry)));
        prop_assert!(p.skipped.contains(&("send-only".to_owned(), SkipReason::ClassForbidsQuery)));
        prop_assert!(p.skipped.contains(&("disabled-peer".to_owned(), SkipReason::Disabled)));
        prop_assert!(p.skipped.contains(&("no-policy".to_owned(), SkipReason::NoPolicy)));

        // Non-down peers must all precede down peers.
        let mut seen_down = false;
        for pid in &p.order {
            let is_down = advice.down.contains(pid);
            if is_down {
                seen_down = true;
            } else {
                prop_assert!(!seen_down);
            }
        }

        // Drive Search state machine through local-first and remote exhaustion.
        let mut search = Search::new(p.clone(), 10, true, now + 100);
        prop_assert_eq!(search.next(now), Err(SearchError::LocalNotFirst));
        prop_assert_eq!(search.record_local(Answer::NotFound), Ok(()));
        prop_assert_eq!(
            search.record_local(Answer::NotFound),
            Err(SearchError::LocalAlreadyAnswered)
        );
        prop_assert_eq!(
            search.record_remote("unasked", Answer::NotFound),
            Err(SearchError::NotAsked)
        );

        let mut asked = Vec::new();
        loop {
            match search.next(now).expect("next succeeds after local") {
                Next::Ask(peer) => {
                    // Repeated next() before answer returns the same peer.
                    prop_assert_eq!(search.next(now), Ok(Next::Ask(peer.clone())));
                    let mut found = BTreeSet::new();
                    found.insert([asked.len() as u8; 32]);
                    prop_assert_eq!(search.record_remote(&peer, Answer::Found(found)), Ok(()));
                    asked.push(peer);
                }
                Next::Stop(reason) => {
                    prop_assert_eq!(reason, StopReason::Exhausted);
                    break;
                }
            }
        }
        prop_assert_eq!(asked, p.order.clone());
        let outcome = search.outcome();
        prop_assert!(outcome.local_not_found);
        prop_assert!(outcome.not_asked.is_empty());
        prop_assert_eq!(outcome.stopped, Some(StopReason::Exhausted));
        for (idx, pid) in p.order.iter().enumerate() {
            let sources = outcome
                .results
                .get(&[idx as u8; 32])
                .expect("result absorbed");
            prop_assert!(sources.contains(&Source::Remote(pid.clone())));
        }
    }
}
