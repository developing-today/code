//! Property-based tests for `id_sync::registry_query` (Run 191, seed `5a3bb906fdcfbaaf`).
//!
//! Refs #10712.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::{Registry, SignedRegistryList};
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn signed_world(
    seed: [u8; 32],
    name: &str,
    seq: u64,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: format!("{name} description"),
            subject: Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            occupancy,
            tags: vec!["sailing".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at,
            seq,
            facts_hash: None,
        },
    )
    .unwrap()
}

fn reg_key(seed: [u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(&seed).verifying_key().to_bytes()
}

fn publish_list(
    seed: [u8; 32],
    worlds: Vec<SignedAnnouncement>,
    published_at: u64,
) -> SignedRegistryList {
    let mut reg = Registry::new(SigningKey::from_bytes(&seed), "proptest reg").unwrap();
    for w in worlds {
        reg.include(w, published_at.saturating_sub(10)).unwrap();
    }
    reg.publish(published_at).unwrap()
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
    fn prop_attributed_search_union_dedups_by_highest_seq_and_preserves_registry_order(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        seq_a in 1u64..=5_000,
        seq_b in 1u64..=5_000,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed);
        let wa = signed_world(world_seed, "Harbor", seq_a, Occupancy::HasRoom, NOW - 60, NOW + 3_600);
        let wb = signed_world(world_seed, "Harbor", seq_b, Occupancy::HasRoom, NOW - 60, NOW + 3_600);
        let la = publish_list(reg_a_seed, vec![wa], NOW - 10);
        let lb = publish_list(reg_b_seed, vec![wb], NOW - 10);

        let lists_ab = [la, lb];
        let rows = attributed_search(&lists_ab, "", None, NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.attribution.len(), 2);
        prop_assert_eq!(row.attribution[0].0, reg_key(reg_a_seed));
        prop_assert_eq!(row.attribution[1].0, reg_key(reg_b_seed));
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_a), "expected the asserted variant");
        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { seq, .. } if seq == seq_b), "expected the asserted variant");
        prop_assert_eq!(row.listed_by(), vec![reg_key(reg_a_seed), reg_key(reg_b_seed)]);
    }

    #[test]
    fn prop_delisted_tombstone_is_opinion_never_veto_and_delisted_everywhere_hides_row(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        reg_c_seed in any::<[u8; 32]>(),
        reason in "[a-z ]{1,24}",
    ) {
        prop_assume!(reg_a_seed != reg_b_seed && reg_a_seed != reg_c_seed && reg_b_seed != reg_c_seed);
        let w = signed_world(world_seed, "Beacon", 2, Occupancy::HasRoom, NOW - 60, NOW + 3_600);
        let wid = w.announcement.world_id;

        let mut ra = Registry::new(SigningKey::from_bytes(&reg_a_seed), "a").unwrap();
        ra.include(w.clone(), NOW - 50).unwrap();
        ra.delist(wid, &reason, NOW - 20).unwrap();
        let la = ra.publish(NOW - 10).unwrap();
        let lb = publish_list(reg_b_seed, vec![w], NOW - 10);
        let lc = publish_list(reg_c_seed, vec![], NOW - 10);

        let lists_abc = [la.clone(), lb, lc.clone()];
        let rows = attributed_search(&lists_abc, "beacon", None, NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert!(matches!(&row.attribution[0].1, Standing::Delisted { reason: r, .. } if r == &reason), "expected the asserted variant");
        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { .. }), "expected the asserted variant");
        prop_assert_eq!(&row.attribution[2].1, &Standing::Silent);
        prop_assert_eq!(row.listed_by(), vec![reg_key(reg_b_seed)]);

        // Without registry B, delisted + silent yields no rows.
        prop_assert!(attributed_search(&[la, lc], "beacon", None, NOW).is_empty());
    }

    #[test]
    fn prop_attributed_search_sorts_by_name_then_world_id_and_filters_occupancy(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        occ_a in arb_occupancy(),
        occ_b in arb_occupancy(),
        filter_occ in arb_occupancy(),
    ) {
        prop_assume!(seed_a != seed_b);
        let wa = signed_world(seed_a, "SameName", 1, occ_a, NOW - 60, NOW + 3_600);
        let wb = signed_world(seed_b, "SameName", 1, occ_b, NOW - 60, NOW + 3_600);
        let list = publish_list([7u8; 32], vec![wa, wb], NOW - 10);

        let list_slice = [list];
        let all = attributed_search(&list_slice, "", None, NOW);
        prop_assert_eq!(all.len(), 2);
        prop_assert!(
            all[0].shown.announcement.announcement.world_id
                < all[1].shown.announcement.announcement.world_id
        );

        let filtered = attributed_search(&list_slice, "", Some(filter_occ), NOW);
        prop_assert!(
            filtered
                .iter()
                .all(|r| r.shown.announcement.announcement.occupancy == filter_occ)
        );
    }

    #[test]
    fn prop_row_freshness_reports_exact_seq_issued_at_and_saturating_age(
        world_seed in any::<[u8; 32]>(),
        seq in 1u64..=10_000,
        issued_offset in 0u64..=600,
        query_offset in 0u64..=1_200,
    ) {
        let issued_at = NOW - issued_offset;
        let w = signed_world(world_seed, "Fresh", seq, Occupancy::HasRoom, issued_at, NOW + 3_600);
        let list = publish_list([3u8; 32], vec![w], NOW - 10);
        let list_slice = [list];
        let rows = attributed_search(&list_slice, "", None, NOW);
        prop_assert_eq!(rows.len(), 1);

        let query_t = (NOW - 600) + query_offset;
        let f = rows[0].freshness(query_t);
        prop_assert_eq!(f.seq, seq);
        prop_assert_eq!(f.issued_at, issued_at);
        prop_assert_eq!(f.age, query_t.saturating_sub(issued_at));
    }

    #[test]
    fn prop_staleness_bound_is_max_entry_lifetime_or_max_lifetime_seconds_when_empty(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        lt_a in 60u64..=3_600,
        lt_b in 60u64..=3_600,
    ) {
        prop_assume!(seed_a != seed_b);
        let empty = publish_list([1u8; 32], vec![], NOW - 10);
        prop_assert_eq!(staleness_bound(&empty.list), MAX_LIFETIME_SECONDS);

        let wa = signed_world(seed_a, "A", 1, Occupancy::HasRoom, NOW - 60, NOW - 60 + lt_a);
        let wb = signed_world(seed_b, "B", 1, Occupancy::HasRoom, NOW - 60, NOW - 60 + lt_b);
        let list = publish_list([2u8; 32], vec![wa, wb], NOW - 10);
        prop_assert_eq!(staleness_bound(&list.list), lt_a.max(lt_b));
    }

    #[test]
    fn prop_list_freshness_accepts_at_bound_and_refuses_strictly_past_bound(
        world_seed in any::<[u8; 32]>(),
        lifetime in 120u64..=3_600,
    ) {
        let published_at = NOW - 10;
        let w = signed_world(world_seed, "Bound", 1, Occupancy::HasRoom, NOW - 60, NOW - 60 + lifetime);
        let list = publish_list([4u8; 32], vec![w], published_at);
        let bound = staleness_bound(&list.list);
        prop_assert_eq!(bound, lifetime);

        let at_bound = list_freshness(&list, published_at + bound).unwrap();
        prop_assert_eq!(at_bound.copy_age, bound);

        let past_bound = list_freshness(&list, published_at + bound + 1).unwrap_err();
        prop_assert_eq!(past_bound.bound, bound);
        prop_assert_eq!(past_bound.list.copy_age, bound + 1);
        prop_assert!(!past_bound.to_string().is_empty());
    }

    #[test]
    fn prop_fresh_search_excludes_stale_lists_from_rows_and_attribution(
        fresh_world_seed in any::<[u8; 32]>(),
        stale_world_seed in any::<[u8; 32]>(),
        fresh_reg_seed in any::<[u8; 32]>(),
        stale_reg_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(fresh_world_seed != stale_world_seed && fresh_reg_seed != stale_reg_seed);
        let w_fresh = signed_world(fresh_world_seed, "FreshWorld", 1, Occupancy::HasRoom, NOW - 60, NOW + 3_600);
        let fresh_list = publish_list(fresh_reg_seed, vec![w_fresh], NOW - 10);

        // Stale list: published at NOW - 1_000 with a 300s lifetime announcement (expires_at > NOW? No, even if live or short-lived, copy_age=1000 > bound=300).
        let w_stale = signed_world(stale_world_seed, "StaleWorld", 1, Occupancy::HasRoom, NOW - 1_100, NOW - 800);
        let stale_list = publish_list(stale_reg_seed, vec![w_stale], NOW - 1_000);

        let lists = [fresh_list, stale_list];
        let res = fresh_search(&lists, "", None, NOW);
        prop_assert_eq!(res.lists.len(), 1);
        prop_assert_eq!(res.lists[0].registry_key, reg_key(fresh_reg_seed));
        prop_assert_eq!(res.refused.len(), 1);
        prop_assert_eq!(res.refused[0].list.registry_key, reg_key(stale_reg_seed));
        prop_assert_eq!(res.rows.len(), 1);
        prop_assert_eq!(res.rows[0].shown.announcement.announcement.name.as_str(), "FreshWorld");
        prop_assert_eq!(res.rows[0].attribution.len(), 1);
        prop_assert_eq!(res.rows[0].attribution[0].0, reg_key(fresh_reg_seed));
    }
}
