//! Property-based tests for `registry_query`.

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_763_500_000;

fn make_listed(
    seed: [u8; 32],
    name: &str,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
) -> Option<SignedAnnouncement> {
    let key = SigningKey::from_bytes(&seed);
    let mut node_id = seed;
    node_id[0] ^= 0xff;
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement).ok()
}

proptest! {
    #[test]
    fn staleness_bound_and_list_freshness_threshold(
        reg_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        lifetime_a in 60u64..86_400u64,
        lifetime_b in 60u64..86_400u64,
        extra_age in 1u64..3_600u64,
    ) {
        let reg_res = Registry::new(SigningKey::from_bytes(&reg_seed), "freshness");
        prop_assert!(reg_res.is_ok());
        if let Ok(mut reg) = reg_res {
            // Empty list defaults staleness_bound to MAX_LIFETIME_SECONDS.
            if let Ok(empty_list) = reg.publish(BASE_NOW) {
                prop_assert_eq!(staleness_bound(&empty_list.list), MAX_LIFETIME_SECONDS);
                prop_assert!(
                    list_freshness(&empty_list, BASE_NOW + MAX_LIFETIME_SECONDS).is_ok()
                );
                prop_assert!(
                    list_freshness(&empty_list, BASE_NOW + MAX_LIFETIME_SECONDS + extra_age).is_err()
                );
            }

            let mut seed_b = world_seed;
            seed_b[0] = seed_b[0].wrapping_add(1);
            if let (Some(a), Some(b)) = (
                make_listed(world_seed, "alpha", 1, BASE_NOW, lifetime_a),
                make_listed(seed_b, "beta", 1, BASE_NOW, lifetime_b),
            ) {
                prop_assert!(reg.include(a, BASE_NOW + 1).is_ok());
                prop_assert!(reg.include(b, BASE_NOW + 1).is_ok());
                if let Ok(published) = reg.publish(BASE_NOW + 2) {
                    let expected_bound = lifetime_a.max(lifetime_b);
                    prop_assert_eq!(staleness_bound(&published.list), expected_bound);

                    let at_boundary = published.list.published_at + expected_bound;
                    let ok_res = list_freshness(&published, at_boundary);
                    prop_assert!(ok_res.is_ok());
                    if let Ok(fresh) = ok_res {
                        prop_assert_eq!(fresh.copy_age, expected_bound);
                    }

                    let past_boundary = at_boundary + extra_age;
                    let err_res = list_freshness(&published, past_boundary);
                    prop_assert!(err_res.is_err());
                    if let Err(stale) = err_res {
                        prop_assert_eq!(stale.bound, expected_bound);
                        prop_assert_eq!(stale.list.copy_age, expected_bound + extra_age);
                    }
                }
            }
        }
    }

    #[test]
    fn attributed_search_picks_highest_seq_and_never_vetoes_on_tombstone(
        reg1_seed in any::<[u8; 32]>(),
        reg2_seed in any::<[u8; 32]>(),
        world_seed in any::<[u8; 32]>(),
        seq_1 in 1u64..1_000u64,
        seq_2 in 1u64..1_000u64,
        reg2_mode in 0u8..3u8,
        age_offset in 0u64..1_000u64,
    ) {
        let r1_res = Registry::new(SigningKey::from_bytes(&reg1_seed), "r1");
        let r2_res = Registry::new(SigningKey::from_bytes(&reg2_seed), "r2");
        prop_assert!(r1_res.is_ok() && r2_res.is_ok());

        if let (Ok(mut r1), Ok(mut r2)) = (r1_res, r2_res) {
            let world_key = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
            let lifetime = 10_000u64;
            if let Some(a1) = make_listed(world_seed, "shared-world", seq_1, BASE_NOW, lifetime) {
                prop_assert!(r1.include(a1, BASE_NOW + 1).is_ok());
            }
            match reg2_mode {
                0 => {
                    if let Some(a2) = make_listed(world_seed, "shared-world", seq_2, BASE_NOW, lifetime) {
                        prop_assert!(r2.include(a2, BASE_NOW + 1).is_ok());
                    }
                }
                1 => {
                    prop_assert!(r2.delist(world_key, "disagreement", BASE_NOW + 1).is_ok());
                }
                _ => {
                    // Silent in r2
                }
            }

            if let (Ok(l1), Ok(l2)) = (r1.publish(BASE_NOW + 2), r2.publish(BASE_NOW + 2)) {
                let lists = vec![l1, l2];
                let query_now = BASE_NOW + age_offset;
                let rows = attributed_search(&lists, "", None, query_now);

                prop_assert_eq!(rows.len(), 1);
                let row = &rows[0];
                let expected_seq = if reg2_mode == 0 { seq_1.max(seq_2) } else { seq_1 };
                prop_assert_eq!(row.shown.announcement.announcement.seq, expected_seq);
                prop_assert_eq!(row.freshness(query_now).age, age_offset);
                prop_assert_eq!(row.attribution.len(), 2);
                prop_assert_eq!(row.attribution[0].0, r1.registry_key());
                prop_assert_eq!(row.attribution[1].0, r2.registry_key());
                prop_assert!(matches!(row.attribution[0].1, Standing::Listed { .. }), "expected Standing::Listed");
                match reg2_mode {
                    0 => {
                        prop_assert!(matches!(row.attribution[1].1, Standing::Listed { .. }), "expected Standing::Listed");
                        prop_assert_eq!(row.listed_by().len(), 2);
                    }
                    1 => {
                        prop_assert!(matches!(row.attribution[1].1, Standing::Delisted { .. }), "expected Standing::Delisted");
                        prop_assert_eq!(row.listed_by().len(), 1);
                    }
                    _ => {
                        prop_assert_eq!(&row.attribution[1].1, &Standing::Silent);
                        prop_assert_eq!(row.listed_by().len(), 1);
                    }
                }
            }
        }
    }

    #[test]
    fn fresh_search_excludes_stale_lists_and_orders_by_name_then_world_id(
        names in prop::collection::vec("[a-z]{3,8}", 1..8),
    ) {
        let fresh_reg_res = Registry::new(SigningKey::from_bytes(&[10u8; 32]), "fresh");
        let stale_reg_res = Registry::new(SigningKey::from_bytes(&[20u8; 32]), "stale");
        prop_assert!(fresh_reg_res.is_ok() && stale_reg_res.is_ok());

        if let (Ok(mut fresh_reg), Ok(mut stale_reg)) = (fresh_reg_res, stale_reg_res) {
            let query_now = BASE_NOW + 5_000;
            for (idx, name) in names.iter().enumerate() {
                let seed = [(idx as u8).wrapping_add(1); 32];
                if let Some(ann) = make_listed(seed, name, 1, BASE_NOW, 10_000) {
                    prop_assert!(fresh_reg.include(ann, BASE_NOW + 1).is_ok());
                }
            }
            if let Some(stale_ann) = make_listed([99u8; 32], "stale-only", 1, BASE_NOW, 1_000) {
                prop_assert!(stale_reg.include(stale_ann, BASE_NOW + 1).is_ok());
            }

            if let (Ok(fresh_list), Ok(stale_list)) = (
                fresh_reg.publish(BASE_NOW + 10),
                stale_reg.publish(BASE_NOW + 10),
            ) {
                let all = vec![fresh_list, stale_list];
                let result = fresh_search(&all, "", None, query_now);
                prop_assert_eq!(result.lists.len(), 1);
                prop_assert_eq!(result.refused.len(), 1);
                prop_assert_eq!(result.lists.len() + result.refused.len(), all.len());

                for row in &result.rows {
                    prop_assert_eq!(row.attribution.len(), result.lists.len());
                }
                for pair in result.rows.windows(2) {
                    let a = &pair[0].shown.announcement.announcement;
                    let b = &pair[1].shown.announcement.announcement;
                    prop_assert!(
                        (a.name.as_str(), &a.world_id) < (b.name.as_str(), &b.world_id)
                    );
                }
            }
        }
    }
}
