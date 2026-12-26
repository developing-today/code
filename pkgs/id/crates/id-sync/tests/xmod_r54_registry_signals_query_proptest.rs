#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based tests for `registry_signals` and `registry_query`
//! (Run 54, Refs #4406).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_signed_announcement(
    world_key: &SigningKey,
    name: &str,
    description: &str,
    occupancy: Occupancy,
    visibility: Visibility,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> SignedAnnouncement {
    let world_id = world_key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: name.to_owned(),
        description: description.to_owned(),
        subject: Subject::Endpoint {
            node_id: world_id,
            relay: None,
        },
        occupancy,
        tags: vec!["audit".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(world_key, ann).expect("valid announcement signs cleanly")
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_signal_lists_curators_history_and_contested_invariants(
        reg1_seed in 1u8..60,
        reg2_seed in 61u8..120,
        world_seed in 121u8..180,
        issued_at in 1_000u64..100_000,
        lifetime in 60u64..3_600,
        seq1 in 1u64..100,
        seq_bump in 1u64..20,
        occ in arb_occupancy(),
        relist_reg2 in any::<bool>(),
    ) {
        let reg1_key = signing_key(reg1_seed);
        let reg2_key = signing_key(reg2_seed);
        let world_key = signing_key(world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let ann1 = make_signed_announcement(
            &world_key,
            "Alpha World",
            "Registry signal test world",
            occ,
            Visibility::Listed,
            issued_at,
            lifetime,
            seq1,
        );
        let ann2 = make_signed_announcement(
            &world_key,
            "Alpha World",
            "Registry signal test world v2",
            occ,
            Visibility::Listed,
            issued_at + 10,
            lifetime,
            seq1 + seq_bump,
        );

        let mut r1 = Registry::new(reg1_key, "open community policy").unwrap();
        r1.include(ann1.clone(), issued_at + 1).unwrap();
        let r1_snap1 = r1.publish(issued_at + 2).unwrap();

        let mut r2 = Registry::new(reg2_key, "strict curation policy").unwrap();
        r2.include(ann1, issued_at + 1).unwrap();
        let r2_snap1 = r2.publish(issued_at + 2).unwrap();
        r2.delist(world_id, "policy review", issued_at + 5).unwrap();
        let r2_snap2 = r2.publish(issued_at + 6).unwrap();

        let mut snapshots: Vec<SignedRegistryList> = vec![r1_snap1, r2_snap1, r2_snap2];
        if relist_reg2 {
            r2.include(ann2, issued_at + 11).unwrap();
            let r2_snap3 = r2.publish(issued_at + 12).unwrap();
            snapshots.push(r2_snap3);
        }

        let lists = SignalLists::verified(&snapshots).expect("signed snapshots verify");
        let live_now = issued_at + 20;
        let signals = lists.signals(&world_id, live_now);

        prop_assert_eq!(signals.world_id, world_id);
        prop_assert_eq!(signals.contested, !relist_reg2);

        let expected_curators = if relist_reg2 { 2 } else { 1 };
        prop_assert_eq!(signals.curators.len(), expected_curators);

        // Curators must be empty once past expiry of all announcements.
        let expired_now = issued_at + 10 + lifetime;
        prop_assert!(lists.curators(&world_id, expired_now).is_empty());

        // History for reg2 reflects delist and optional relist.
        let r2_hist = signals
            .history
            .iter()
            .find(|h| h.registry_key == r2.registry_key())
            .expect("reg2 history present");
        prop_assert_eq!(r2_hist.relisted(), relist_reg2);
        if relist_reg2 {
            prop_assert!(matches!(r2_hist.current(), Some(HistoryState::Listed { .. })), "expected Some");
        } else {
            prop_assert!(matches!(r2_hist.current(), Some(HistoryState::Delisted { .. })), "expected Some");
        }
    }

    #[test]
    fn prop_signal_lists_continuity_span_and_regression_detection(
        reg_seed in 1u8..80,
        world_seed in 81u8..160,
        t0 in 10_000u64..50_000,
        t1 in 10_000u64..50_000,
        t2 in 10_000u64..50_000,
        lifetime in 60u64..1_000,
    ) {
        let reg_key = signing_key(reg_seed);
        let world_key = signing_key(world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let mut reg = Registry::new(reg_key, "continuity test").unwrap();
        let a1 = make_signed_announcement(
            &world_key, "ContWorld", "desc", Occupancy::HasRoom, Visibility::Listed, t0, lifetime, 1,
        );
        reg.include(a1, t0).unwrap();
        let s1 = reg.publish(t0 + 1).unwrap();

        let a2 = make_signed_announcement(
            &world_key, "ContWorld", "desc", Occupancy::HasRoom, Visibility::Listed, t1, lifetime, 2,
        );
        reg.include(a2, t1).unwrap();
        let s2 = reg.publish(t1 + 1).unwrap();

        let a3 = make_signed_announcement(
            &world_key, "ContWorld", "desc", Occupancy::HasRoom, Visibility::Listed, t2, lifetime, 3,
        );
        reg.include(a3, t2).unwrap();
        let s3 = reg.publish(t2 + 1).unwrap();

        let snaps = vec![s1, s2, s3];
        let lists = SignalLists::verified(&snaps).unwrap();
        let cont = lists.continuity(&world_id);

        prop_assert_eq!(cont.links.len(), 3);
        prop_assert_eq!(cont.links[0].seq, 1);
        prop_assert_eq!(cont.links[1].seq, 2);
        prop_assert_eq!(cont.links[2].seq, 3);
        prop_assert_eq!(cont.latest().map(|l| l.seq), Some(3));
        prop_assert!(cont.conflicting_seqs.is_empty());

        let min_t = t0.min(t1).min(t2);
        let max_t = t0.max(t1).max(t2);
        prop_assert_eq!(cont.span_seconds(), max_t - min_t);

        let mut expected_reg = Vec::new();
        if t1 < t0 {
            expected_reg.push(2);
        }
        if t2 < t1 {
            expected_reg.push(3);
        }
        prop_assert_eq!(cont.regressions, expected_reg);
    }

    #[test]
    fn prop_attributed_search_union_highest_seq_and_standing_order(
        r1_seed in 1u8..50,
        r2_seed in 51u8..100,
        w1_seed in 101u8..150,
        w2_seed in 151u8..200,
        issued_at in 5_000u64..20_000,
        lifetime in 120u64..3_600,
        seq_low in 1u64..50,
        seq_delta in 1u64..50,
        occ1 in arb_occupancy(),
        occ2 in arb_occupancy(),
    ) {
        let r1_key = signing_key(r1_seed);
        let r2_key = signing_key(r2_seed);
        let w1_key = signing_key(w1_seed);
        let w2_key = signing_key(w2_seed);
        let w1_id = w1_key.verifying_key().to_bytes();
        let w2_id = w2_key.verifying_key().to_bytes();

        let w1_low = make_signed_announcement(
            &w1_key, "Alpha", "first world", occ1, Visibility::Listed, issued_at, lifetime, seq_low,
        );
        let w1_high = make_signed_announcement(
            &w1_key, "Alpha", "first world updated", occ1, Visibility::Listed, issued_at + 5, lifetime, seq_low + seq_delta,
        );
        let w2_ann = make_signed_announcement(
            &w2_key, "Beta", "second world", occ2, Visibility::Listed, issued_at + 2, lifetime, 1,
        );

        let mut r1 = Registry::new(r1_key, "reg1").unwrap();
        r1.include(w1_low, issued_at + 1).unwrap();
        r1.delist(w2_id, "not in scope", issued_at + 2).unwrap();
        let list1 = r1.publish(issued_at + 3).unwrap();

        let mut r2 = Registry::new(r2_key, "reg2").unwrap();
        r2.include(w1_high, issued_at + 6).unwrap();
        r2.include(w2_ann, issued_at + 6).unwrap();
        let list2 = r2.publish(issued_at + 7).unwrap();

        let registries = vec![list1, list2];
        let now = issued_at + 10;
        let rows = attributed_search(&registries, "", None, now);

        prop_assert_eq!(rows.len(), 2);
        // Sorted by name: "Alpha" before "Beta"
        prop_assert_eq!(rows[0].shown.announcement.announcement.world_id, w1_id);
        prop_assert_eq!(rows[0].shown.announcement.announcement.seq, seq_low + seq_delta);
        prop_assert_eq!(rows[0].attribution.len(), 2);
        prop_assert_eq!(rows[0].listed_by(), vec![r1.registry_key(), r2.registry_key()]);
        prop_assert_eq!(rows[0].freshness(now).age, now.saturating_sub(issued_at + 5));

        prop_assert_eq!(rows[1].shown.announcement.announcement.world_id, w2_id);
        prop_assert!(matches!(rows[1].attribution[0].1, Standing::Delisted { .. }), "expected Delisted");
        prop_assert!(matches!(rows[1].attribution[1].1, Standing::Listed { .. }), "expected Listed");
        prop_assert_eq!(rows[1].listed_by(), vec![r2.registry_key()]);

        // Occupancy filter selects only matching rows.
        let filtered = attributed_search(&registries, "", Some(occ1), now);
        let expected_count = if occ1 == occ2 { 2 } else { 1 };
        prop_assert_eq!(filtered.len(), expected_count);
    }

    #[test]
    fn prop_list_freshness_and_fresh_search_staleness_boundary(
        r1_seed in 1u8..80,
        r2_seed in 81u8..160,
        w_seed in 161u8..220,
        published_at in 1_000u64..50_000,
        lifetime in 60u64..7_200,
    ) {
        let r1_key = signing_key(r1_seed);
        let r2_key = signing_key(r2_seed);
        let w_key = signing_key(w_seed);

        let ann = make_signed_announcement(
            &w_key, "FreshWorld", "freshness boundary", Occupancy::HasRoom, Visibility::Listed, published_at, lifetime, 1,
        );

        let mut r1 = Registry::new(r1_key, "populated").unwrap();
        r1.include(ann, published_at).unwrap();
        let list_populated = r1.publish(published_at).unwrap();

        let mut r2 = Registry::new(r2_key, "empty").unwrap();
        let list_empty = r2.publish(published_at).unwrap();

        prop_assert_eq!(staleness_bound(&list_populated.list), lifetime);
        prop_assert_eq!(staleness_bound(&list_empty.list), MAX_LIFETIME_SECONDS);

        // Exactly at bound is still fresh.
        let at_bound = published_at.saturating_add(lifetime);
        prop_assert!(list_freshness(&list_populated, at_bound).is_ok());

        // One second past bound is refused as stale.
        let past_bound = at_bound.saturating_add(1);
        let err = list_freshness(&list_populated, past_bound).unwrap_err();
        prop_assert_eq!(err.bound, lifetime);
        prop_assert_eq!(err.list.copy_age, lifetime + 1);
        prop_assert!(!err.to_string().is_empty());

        // fresh_search serves list_empty (bound = MAX_LIFETIME_SECONDS) and refuses list_populated.
        let lists = [list_populated, list_empty];
        let res = fresh_search(&lists, "", None, past_bound);
        prop_assert_eq!(res.lists.len(), 1);
        prop_assert_eq!(res.refused.len(), 1);
        prop_assert!(res.rows.is_empty());
    }
}
