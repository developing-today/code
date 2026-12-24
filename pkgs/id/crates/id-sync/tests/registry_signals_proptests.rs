#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::registry_signals`.
//!
//! Verifies `SignalLists::verified` deduplication and equivocation refusal,
//! `curators()` / `history()` / `relisted()` / `contested` invariants, and
//! `continuity()` ordering, span, and clock-regression detection.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::Registry;
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_announcement(
    seed: u8,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: format!("world-{seed}"),
            description: "desc".to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["tag".to_owned()],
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

fn key_bytes(seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[seed; 32])
        .verifying_key()
        .to_bytes()
}

proptest! {
    #[test]
    fn verified_deduplicates_republications_and_rejects_equivocation(
        pub_delta in 1_u64..=1_000,
        seq in 1_u64..=50,
    ) {
        let mut reg = make_registry(1, "policy-a");
        reg.include(
            make_announcement(10, seq, BASE_NOW - 100, BASE_NOW + 3_600),
            BASE_NOW - 50,
        )
        .unwrap();

        let snap_old = reg.publish(BASE_NOW).unwrap();
        let snap_new = reg.publish(BASE_NOW + pub_delta).unwrap();

        // Identical state republished at same seq with newer published_at deduplicates to newest.
        let lists = vec![snap_old, snap_new.clone()];
        let verified = SignalLists::verified(&lists).unwrap();
        let curators = verified.curators(&key_bytes(10), BASE_NOW + 10);
        prop_assert_eq!(curators.len(), 1);
        prop_assert_eq!(curators[0].published_at, BASE_NOW + pub_delta);

        // Different list signed by same registry at same seq is refused as equivocation.
        let mut forked = make_registry(1, "policy-b");
        forked
            .include(
                make_announcement(11, seq, BASE_NOW - 100, BASE_NOW + 3_600),
                BASE_NOW - 50,
            )
            .unwrap();
        let snap_fork = forked.publish(BASE_NOW + pub_delta).unwrap();
        let conflicting = vec![snap_new, snap_fork];
        prop_assert!(SignalLists::verified(&conflicting).is_err());
    }

    #[test]
    fn curators_history_relisted_and_contested_invariants(
        reason_a in "[a-z0-9 ]{1,24}",
        reason_b in "[a-z0-9 ]{1,24}",
    ) {
        let world_id = key_bytes(20);

        // Registry A: Listed -> Delisted -> Relisted.
        let mut reg_a = make_registry(2, "curated-a");
        reg_a
            .include(
                make_announcement(20, 1, BASE_NOW - 300, BASE_NOW + 3_600),
                BASE_NOW - 250,
            )
            .unwrap();
        let a1 = reg_a.publish(BASE_NOW - 200).unwrap();
        reg_a.delist(world_id, &reason_a, BASE_NOW - 150).unwrap();
        let a2 = reg_a.publish(BASE_NOW - 140).unwrap();
        reg_a
            .include(
                make_announcement(20, 2, BASE_NOW - 100, BASE_NOW + 3_600),
                BASE_NOW - 90,
            )
            .unwrap();
        let a3 = reg_a.publish(BASE_NOW - 80).unwrap();

        // Registry B: Listed -> Delisted (stays delisted).
        let mut reg_b = make_registry(3, "curated-b");
        reg_b
            .include(
                make_announcement(20, 1, BASE_NOW - 300, BASE_NOW + 3_600),
                BASE_NOW - 240,
            )
            .unwrap();
        let b1 = reg_b.publish(BASE_NOW - 190).unwrap();
        reg_b.delist(world_id, &reason_b, BASE_NOW - 120).unwrap();
        let b2 = reg_b.publish(BASE_NOW - 110).unwrap();

        let lists = vec![a3, a1, b2, a2, b1];
        let verified = SignalLists::verified(&lists).unwrap();
        let sigs = verified.signals(&world_id, BASE_NOW);

        // Only Registry A currently curates the world; contested is true because B's newest is Delisted.
        prop_assert_eq!(sigs.world_id, world_id);
        prop_assert_eq!(sigs.curators.len(), 1);
        prop_assert_eq!(sigs.curators[0].registry_key, key_bytes(2));
        prop_assert!(sigs.contested);

        let hist_a = sigs
            .history
            .iter()
            .find(|h| h.registry_key == key_bytes(2))
            .unwrap();
        prop_assert!(hist_a.relisted());
        prop_assert!(matches!(hist_a.current(), Some(HistoryState::Listed { .. })), "expected Listed");

        let hist_b = sigs
            .history
            .iter()
            .find(|h| h.registry_key == key_bytes(3))
            .unwrap();
        prop_assert!(!hist_b.relisted());
        prop_assert!(matches!(hist_b.current(), Some(HistoryState::Delisted { .. })), "expected Delisted");
    }

    #[test]
    fn continuity_links_span_and_clock_regression_invariants(
        t1 in 1_763_400_000_u64..=1_763_450_000,
        t2 in 1_763_400_000_u64..=1_763_450_000,
        t3 in 1_763_400_000_u64..=1_763_450_000,
    ) {
        let world_id = key_bytes(30);
        let mut reg = make_registry(4, "continuity");

        reg.include(make_announcement(30, 1, t1, t1 + 3_600), t1 + 1)
            .unwrap();
        let s1 = reg.publish(t1 + 2).unwrap();

        reg.include(make_announcement(30, 2, t2, t2 + 3_600), t2 + 1)
            .unwrap();
        let s2 = reg.publish(t2 + 2).unwrap();

        reg.include(make_announcement(30, 3, t3, t3 + 3_600), t3 + 1)
            .unwrap();
        let s3 = reg.publish(t3 + 2).unwrap();

        let lists = vec![s3, s1, s2];
        let verified = SignalLists::verified(&lists).unwrap();
        let cont = verified.continuity(&world_id);

        prop_assert_eq!(cont.links.len(), 3);
        prop_assert_eq!(cont.links[0].seq, 1);
        prop_assert_eq!(cont.links[1].seq, 2);
        prop_assert_eq!(cont.links[2].seq, 3);
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(3));

        let min_t = t1.min(t2).min(t3);
        let max_t = t1.max(t2).max(t3);
        prop_assert_eq!(cont.span_seconds(), max_t - min_t);

        let mut expected_regressions = Vec::new();
        if t2 < t1 {
            expected_regressions.push(2_u64);
        }
        if t3 < t2 {
            expected_regressions.push(3_u64);
        }
        prop_assert_eq!(cont.regressions, expected_regressions);
        prop_assert!(cont.conflicting_seqs.is_empty());
    }
}
