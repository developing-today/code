//! Cross-module property-based tests for the `id-sync` registry query,
//! staleness-bounded freshness, multi-curator attribution, relisting history,
//! and continuity signal pipeline (`registry`, `registry_query`,
//! `registry_signals`, and `announcement`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    attributed_search, fresh_search, list_freshness, staleness_bound,
};
use id_sync::registry_signals::{HistoryState, SignalLists};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes.fill(seed.wrapping_add(23));
    bytes[0] = seed;
    bytes[31] = seed.wrapping_mul(11).wrapping_add(5);
    SigningKey::from_bytes(&bytes)
}

fn make_listed_announcement(
    world_key: &SigningKey,
    name: &str,
    occupancy: Occupancy,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
) -> SignedAnnouncement {
    let node_key = key_from_seed(200);
    let announcement = Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "registry signals pipeline proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: Some("https://relay.example.com".to_owned()),
        },
        occupancy,
        tags: vec!["federation".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(world_key, announcement).expect("sign listed announcement")
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn prop_fresh_search_splits_fresh_and_stale_lists_with_attribution(
        world_seed in 1u8..=30u8,
        reg_a_seed in 31u8..=60u8,
        reg_b_seed in 61u8..=90u8,
        occupancy in arb_occupancy(),
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        // Registry A publishes at BASE_NOW; Registry B publishes much earlier so it becomes stale.
        let mut reg_a = Registry::new(key_from_seed(reg_a_seed), "fresh curator").expect("reg a");
        let ann_a = make_listed_announcement(&world_key, "harbor-alpha", occupancy, 2, BASE_NOW, 86_400);
        reg_a.include(ann_a, BASE_NOW).expect("include a");
        let list_a = reg_a.publish(BASE_NOW).expect("publish a");

        let bound_a = staleness_bound(&list_a.list);
        let stale_publish_time = BASE_NOW.saturating_sub(bound_a.saturating_add(1_000));
        let mut reg_b = Registry::new(key_from_seed(reg_b_seed), "stale curator").expect("reg b");
        let ann_b = make_listed_announcement(
            &world_key,
            "harbor-alpha",
            occupancy,
            1,
            stale_publish_time,
            // The staleness bound is the longest lifetime of the
            // announcements the list itself contains
            // (registry_query.rs staleness_bound), so B carries the
            // same 86_400 lifetime as A: B's copy age at query time
            // (bound_a + 1_060) then exceeds B's own bound.
            86_400,
        );
        reg_b.include(ann_b, stale_publish_time).expect("include b");
        let list_b = reg_b.publish(stale_publish_time).expect("publish b");

        let query_now = BASE_NOW + 60;
        prop_assert!(list_freshness(&list_a, query_now).is_ok());
        prop_assert!(list_freshness(&list_b, query_now).is_err());

        let lists = vec![list_a.clone(), list_b.clone()];
        let result = fresh_search(&lists, "harbor", Some(occupancy), query_now);
        prop_assert_eq!(result.lists.len(), 1);
        prop_assert_eq!(result.refused.len(), 1);
        prop_assert_eq!(result.lists[0].registry_key, list_a.list.registry_key);
        prop_assert_eq!(result.refused[0].list.registry_key, list_b.list.registry_key);

        // Only the fresh registry appears in attributed rows.
        prop_assert_eq!(result.rows.len(), 1);
        prop_assert_eq!(result.rows[0].shown.announcement.announcement.world_id, world_id);
        prop_assert_eq!(result.rows[0].listed_by(), vec![list_a.list.registry_key]);
    }

    #[test]
    fn prop_attributed_search_standing_and_occupancy_filter(
        world_seed in 1u8..=30u8,
        reg_a_seed in 31u8..=60u8,
        reg_b_seed in 61u8..=90u8,
        occupancy in arb_occupancy(),
        delist_in_b in any::<bool>(),
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let mut reg_a = Registry::new(key_from_seed(reg_a_seed), "curator A").expect("reg a");
        let ann = make_listed_announcement(&world_key, "citadel-world", occupancy, 5, BASE_NOW, 86_400);
        reg_a.include(ann.clone(), BASE_NOW).expect("include a");
        let list_a = reg_a.publish(BASE_NOW).expect("publish a");

        let mut reg_b = Registry::new(key_from_seed(reg_b_seed), "curator B").expect("reg b");
        if delist_in_b {
            reg_b
                .delist(world_id, "removed by curator B", BASE_NOW)
                .expect("delist b");
        } else {
            reg_b.include(ann, BASE_NOW).expect("include b");
        }
        let list_b = reg_b.publish(BASE_NOW).expect("publish b");

        let registries = vec![list_a.clone(), list_b.clone()];
        let rows = attributed_search(&registries, "citadel", Some(occupancy), BASE_NOW + 10);
        prop_assert_eq!(rows.len(), 1);
        let listed_by = rows[0].listed_by();
        if delist_in_b {
            prop_assert_eq!(listed_by, vec![list_a.list.registry_key]);
        } else {
            prop_assert_eq!(
                listed_by,
                vec![list_a.list.registry_key, list_b.list.registry_key]
            );
        }

        // Filtering for a different occupancy yields zero rows.
        let other_occ = match occupancy {
            Occupancy::HasRoom => Occupancy::Full,
            Occupancy::NearFull => Occupancy::HasRoom,
            Occupancy::Full => Occupancy::NearFull,
        };
        let empty_rows = attributed_search(&registries, "citadel", Some(other_occ), BASE_NOW + 10);
        prop_assert!(empty_rows.is_empty());
    }

    #[test]
    fn prop_signal_lists_relist_history_and_continuity(
        world_seed in 1u8..=30u8,
        reg_seed in 31u8..=60u8,
        gap_secs in 60u64..=3_600u64,
    ) {
        let world_key = key_from_seed(world_seed);
        let world_id = world_key.verifying_key().to_bytes();

        let mut reg = Registry::new(key_from_seed(reg_seed), "timeline curator").expect("reg");

        // Snapshot 1: listed at seq 1.
        let t1 = BASE_NOW;
        let ann1 = make_listed_announcement(&world_key, "beacon", Occupancy::HasRoom, 1, t1, 86_400);
        reg.include(ann1, t1).expect("include 1");
        let snap1 = reg.publish(t1).expect("publish 1");

        // Snapshot 2: delisted at t2.
        let t2 = t1 + gap_secs;
        reg.delist(world_id, "temporary maintenance", t2).expect("delist 2");
        let snap2 = reg.publish(t2).expect("publish 2");

        // Snapshot 3: relisted at t3 with higher seq 2.
        let t3 = t2 + gap_secs;
        let ann2 = make_listed_announcement(&world_key, "beacon", Occupancy::HasRoom, 2, t3, 86_400);
        reg.include(ann2, t3).expect("include 3");
        let snap3 = reg.publish(t3).expect("publish 3");

        let snapshots = vec![snap1, snap2, snap3];
        let verified = SignalLists::verified(&snapshots).expect("verified signal lists");

        let histories = verified.history(&world_id);
        prop_assert_eq!(histories.len(), 1);
        prop_assert!(histories[0].relisted());
        prop_assert!(matches!(histories[0].current(), Some(HistoryState::Listed { .. })), "expected Listed current history state");

        let continuity = verified.continuity(&world_id);
        prop_assert!(continuity.latest().is_some());
        prop_assert_eq!(continuity.span_seconds(), t3.saturating_sub(t1));

        let sigs = verified.signals(&world_id, t3 + 10);
        prop_assert_eq!(sigs.curators.len(), 1);
        prop_assert_eq!(sigs.history.len(), 1);
        prop_assert!(sigs.history[0].relisted());
    }
}
