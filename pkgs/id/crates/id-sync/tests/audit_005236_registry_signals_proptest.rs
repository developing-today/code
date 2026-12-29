#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::registry_signals` (#18466, #10712, #4406).

use ed25519_dalek::{Signer as _, SigningKey};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_announcement(
    world_seed: u8,
    seq: u64,
    issued_at: u64,
    expires_at: u64,
    name: &str,
    description: &str,
    tags: Vec<String>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&[world_seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: description.to_owned(),
            subject: Subject::Endpoint {
                node_id: [world_seed.wrapping_add(1); 32],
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

fn world_id_for(world_seed: u8) -> [u8; 32] {
    SigningKey::from_bytes(&[world_seed; 32])
        .verifying_key()
        .to_bytes()
}

fn make_registry(reg_seed: u8, policy: &str) -> Registry {
    Registry::new(SigningKey::from_bytes(&[reg_seed; 32]), policy).unwrap()
}

fn resign_list(mut list: SignedRegistryList, reg_seed: u8) -> SignedRegistryList {
    let signing = SigningKey::from_bytes(&[reg_seed; 32]);
    list.signature = signing.sign(&list.list.encode_body().unwrap()).to_bytes();
    list
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_announcement_text_and_tags_do_not_alter_signals(
        world_seed in 10u8..50u8,
        reg_seed in 60u8..100u8,
        seq in 1u64..1_000u64,
        name_a in "[A-Za-z0-9 ]{1,24}",
        name_b in "[A-Za-z0-9 ]{1,24}",
        desc_a in "[A-Za-z0-9 ,.!]{0,48}",
        desc_b in "[A-Za-z0-9 ,.!]{0,48}",
        tag_a in "[a-z0-9-]{1,12}",
        tag_b in "[a-z0-9-]{1,12}",
    ) {
        let wid = world_id_for(world_seed);
        let issued_at = BASE_NOW - 100;
        let expires_at = BASE_NOW + 3_600;

        let mut reg_a = make_registry(reg_seed, "curated worlds");
        reg_a
            .include(
                make_announcement(world_seed, seq, issued_at, expires_at, &name_a, &desc_a, vec![tag_a]),
                BASE_NOW - 50,
            )
            .unwrap();
        let list_a = reg_a.publish(BASE_NOW - 10).unwrap();

        let mut reg_b = make_registry(reg_seed, "curated worlds");
        reg_b
            .include(
                make_announcement(
                    world_seed,
                    seq,
                    issued_at,
                    expires_at,
                    &name_b,
                    &desc_b,
                    vec![tag_b, "popular-99999".to_owned()],
                ),
                BASE_NOW - 50,
            )
            .unwrap();
        let list_b = reg_b.publish(BASE_NOW - 10).unwrap();

        let lists_a = vec![list_a];
        let lists_b = vec![list_b];
        let sig_a = SignalLists::verified(&lists_a).unwrap().signals(&wid, BASE_NOW);
        let sig_b = SignalLists::verified(&lists_b).unwrap().signals(&wid, BASE_NOW);
        prop_assert_eq!(sig_a, sig_b);
    }

    #[test]
    fn prop_same_seq_republish_deduplicates_to_latest_and_conflicting_refuses(
        world_seed in 10u8..50u8,
        reg_seed in 60u8..100u8,
        delta_pub in 1u64..1_000u64,
    ) {
        let wid = world_id_for(world_seed);
        let mut reg = make_registry(reg_seed, "policy-alpha");
        reg.include(
            make_announcement(
                world_seed,
                1,
                BASE_NOW - 200,
                BASE_NOW + 3_600,
                "Harbor",
                "calm",
                vec!["sail".to_owned()],
            ),
            BASE_NOW - 100,
        )
        .unwrap();
        let first = reg.publish(BASE_NOW - 50).unwrap();

        let mut newer = first.clone();
        newer.list.published_at = first.list.published_at + delta_pub;
        let newer = resign_list(newer, reg_seed);

        // Input order must not matter: latest published_at wins for identical state.
        let forward = vec![first.clone(), newer.clone()];
        let reverse = vec![newer.clone(), first.clone()];
        let cur_fwd = SignalLists::verified(&forward).unwrap().curators(&wid, BASE_NOW);
        let cur_rev = SignalLists::verified(&reverse).unwrap().curators(&wid, BASE_NOW);
        prop_assert_eq!(cur_fwd.len(), 1);
        prop_assert_eq!(cur_fwd[0].published_at, newer.list.published_at);
        prop_assert_eq!(cur_fwd, cur_rev);

        // Same seq with different policy must be rejected as contradictory.
        let mut conflicting = first.clone();
        conflicting.list.policy = "policy-beta".to_owned();
        let conflicting = resign_list(conflicting, reg_seed);
        let bad = vec![first, conflicting];
        prop_assert!(SignalLists::verified(&bad).is_err());
    }

    #[test]
    fn prop_curators_expiry_boundary_and_contested_flag(
        world_seed in 10u8..50u8,
        reg_a_seed in 60u8..80u8,
        reg_b_seed in 81u8..100u8,
        ttl in 10u64..10_000u64,
        offset in 0u64..10u64,
    ) {
        let wid = world_id_for(world_seed);
        let issued_at = BASE_NOW - 50;
        let expires_at = BASE_NOW + ttl;

        let mut reg_a = make_registry(reg_a_seed, "policy-a");
        reg_a
            .include(
                make_announcement(world_seed, 1, issued_at, expires_at, "Harbor", "a", vec![]),
                BASE_NOW - 40,
            )
            .unwrap();
        let list_a = reg_a.publish(BASE_NOW - 30).unwrap();

        let mut reg_b = make_registry(reg_b_seed, "policy-b");
        reg_b
            .include(
                make_announcement(world_seed, 1, issued_at, expires_at, "Harbor", "a", vec![]),
                BASE_NOW - 40,
            )
            .unwrap();
        let list_b_old = reg_b.publish(BASE_NOW - 30).unwrap();
        reg_b.delist(wid, "policy mismatch", BASE_NOW - 20).unwrap();
        let list_b_new = reg_b.publish(BASE_NOW - 10).unwrap();

        let lists = vec![list_a, list_b_old, list_b_new];
        let verified = SignalLists::verified(&lists).unwrap();

        // Strictly before expires_at: reg_a includes, reg_b delists -> contested == true.
        let live = verified.signals(&wid, expires_at - 1);
        prop_assert_eq!(live.curators.len(), 1);
        prop_assert!(live.contested);

        // At or after expires_at: announcement is void -> no active curators, not contested.
        let expired = verified.signals(&wid, expires_at + offset);
        prop_assert!(expired.curators.is_empty());
        prop_assert!(!expired.contested);
    }

    #[test]
    fn prop_delist_relist_history_and_dedup(
        world_seed in 10u8..50u8,
        reg_seed in 60u8..100u8,
        reason in "[a-z ]{3,20}",
    ) {
        let wid = world_id_for(world_seed);
        let mut reg = make_registry(reg_seed, "open-policy");
        reg.include(
            make_announcement(world_seed, 1, BASE_NOW - 400, BASE_NOW + 3_600, "W", "d", vec![]),
            BASE_NOW - 390,
        )
        .unwrap();
        let snap1 = reg.publish(BASE_NOW - 380).unwrap();

        // Duplicate identical state at a higher seq (re-publishing unchanged state via another world)
        let other_wid = world_id_for(world_seed + 50);
        reg.include(
            make_announcement(world_seed + 50, 1, BASE_NOW - 370, BASE_NOW + 3_600, "O", "d", vec![]),
            BASE_NOW - 360,
        )
        .unwrap();
        let snap2 = reg.publish(BASE_NOW - 350).unwrap();
        let _ = other_wid;

        reg.delist(wid, &reason, BASE_NOW - 300).unwrap();
        let snap3 = reg.publish(BASE_NOW - 290).unwrap();

        reg.include(
            make_announcement(world_seed, 2, BASE_NOW - 200, BASE_NOW + 3_600, "W", "d", vec![]),
            BASE_NOW - 190,
        )
        .unwrap();
        let snap4 = reg.publish(BASE_NOW - 180).unwrap();

        let lists = vec![snap4, snap2, snap3, snap1];
        let verified = SignalLists::verified(&lists).unwrap();
        let hist = verified.history(&wid);
        prop_assert_eq!(hist.len(), 1);
        // snap1 and snap2 have identical Listed state for wid, so collapsed to 3 events total.
        prop_assert_eq!(hist[0].events.len(), 3);
        prop_assert!(hist[0].relisted());
        prop_assert!(matches!(hist[0].current(), Some(HistoryState::Listed { announcement_seq: 2, .. })), "expected Some");
    }

    #[test]
    fn prop_continuity_ordering_span_and_clock_regression(
        world_seed in 10u8..50u8,
        reg_seed in 60u8..100u8,
        t1 in 1_000u64..5_000u64,
        t2 in 1_000u64..5_000u64,
        t3 in 1_000u64..5_000u64,
    ) {
        let wid = world_id_for(world_seed);
        let mut reg = make_registry(reg_seed, "continuity-policy");

        let mut snaps = Vec::new();
        // Anchor the issued_at offsets at BASE_NOW: Registry::include runs
        // SignedAnnouncement::verify_at(now), which refuses an announcement
        // once now >= expires_at (announcement.rs validate_at), so the
        // include/publish clock must sit inside each announcement's lifetime
        // [issued_at, issued_at + 10_000). Span/regression assertions below
        // are on differences and ordering, which the anchor preserves.
        let seqs_and_times = [(10u64, t1), (20u64, t2), (30u64, t3)];
        for (seq, t) in &seqs_and_times {
            let issued_at = BASE_NOW + *t;
            reg.include(
                make_announcement(
                    world_seed,
                    *seq,
                    issued_at,
                    issued_at + 10_000,
                    "W",
                    "d",
                    vec![],
                ),
                issued_at + 5,
            )
            .unwrap();
            snaps.push(reg.publish(issued_at + 10).unwrap());
        }

        let verified = SignalLists::verified(&snaps).unwrap();
        let cont = verified.continuity(&wid);
        prop_assert_eq!(cont.links.len(), 3);
        prop_assert_eq!(cont.links[0].seq, 10);
        prop_assert_eq!(cont.links[1].seq, 20);
        prop_assert_eq!(cont.links[2].seq, 30);
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(30));

        let min_t = t1.min(t2).min(t3);
        let max_t = t1.max(t2).max(t3);
        prop_assert_eq!(cont.span_seconds(), max_t - min_t);

        let mut expected_regressions = Vec::new();
        if t2 < t1 {
            expected_regressions.push(20);
        }
        if t3 < t2 {
            expected_regressions.push(30);
        }
        prop_assert_eq!(cont.regressions, expected_regressions);
        prop_assert!(cont.conflicting_seqs.is_empty());
    }
}
