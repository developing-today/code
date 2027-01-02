#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_sync::registry_signals`.
//!
//! Run 186 (`Gemini`, `2026-12-29T22:42:28Z`, seed `10cda1227e3baeeb`).
//! Refs #18466.

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const WORLD_KEY_BYTE: u8 = 42;

fn world_signing_key() -> SigningKey {
    SigningKey::from_bytes(&[WORLD_KEY_BYTE; 32])
}

fn world_id() -> [u8; 32] {
    world_signing_key().verifying_key().to_bytes()
}

fn make_announcement(seq: u64, issued_at: u64, expires_at: u64) -> SignedAnnouncement {
    let key = world_signing_key();
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "AuditWorld".to_owned(),
            description: "property test world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [9; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn make_registry(key_byte: u8, policy: &str) -> Registry {
    Registry::new(SigningKey::from_bytes(&[key_byte; 32]), policy).unwrap()
}

fn resign_list(mut list: SignedRegistryList, key_byte: u8) -> SignedRegistryList {
    let signing = SigningKey::from_bytes(&[key_byte; 32]);
    list.signature = signing.sign(&list.list.encode_body().unwrap()).to_bytes();
    list
}

proptest! {
    #[test]
    fn curators_order_invariant_and_expiry_boundary(
        base_time in 1_000_000u64..10_000_000u64,
        // Both registries publish by issued_at + 4; the announcement must
        // still be live while it is included and published.
        ttl in 10u64..10_000u64,
        seq in 1u64..1_000u64,
        reg_a_byte in 1u8..=10u8,
        reg_b_offset in 1u8..=10u8,
    ) {
        let reg_b_byte = reg_a_byte.wrapping_add(reg_b_offset);
        prop_assume!(reg_a_byte != reg_b_byte);

        let issued_at = base_time;
        let expires_at = base_time + ttl;

        let mut reg_a = make_registry(reg_a_byte, "policy-a");
        reg_a.include(make_announcement(seq, issued_at, expires_at), issued_at + 1).unwrap();
        let list_a = reg_a.publish(issued_at + 2).unwrap();

        let mut reg_b = make_registry(reg_b_byte, "policy-b");
        reg_b.include(make_announcement(seq, issued_at, expires_at), issued_at + 3).unwrap();
        let list_b = reg_b.publish(issued_at + 4).unwrap();

        let lists_ab = [list_a.clone(), list_b.clone()];
        let sig_ab = SignalLists::verified(&lists_ab).unwrap();
        let lists_ba = [list_b, list_a];
        let sig_ba = SignalLists::verified(&lists_ba).unwrap();

        let before_expiry = expires_at - 1;
        let curators_ab = sig_ab.curators(&world_id(), before_expiry);
        let curators_ba = sig_ba.curators(&world_id(), before_expiry);

        prop_assert_eq!(&curators_ab, &curators_ba);
        prop_assert_eq!(curators_ab.len(), 2);
        prop_assert!(curators_ab[0].registry_key < curators_ab[1].registry_key);

        // At and past expires_at, the announcement is void.
        prop_assert!(sig_ab.curators(&world_id(), expires_at).is_empty());
        prop_assert!(sig_ab.curators(&world_id(), expires_at + 1).is_empty());
    }

    #[test]
    fn history_relist_detection_and_republish_dedup(
        base_time in 1_000_000u64..10_000_000u64,
        do_relist in any::<bool>(),
        republish_delta in 1u64..500u64,
        reg_byte in 1u8..=20u8,
    ) {
        let mut reg = make_registry(reg_byte, "curated");
        reg.include(make_announcement(1, base_time, base_time + 10_000), base_time + 10).unwrap();
        let snap1_early = reg.publish(base_time + 20).unwrap();
        let snap1_late = reg.publish(base_time + 20 + republish_delta).unwrap();

        reg.delist(world_id(), "temporary hold", base_time + 1_000).unwrap();
        let snap2 = reg.publish(base_time + 1_010).unwrap();

        let mut lists = vec![snap2, snap1_early, snap1_late];
        if do_relist {
            reg.include(make_announcement(2, base_time + 2_000, base_time + 20_000), base_time + 2_010).unwrap();
            let snap3 = reg.publish(base_time + 2_020).unwrap();
            lists.push(snap3);
        }

        let signals = SignalLists::verified(&lists).unwrap();
        let history = signals.history(&world_id());
        prop_assert_eq!(history.len(), 1);
        let entry = &history[0];
        prop_assert_eq!(entry.relisted(), do_relist);

        // Republished snapshots at list_seq == 1 deduplicate to a single event with latest published_at.
        prop_assert_eq!(entry.events[0].list_seq, 1);
        prop_assert_eq!(entry.events[0].published_at, base_time + 20 + republish_delta);

        if do_relist {
            prop_assert!(matches!(entry.current(), Some(HistoryState::Listed { announcement_seq: 2, .. })), "expected Listed with announcement_seq 2");
        } else {
            prop_assert!(matches!(entry.current(), Some(HistoryState::Delisted { .. })), "expected Delisted");
        }
    }

    #[test]
    fn continuity_span_and_world_signals_consistency(
        base_time in 1_000_000u64..10_000_000u64,
        deltas in prop::collection::vec(1u64..1_000u64, 2..=5),
        reg_byte in 1u8..=20u8,
    ) {
        let mut reg = make_registry(reg_byte, "continuity-policy");
        let mut current_time = base_time;
        let mut snapshots = Vec::new();
        let mut seq = 1u64;

        for delta in &deltas {
            current_time += *delta;
            let ann = make_announcement(seq, current_time, current_time + 50_000);
            reg.include(ann, current_time + 1).unwrap();
            snapshots.push(reg.publish(current_time + 2).unwrap());
            seq += 1;
        }

        let signals = SignalLists::verified(&snapshots).unwrap();
        let continuity = signals.continuity(&world_id());
        let expected_first = base_time + deltas[0];
        let expected_last = current_time;

        prop_assert_eq!(continuity.links.len(), deltas.len());
        prop_assert!(continuity.regressions.is_empty());
        prop_assert!(continuity.conflicting_seqs.is_empty());
        prop_assert_eq!(continuity.span_seconds(), expected_last - expected_first);
        prop_assert_eq!(continuity.latest().map(|link| link.issued_at), Some(expected_last));

        let now = expected_last + 10;
        let combined = signals.signals(&world_id(), now);
        prop_assert_eq!(combined.world_id, world_id());
        prop_assert_eq!(combined.curators, signals.curators(&world_id(), now));
        prop_assert_eq!(combined.history, signals.history(&world_id()));
        prop_assert_eq!(combined.continuity, continuity);
        prop_assert!(!combined.contested);
    }

    #[test]
    fn conflicting_same_seq_and_tampered_sig_rejected(
        base_time in 1_000_000u64..10_000_000u64,
        reg_byte in 1u8..=20u8,
        flip_idx in 0usize..64usize,
    ) {
        let mut reg = make_registry(reg_byte, "policy-original");
        reg.include(make_announcement(1, base_time, base_time + 5_000), base_time + 1).unwrap();
        let snap1 = reg.publish(base_time + 2).unwrap();

        let mut forked = snap1.clone();
        forked.list.policy = "policy-mutated".to_owned();
        let forked = resign_list(forked, reg_byte);
        prop_assert!(SignalLists::verified(&[snap1.clone(), forked]).is_err());

        let mut bad_sig = snap1;
        bad_sig.signature[flip_idx] ^= 0x01;
        prop_assert!(SignalLists::verified(&[bad_sig]).is_err());
    }
}
