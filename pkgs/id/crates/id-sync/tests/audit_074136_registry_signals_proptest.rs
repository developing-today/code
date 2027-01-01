//! Property-based tests for `registry_signals` verified snapshot grouping,
//! curator inclusion, tombstone/relist history, continuity regressions/conflicts,
//! and announcement text invariance.
//!
//! Run 171 audit batch (`id-sync-audit-074136-registry-signals-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn make_signed_announcement(
    world_key: &SigningKey,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    description: &str,
) -> SignedAnnouncement {
    SignedAnnouncement::sign(
        world_key,
        Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [8; 32],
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

fn resign_list(mut list: SignedRegistryList, signing: &SigningKey) -> SignedRegistryList {
    list.signature = signing.sign(&list.list.encode_body().unwrap()).to_bytes();
    list
}

proptest! {
    #[test]
    fn prop_curators_respects_expiry_and_excludes_delisted_newest_snapshot(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        now in 1_700_000_000u64..1_800_000_000,
        ttl in 100u64..10_000,
        seq_a in 1u64..100,
        seq_b in 1u64..100,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_a_key = SigningKey::from_bytes(&reg_a_seed);
        let reg_b_key = SigningKey::from_bytes(&reg_b_seed);
        let reg_b_vk = reg_b_key.verifying_key().to_bytes();

        let mut reg_a = Registry::new(reg_a_key, "policy-a").unwrap();
        reg_a
            .include(
                make_signed_announcement(&world_key, seq_a, now - 100, now + ttl, "quiet"),
                now - 90,
            )
            .unwrap();
        let a_old = reg_a.publish(now - 80).unwrap();
        reg_a.delist(world_id, "off-topic", now - 70).unwrap();
        let a_new = reg_a.publish(now - 60).unwrap();

        let mut reg_b = Registry::new(reg_b_key, "policy-b").unwrap();
        reg_b
            .include(
                make_signed_announcement(&world_key, seq_b, now - 50, now + ttl, "quiet"),
                now - 40,
            )
            .unwrap();
        let b_list = reg_b.publish(now - 30).unwrap();

        let lists = vec![a_old, a_new, b_list];
        let verified = SignalLists::verified(&lists).unwrap();
        let signals = verified.signals(&world_id, now);

        prop_assert_eq!(signals.curators.len(), 1);
        prop_assert_eq!(signals.curators[0].registry_key, reg_b_vk);
        prop_assert!(signals.contested);
        prop_assert_eq!(signals.history.len(), 2);

        // At exact expiry boundary, curator inclusion becomes empty
        prop_assert!(verified.curators(&world_id, now + ttl).is_empty());
    }

    #[test]
    fn prop_history_dedupes_republishes_and_tracks_relist(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        reason in "[a-z ]{1,16}",
        now in 1_700_000_000u64..1_800_000_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(reg_key, "policy").unwrap();

        reg.include(
            make_signed_announcement(&world_key, 1, now - 500, now + 3_600, "v1"),
            now - 490,
        )
        .unwrap();
        let s1 = reg.publish(now - 480).unwrap();
        let s1_again = reg.publish(now - 470).unwrap();

        reg.delist(world_id, &reason, now - 400).unwrap();
        let s2 = reg.publish(now - 390).unwrap();

        reg.include(
            make_signed_announcement(&world_key, 2, now - 300, now + 3_600, "v2"),
            now - 290,
        )
        .unwrap();
        let s3 = reg.publish(now - 280).unwrap();

        let lists = vec![s3, s1.clone(), s1_again, s1, s2];
        let verified = SignalLists::verified(&lists).unwrap();
        let history = verified.history(&world_id);

        prop_assert_eq!(history.len(), 1);
        prop_assert_eq!(history[0].events.len(), 3);
        prop_assert_eq!(history[0].events[0].published_at, now - 470);
        prop_assert!(history[0].relisted());
        prop_assert!(matches!(
            history[0].current(),
            Some(HistoryState::Listed {
                announcement_seq: 2,
                ..
            })
        ), "expected Listed with announcement_seq 2");
    }

    #[test]
    fn prop_continuity_sorts_by_seq_and_detects_regressions(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        s1 in 1u64..100,
        d2 in 1u64..100,
        d3 in 1u64..100,
        t1 in 1_700_000_000u64..1_700_500_000,
        t2 in 1_700_000_000u64..1_700_500_000,
        t3 in 1_700_000_000u64..1_700_500_000,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let mut reg = Registry::new(reg_key, "policy").unwrap();

        let seq1 = s1;
        let seq2 = s1 + d2;
        let seq3 = seq2 + d3;
        // Production caps announcement lifetime at MAX_LIFETIME_SECONDS
        // (604800, announcement.rs:34, validated at :168-174) and
        // Registry::include rejects announcements expired at `now`
        // (verify_at), so the whole scenario is anchored inside one
        // max-lifetime window: issued in [1_700_000_000, 1_700_500_000),
        // registry clock just after, expiry 1_700_600_000 (lifetime
        // 100_000..=600_000 for every draw). Assertions unchanged.
        let exp = 1_700_600_000;

        reg.include(make_signed_announcement(&world_key, seq1, t1, exp, "a"), 1_700_500_001)
            .unwrap();
        let l1 = reg.publish(1_700_500_002).unwrap();
        reg.include(make_signed_announcement(&world_key, seq2, t2, exp, "b"), 1_700_500_003)
            .unwrap();
        let l2 = reg.publish(1_700_500_004).unwrap();
        reg.include(make_signed_announcement(&world_key, seq3, t3, exp, "c"), 1_700_500_005)
            .unwrap();
        let l3 = reg.publish(1_700_500_006).unwrap();

        let lists = vec![l3, l1, l2];
        let continuity = SignalLists::verified(&lists).unwrap().continuity(&world_id);

        prop_assert_eq!(continuity.links.len(), 3);
        prop_assert_eq!(continuity.links[0].seq, seq1);
        prop_assert_eq!(continuity.links[1].seq, seq2);
        prop_assert_eq!(continuity.links[2].seq, seq3);
        prop_assert_eq!(continuity.latest().map(|l| l.seq), Some(seq3));

        let min_t = t1.min(t2).min(t3);
        let max_t = t1.max(t2).max(t3);
        prop_assert_eq!(continuity.span_seconds(), max_t - min_t);

        let mut expected_reg = Vec::new();
        if t2 < t1 {
            expected_reg.push(seq2);
        }
        if t3 < t2 {
            expected_reg.push(seq3);
        }
        prop_assert_eq!(continuity.regressions, expected_reg);
        prop_assert!(continuity.conflicting_seqs.is_empty());
    }

    #[test]
    fn prop_verified_rejects_contradictory_same_seq_and_forged_signature(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        attacker_seed in any::<[u8; 32]>(),
        now in 1_700_000_000u64..1_800_000_000,
    ) {
        prop_assume!(reg_seed != attacker_seed);
        let world_key = SigningKey::from_bytes(&world_seed);
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let attacker_key = SigningKey::from_bytes(&attacker_seed);

        let mut reg = Registry::new(reg_key.clone(), "policy-one").unwrap();
        reg.include(
            make_signed_announcement(&world_key, 1, now - 100, now + 3_600, "desc"),
            now - 90,
        )
        .unwrap();
        let s1 = reg.publish(now - 80).unwrap();

        // Contradictory state at same seq signed by the same registry is refused
        let mut forked = s1.clone();
        forked.list.policy = "policy-two".to_owned();
        let forked = resign_list(forked, &reg_key);
        prop_assert!(SignalLists::verified(&[s1.clone(), forked]).is_err());

        // List signed by a different key than its declared registry_key is refused
        let forged = resign_list(s1, &attacker_key);
        prop_assert!(SignalLists::verified(&[forged]).is_err());
    }

    #[test]
    fn prop_announcement_text_invariance_and_conflicting_world_seq(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        desc_a in "[a-z0-9 ]{1,16}",
        desc_b in "[a-z0-9 ]{1,16}",
        seq in 1u64..500,
        now in 1_700_000_000u64..1_800_000_000,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed && desc_a != desc_b);
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let ann_a = make_signed_announcement(&world_key, seq, now - 100, now + 3_600, &desc_a);
        let ann_b = make_signed_announcement(&world_key, seq, now - 100, now + 3_600, &desc_b);

        // Single-registry signals are completely invariant to announcement description text
        let mut r1 = Registry::new(SigningKey::from_bytes(&reg_a_seed), "policy").unwrap();
        r1.include(ann_a.clone(), now - 90).unwrap();
        let l1 = vec![r1.publish(now - 80).unwrap()];

        let mut r2 = Registry::new(SigningKey::from_bytes(&reg_a_seed), "policy").unwrap();
        r2.include(ann_b.clone(), now - 90).unwrap();
        let l2 = vec![r2.publish(now - 80).unwrap()];

        prop_assert_eq!(
            SignalLists::verified(&l1).unwrap().signals(&world_id, now),
            SignalLists::verified(&l2).unwrap().signals(&world_id, now),
        );

        // Two registries holding different signed announcements at the same seq flags conflict
        let mut rb = Registry::new(SigningKey::from_bytes(&reg_b_seed), "policy").unwrap();
        rb.include(ann_b, now - 90).unwrap();
        let combined = vec![l1[0].clone(), rb.publish(now - 80).unwrap()];
        let continuity = SignalLists::verified(&combined).unwrap().continuity(&world_id);
        prop_assert_eq!(continuity.links.len(), 1);
        prop_assert_eq!(continuity.conflicting_seqs, vec![seq]);
    }
}
