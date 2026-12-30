//! Property-based tests for `id_sync::registry_signals` (Refs #18466).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn make_announcement(
    world_seed: [u8; 32],
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    description: &str,
    tag: &str,
) -> ([u8; 32], SignedAnnouncement) {
    let key = SigningKey::from_bytes(&world_seed);
    let world_id = key.verifying_key().to_bytes();
    let signed = SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id,
            name: "AuditWorld".to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [9; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec![tag.to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap();
    (world_id, signed)
}

fn resign_list(mut list: SignedRegistryList, reg_seed: [u8; 32]) -> SignedRegistryList {
    let signing = SigningKey::from_bytes(&reg_seed);
    list.signature = signing.sign(&list.list.encode_body().unwrap()).to_bytes();
    list
}

proptest! {
    #[test]
    fn curators_reflects_newest_snapshot_and_expiry_boundary(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        policy in "[a-z ]{3,24}",
        base_now in 1_000_000u64..=2_000_000_000,
        ttl in 100u64..=10_000,
        seq in 1u64..=100,
    ) {
        let expires_at = base_now + ttl;
        let (world_id, ann) = make_announcement(world_seed, seq, base_now - 50, expires_at, "desc", "tag");
        let reg_key = SigningKey::from_bytes(&reg_seed);
        let expected_reg_id = reg_key.verifying_key().to_bytes();
        let mut reg = Registry::new(reg_key, &policy).unwrap();
        reg.include(ann, base_now - 20).unwrap();
        let published = reg.publish(base_now - 10).unwrap();

        let lists = vec![published];
        let signals = SignalLists::verified(&lists).unwrap();

        let active = signals.curators(&world_id, expires_at - 1);
        prop_assert_eq!(active.len(), 1);
        prop_assert_eq!(active[0].registry_key, expected_reg_id);
        prop_assert_eq!(&active[0].policy, &policy);
        prop_assert_eq!(active[0].announcement_seq, seq);

        let expired = signals.curators(&world_id, expires_at);
        prop_assert!(expired.is_empty());
    }

    #[test]
    fn history_deduplicates_republished_identical_snapshots_and_tracks_relist(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        reason in "[a-z-]{3,16}",
        base_now in 1_000_000u64..=2_000_000_000,
    ) {
        let expires_at = base_now + 10_000;
        let (world_id, ann1) = make_announcement(world_seed, 1, base_now - 500, expires_at, "v1", "t1");
        let (_, ann2) = make_announcement(world_seed, 2, base_now - 200, expires_at, "v2", "t2");

        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "open").unwrap();
        reg.include(ann1, base_now - 490).unwrap();
        let s1 = reg.publish(base_now - 480).unwrap();
        let s1_repub = reg.publish(base_now - 470).unwrap();
        reg.delist(world_id, &reason, base_now - 400).unwrap();
        let s2 = reg.publish(base_now - 390).unwrap();
        reg.include(ann2, base_now - 190).unwrap();
        let s3 = reg.publish(base_now - 180).unwrap();

        let lists = vec![s3, s1, s1_repub, s2];
        let signals = SignalLists::verified(&lists).unwrap();
        let history = signals.history(&world_id);
        prop_assert_eq!(history.len(), 1);
        prop_assert_eq!(history[0].events.len(), 3);
        prop_assert!(history[0].relisted());
        prop_assert!(matches!(
            history[0].current(),
            Some(HistoryState::Listed { announcement_seq: 2, .. })
        ), "expected Listed with announcement_seq 2");
    }

    #[test]
    fn conflicting_list_at_same_seq_is_rejected(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        base_now in 1_000_000u64..=2_000_000_000,
    ) {
        let (_, ann) = make_announcement(world_seed, 1, base_now - 50, base_now + 3_600, "d", "t");
        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "policy-a").unwrap();
        reg.include(ann, base_now - 40).unwrap();
        let s1 = reg.publish(base_now - 30).unwrap();

        let mut forked = s1.clone();
        forked.list.policy = "policy-b".to_owned();
        let forked = resign_list(forked, reg_seed);

        let err = SignalLists::verified(&[s1, forked]).unwrap_err();
        prop_assert!(err.to_string().contains("two different lists at seq"));
    }

    #[test]
    fn contested_flag_holds_iff_one_registry_includes_while_another_delists(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        base_now in 1_000_000u64..=2_000_000_000,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let expires_at = base_now + 3_600;
        let (world_id, ann) = make_announcement(world_seed, 1, base_now - 100, expires_at, "d", "t");

        let mut reg_a = Registry::new(SigningKey::from_bytes(&reg_a_seed), "a").unwrap();
        reg_a.include(ann.clone(), base_now - 90).unwrap();
        let list_a = reg_a.publish(base_now - 80).unwrap();

        let mut reg_b = Registry::new(SigningKey::from_bytes(&reg_b_seed), "b").unwrap();
        reg_b.include(ann, base_now - 90).unwrap();
        reg_b.delist(world_id, "removed", base_now - 70).unwrap();
        let list_b = reg_b.publish(base_now - 60).unwrap();

        let lists = vec![list_a, list_b];
        let signals = SignalLists::verified(&lists).unwrap();

        let before_expiry = signals.signals(&world_id, base_now);
        prop_assert!(before_expiry.contested);

        let at_expiry = signals.signals(&world_id, expires_at);
        prop_assert!(!at_expiry.contested);
    }

    #[test]
    fn continuity_detects_clock_regression_and_computes_span_seconds(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        base_now in 1_000_000u64..=2_000_000_000,
        backstep in 1u64..=500,
    ) {
        let expires_at = base_now + 10_000;
        let t1 = base_now - 100;
        let t2 = t1 - backstep;
        let (world_id, ann1) = make_announcement(world_seed, 1, t1, expires_at, "first", "t");
        let (_, ann2) = make_announcement(world_seed, 2, t2, expires_at, "second", "t");

        let mut reg = Registry::new(SigningKey::from_bytes(&reg_seed), "open").unwrap();
        reg.include(ann1, base_now - 90).unwrap();
        let s1 = reg.publish(base_now - 80).unwrap();
        reg.include(ann2, base_now - 70).unwrap();
        let s2 = reg.publish(base_now - 60).unwrap();

        let lists = vec![s1, s2];
        let signals = SignalLists::verified(&lists).unwrap();
        let cont = signals.continuity(&world_id);

        prop_assert_eq!(cont.links.len(), 2);
        prop_assert_eq!(cont.regressions.clone(), vec![2]);
        prop_assert_eq!(cont.span_seconds(), backstep);
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(2));
    }

    #[test]
    fn announcement_text_does_not_alter_curators_or_continuity(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        desc_a in "[a-zA-Z0-9 ]{1,24}",
        desc_b in "[a-zA-Z0-9 ]{1,24}",
        tag_a in "[a-z]{2,10}",
        tag_b in "[a-z]{2,10}",
        base_now in 1_000_000u64..=2_000_000_000,
    ) {
        let expires_at = base_now + 3_600;
        let (world_id, ann_a) = make_announcement(world_seed, 5, base_now - 50, expires_at, &desc_a, &tag_a);
        let (_, ann_b) = make_announcement(world_seed, 5, base_now - 50, expires_at, &desc_b, &tag_b);

        let mut reg_a = Registry::new(SigningKey::from_bytes(&reg_seed), "p").unwrap();
        reg_a.include(ann_a, base_now - 40).unwrap();
        let list_a = vec![reg_a.publish(base_now - 30).unwrap()];

        let mut reg_b = Registry::new(SigningKey::from_bytes(&reg_seed), "p").unwrap();
        reg_b.include(ann_b, base_now - 40).unwrap();
        let list_b = vec![reg_b.publish(base_now - 30).unwrap()];

        let sig_a = SignalLists::verified(&list_a).unwrap().signals(&world_id, base_now);
        let sig_b = SignalLists::verified(&list_b).unwrap().signals(&world_id, base_now);

        prop_assert_eq!(sig_a.curators, sig_b.curators);
        prop_assert_eq!(sig_a.continuity, sig_b.continuity);
        prop_assert_eq!(sig_a.history, sig_b.history);
    }
}
