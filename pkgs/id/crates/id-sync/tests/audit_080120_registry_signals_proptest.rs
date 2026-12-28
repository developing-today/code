#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    missing_docs
)]

//! Property-based tests for `id_sync::registry_signals` (#18466, #10712).
//!
//! Covers curator expiry boundaries and republication deduplication,
//! tombstone delist/relist and contested-world detection, continuity ordering
//! and clock-regression detection, and same-seq contradiction rejection.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn world_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_announcement(
    world: &SigningKey,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        world,
        Announcement {
            world_id: world.verifying_key().to_bytes(),
            name: String::from("Harbor"),
            description: String::from("test world"),
            subject: Subject::Endpoint {
                node_id: [9_u8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec![String::from("sync")],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn make_registry(seed: u8, policy: &str) -> Registry {
    Registry::new(SigningKey::from_bytes(&[seed; 32]), policy).unwrap()
}

fn resign_list(mut list: SignedRegistryList, seed: u8) -> SignedRegistryList {
    let key = SigningKey::from_bytes(&[seed; 32]);
    list.signature = key.sign(&list.list.encode_body().unwrap()).to_bytes();
    list
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn curators_respect_expiry_boundary_and_dedupe_republish(
        world_seed in 1_u8..=40_u8,
        reg_count in 1_usize..=4_usize,
        issued_at in 1_000_000_u64..=2_000_000_u64,
        ttl in 10_u64..=10_000_u64,
    ) {
        let world = world_key(world_seed);
        let world_id = world.verifying_key().to_bytes();
        let expires_at = issued_at + ttl;
        let ann = make_announcement(&world, 1, issued_at, expires_at);

        let mut lists = Vec::new();
        for idx in 0..reg_count {
            let reg_seed = 60 + u8::try_from(idx).unwrap();
            let mut reg = make_registry(reg_seed, "open curation");
            reg.include(ann.clone(), issued_at + 1).unwrap();
            let first_pub = reg.publish(issued_at + 2).unwrap();
            let repub = reg.publish(issued_at + 5).unwrap();
            lists.push(first_pub);
            lists.push(repub);
        }

        let signals = SignalLists::verified(&lists).unwrap();
        let live = signals.curators(&world_id, expires_at - 1);
        prop_assert_eq!(live.len(), reg_count);
        for pair in live.windows(2) {
            prop_assert!(pair[0].registry_key < pair[1].registry_key);
        }
        for inclusion in &live {
            prop_assert_eq!(inclusion.published_at, issued_at + 5);
        }

        prop_assert!(signals.curators(&world_id, expires_at).is_empty());
        prop_assert!(signals.curators(&world_id, expires_at + 1).is_empty());
    }

    #[test]
    fn history_delist_relist_and_contested_flag(
        world_seed in 1_u8..=40_u8,
        base_ts in 1_000_000_u64..=2_000_000_u64,
    ) {
        let world = world_key(world_seed);
        let world_id = world.verifying_key().to_bytes();
        let expires_at = base_ts + 10_000;

        // Registry A: Listed -> Delisted -> Listed (relisted == true).
        let mut reg_a = make_registry(81, "policy-a");
        reg_a
            .include(make_announcement(&world, 1, base_ts, expires_at), base_ts + 1)
            .unwrap();
        let a1 = reg_a.publish(base_ts + 2).unwrap();
        reg_a.delist(world_id, "temporary hold", base_ts + 10).unwrap();
        let a2 = reg_a.publish(base_ts + 11).unwrap();
        reg_a
            .include(make_announcement(&world, 2, base_ts + 20, expires_at), base_ts + 21)
            .unwrap();
        let a3 = reg_a.publish(base_ts + 22).unwrap();

        let relist_lists = vec![a3.clone(), a1.clone(), a2.clone()];
        let relist_signals = SignalLists::verified(&relist_lists).unwrap();
        let hist = relist_signals.history(&world_id);
        prop_assert_eq!(hist.len(), 1);
        prop_assert_eq!(hist[0].events.len(), 3);
        prop_assert!(hist[0].relisted());
        prop_assert!(matches!(hist[0].current(), Some(HistoryState::Listed { .. })), "expected Listed history state");

        // Contested: Registry A delisted (newest = a2) while Registry B includes.
        let mut reg_b = make_registry(82, "policy-b");
        reg_b
            .include(make_announcement(&world, 1, base_ts, expires_at), base_ts + 1)
            .unwrap();
        let b1 = reg_b.publish(base_ts + 12).unwrap();

        let contested_lists = vec![a1, a2, b1.clone()];
        let contested_ws = SignalLists::verified(&contested_lists)
            .unwrap()
            .signals(&world_id, base_ts + 100);
        prop_assert!(contested_ws.contested);
        prop_assert_eq!(contested_ws.curators.len(), 1);

        // Uncontested when both include (a3 + b1).
        let uncontested_lists = vec![a3, b1];
        let uncontested_ws = SignalLists::verified(&uncontested_lists)
            .unwrap()
            .signals(&world_id, base_ts + 100);
        prop_assert!(!uncontested_ws.contested);
        prop_assert_eq!(uncontested_ws.curators.len(), 2);
    }

    #[test]
    fn continuity_orders_seqs_detects_regressions_and_rejects_same_seq_fork(
        world_seed in 1_u8..=40_u8,
        timestamps in prop::collection::vec(1_000_000_u64..=1_005_000_u64, 2..=5),
    ) {
        let world = world_key(world_seed);
        let world_id = world.verifying_key().to_bytes();
        let mut reg = make_registry(91, "continuity-policy");

        let mut lists = Vec::with_capacity(timestamps.len());
        for (idx, &ts) in timestamps.iter().enumerate() {
            let seq = u64::try_from(idx + 1).unwrap();
            let ann = make_announcement(&world, seq, ts, ts + 20_000);
            reg.include(ann, ts + 1).unwrap();
            lists.push(reg.publish(ts + 2).unwrap());
        }

        // Contradictory list at same seq must be rejected.
        let mut forked = lists[0].clone();
        forked.list.policy = String::from("conflicting policy");
        let forked = resign_list(forked, 91);
        prop_assert!(SignalLists::verified(&[lists[0].clone(), forked]).is_err());

        let signals = SignalLists::verified(&lists).unwrap();
        let continuity = signals.continuity(&world_id);
        prop_assert_eq!(continuity.links.len(), timestamps.len());
        prop_assert!(continuity.conflicting_seqs.is_empty());

        let expected_regressions: Vec<u64> = timestamps
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| pair[1] < pair[0])
            .map(|(idx, _)| u64::try_from(idx + 2).unwrap())
            .collect();
        prop_assert_eq!(continuity.regressions.clone(), expected_regressions);

        let min_ts = *timestamps.iter().min().unwrap();
        let max_ts = *timestamps.iter().max().unwrap();
        prop_assert_eq!(continuity.span_seconds(), max_ts - min_ts);
        prop_assert_eq!(
            continuity.latest().map(|link| link.seq),
            Some(u64::try_from(timestamps.len()).unwrap())
        );
    }
}
