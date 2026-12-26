//! Property-based audit suite for `id_sync::registry_signals` (Run 72, Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn sign_announcement(
    world_seed: [u8; 32],
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    description: &str,
    tags: Vec<String>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [8u8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags,
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn resign_list(mut list: SignedRegistryList, reg_seed: [u8; 32]) -> SignedRegistryList {
    let signing = SigningKey::from_bytes(&reg_seed);
    list.signature = signing.sign(&list.list.encode_body().unwrap()).to_bytes();
    list
}

proptest! {
    /// `curators` respects the `now < expires_at` boundary and each registry's newest snapshot,
    /// while `contested` is true whenever one registry lists the world and another delists it.
    #[test]
    fn curators_respects_expiry_boundary_and_contested_state(
        world_seed in any::<[u8; 32]>(),
        reg_a_byte in 1_u8..=100_u8,
        reg_b_byte in 101_u8..=200_u8,
        issued_at in 1_000_u64..=10_000_000_u64,
        ttl in 60_u64..=86_400_u64,
        seq in 1_u64..=10_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let expires_at = issued_at.saturating_add(ttl);
        let ann = sign_announcement(world_seed, seq, issued_at, expires_at, "quiet harbor", vec![]);

        let mut reg_a = Registry::new(SigningKey::from_bytes(&[reg_a_byte; 32]), "policy-a").unwrap();
        reg_a.include(ann, issued_at).unwrap();
        let list_a = reg_a.publish(issued_at + 1).unwrap();

        let mut reg_b = Registry::new(SigningKey::from_bytes(&[reg_b_byte; 32]), "policy-b").unwrap();
        reg_b.delist(world_key, "off-topic", issued_at + 2).unwrap();
        let list_b = reg_b.publish(issued_at + 3).unwrap();

        let lists = vec![list_a, list_b];
        let verified = SignalLists::verified(&lists).unwrap();

        // Active strictly before expiry -> 1 curator (reg_a) and contested == true.
        let sig_active = verified.signals(&world_key, expires_at - 1);
        prop_assert_eq!(sig_active.curators.len(), 1);
        prop_assert_eq!(
            sig_active.curators[0].registry_key,
            SigningKey::from_bytes(&[reg_a_byte; 32]).verifying_key().to_bytes()
        );
        prop_assert!(sig_active.contested);
        prop_assert_eq!(sig_active.history.len(), 2);

        // At or past expiry -> 0 curators and contested == false.
        let sig_expired = verified.signals(&world_key, expires_at);
        prop_assert!(sig_expired.curators.is_empty());
        prop_assert!(!sig_expired.contested);
    }

    /// `history` collapses identical republished states to the latest `published_at`,
    /// sets `relisted() == true` after a Listed -> Delisted -> Listed cycle, and
    /// `SignalLists::verified` refuses two contradictory lists at the same `seq`.
    #[test]
    fn history_tracks_relisted_and_rejects_same_seq_equivocation(
        world_seed in any::<[u8; 32]>(),
        reg_byte in 1_u8..=250_u8,
        base_time in 10_000_u64..=10_000_000_u64,
        repub_delta in 1_u64..=100_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let reg_seed = [reg_byte; 32];
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "policy-v1").unwrap();

        let ann1 = sign_announcement(world_seed, 1, base_time, base_time + 10_000, "v1", vec![]);
        reg.include(ann1, base_time + 1).unwrap();
        let s1 = reg.publish(base_time + 2).unwrap();
        let s1_repub = reg.publish(base_time + 2 + repub_delta).unwrap();

        // Contradictory list at same seq with altered policy is refused.
        let mut forked = s1.clone();
        forked.list.policy = "policy-forked".to_owned();
        let forked = resign_list(forked, reg_seed);
        prop_assert!(SignalLists::verified(&[s1.clone(), forked]).is_err());

        reg.delist(world_key, "temporary pause", base_time + 200).unwrap();
        let s2 = reg.publish(base_time + 201).unwrap();

        let ann2 = sign_announcement(world_seed, 2, base_time + 300, base_time + 10_000, "v2", vec![]);
        reg.include(ann2, base_time + 301).unwrap();
        let s3 = reg.publish(base_time + 302).unwrap();

        // Out-of-order input with republished s1 still produces ordered 3-event history.
        let lists = vec![s3, s1, s2, s1_repub];
        let verified = SignalLists::verified(&lists).unwrap();
        let hist = verified.history(&world_key);
        prop_assert_eq!(hist.len(), 1);
        prop_assert_eq!(hist[0].events.len(), 3);
        prop_assert_eq!(hist[0].events[0].published_at, base_time + 2 + repub_delta);
        prop_assert!(hist[0].relisted());
        prop_assert!(
            matches!(hist[0].current(), Some(HistoryState::Listed { announcement_seq: 2, .. })),
            "first history entry must be Listed with announcement_seq 2"
        );
    }

    /// `continuity` orders distinct announcements by ascending `seq`, computes exact
    /// `span_seconds()`, identifies `latest()`, and flags every backward `issued_at` regression.
    #[test]
    fn continuity_orders_links_and_flags_clock_regressions(
        world_seed in any::<[u8; 32]>(),
        t1 in 1_000_u64..=5_000_u64,
        t2 in 1_000_u64..=5_000_u64,
        t3 in 1_000_u64..=5_000_u64,
        d1 in 1_u64..=50_u64,
        d2 in 1_u64..=50_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let seq1 = 1_u64;
        let seq2 = seq1 + d1;
        let seq3 = seq2 + d2;
        let exp = 100_000_u64;

        let mut reg = Registry::new(SigningKey::from_bytes(&[9u8; 32]), "curated").unwrap();
        reg.include(sign_announcement(world_seed, seq1, t1, exp, "a", vec![]), 6_000).unwrap();
        let l1 = reg.publish(6_001).unwrap();
        reg.include(sign_announcement(world_seed, seq2, t2, exp, "b", vec![]), 6_002).unwrap();
        let l2 = reg.publish(6_003).unwrap();
        reg.include(sign_announcement(world_seed, seq3, t3, exp, "c", vec![]), 6_004).unwrap();
        let l3 = reg.publish(6_005).unwrap();

        let lists = vec![l3, l1, l2];
        let cont = SignalLists::verified(&lists).unwrap().continuity(&world_key);

        prop_assert_eq!(cont.links.len(), 3);
        prop_assert_eq!(cont.links[0].seq, seq1);
        prop_assert_eq!(cont.links[1].seq, seq2);
        prop_assert_eq!(cont.links[2].seq, seq3);
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(seq3));

        let min_t = t1.min(t2).min(t3);
        let max_t = t1.max(t2).max(t3);
        prop_assert_eq!(cont.span_seconds(), max_t - min_t);

        let mut expected_regressions = Vec::new();
        if t2 < t1 {
            expected_regressions.push(seq2);
        }
        if t3 < t2 {
            expected_regressions.push(seq3);
        }
        prop_assert_eq!(cont.regressions, expected_regressions);
        prop_assert!(cont.conflicting_seqs.is_empty());
    }

    /// Announcement description and tag text never affect any computed signal (§5 exclusion).
    #[test]
    fn announcement_text_does_not_alter_world_signals(
        world_seed in any::<[u8; 32]>(),
        desc in "[a-zA-Z0-9 ,:!]{0,64}",
        tag in "[a-z0-9-]{1,16}",
        seq in 1_u64..=1_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let now = 50_000_u64;
        let plain = sign_announcement(world_seed, seq, now - 10, now + 3_600, "plain", vec![]);
        let boasting = sign_announcement(world_seed, seq, now - 10, now + 3_600, &desc, vec![tag]);

        let build = |ann: SignedAnnouncement| -> Vec<SignedRegistryList> {
            let mut reg = Registry::new(SigningKey::from_bytes(&[3u8; 32]), "open").unwrap();
            reg.include(ann, now - 5).unwrap();
            vec![reg.publish(now - 1).unwrap()]
        };

        let l_plain = build(plain);
        let l_boast = build(boasting);
        let s_plain = SignalLists::verified(&l_plain).unwrap().signals(&world_key, now);
        let s_boast = SignalLists::verified(&l_boast).unwrap().signals(&world_key, now);
        prop_assert_eq!(s_plain, s_boast);
    }
}
