//! Property-based tests for `id_sync::registry_query` (Crate Audit 1A, Run 2317).
//!
//! Covers `staleness_bound` max-lifetime calculation and empty-list default,
//! `list_freshness` exact-boundary acceptance vs. `StaleList` refusal,
//! `fresh_search` stale-list filtering and attribution isolation, and
//! `attributed_search` highest-`seq` selection, `listed_by` ordering,
//! `Standing::Delisted` reporting, and `RowFreshness` calculation.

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

fn make_announcement(
    world_seed: [u8; 32],
    name: &str,
    seq: u64,
    issued_at: u64,
    lifetime: u64,
) -> Result<SignedAnnouncement, String> {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: name.to_owned(),
            description: "audit world".to_owned(),
            subject: Subject::Endpoint {
                node_id: [5u8; 32],
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["audit".to_owned()],
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(lifetime),
            seq,
            facts_hash: None,
        },
    )
    .map_err(|e| format!("sign announcement failed: {e}"))
}

proptest! {
    #[test]
    fn staleness_bound_and_list_freshness_enforce_exact_max_lifetime_boundary(
        reg_seed in any::<[u8; 32]>(),
        w1_seed in any::<[u8; 32]>(),
        w2_seed in any::<[u8; 32]>(),
        life1 in 60u64..3_600,
        life2 in 60u64..7_200,
    ) {
        prop_assume!(w1_seed != w2_seed);
        let Ok(mut reg) = Registry::new(SigningKey::from_bytes(&reg_seed), "bounds-test") else {
            return Err(TestCaseError::fail("Registry::new failed"));
        };

        // Empty list defaults to MAX_LIFETIME_SECONDS.
        let Ok(empty_list) = reg.publish(BASE_NOW) else {
            return Err(TestCaseError::fail("empty publish failed"));
        };
        prop_assert_eq!(staleness_bound(&empty_list.list), MAX_LIFETIME_SECONDS);

        // Non-empty list uses max(expires_at - issued_at).
        let Ok(a1) = make_announcement(w1_seed, "Alpha", 1, BASE_NOW, life1) else {
            return Err(TestCaseError::fail("make a1 failed"));
        };
        let Ok(a2) = make_announcement(w2_seed, "Beta", 1, BASE_NOW, life2) else {
            return Err(TestCaseError::fail("make a2 failed"));
        };
        if reg.include(a1, BASE_NOW).is_err() || reg.include(a2, BASE_NOW).is_err() {
            return Err(TestCaseError::fail("include failed"));
        }
        let published_at = BASE_NOW + 10;
        let Ok(list) = reg.publish(published_at) else {
            return Err(TestCaseError::fail("publish failed"));
        };

        let expected_bound = life1.max(life2);
        prop_assert_eq!(staleness_bound(&list.list), expected_bound);

        // Exact boundary is accepted; 1 second past is refused as StaleList.
        let at_edge = published_at.saturating_add(expected_bound);
        let Ok(fresh) = list_freshness(&list, at_edge) else {
            return Err(TestCaseError::fail("list_freshness rejected exact boundary"));
        };
        prop_assert_eq!(fresh.copy_age, expected_bound);
        prop_assert_eq!(fresh.published_at, published_at);

        let past_edge = at_edge.saturating_add(1);
        let Err(stale) = list_freshness(&list, past_edge) else {
            return Err(TestCaseError::fail("list_freshness accepted stale list"));
        };
        prop_assert_eq!(stale.bound, expected_bound);
        prop_assert_eq!(stale.list.copy_age, expected_bound + 1);

        // Asking before published_at saturates copy_age to 0.
        let Ok(early) = list_freshness(&list, published_at.saturating_sub(50)) else {
            return Err(TestCaseError::fail("list_freshness rejected early timestamp"));
        };
        prop_assert_eq!(early.copy_age, 0);
    }

    #[test]
    fn fresh_search_excludes_stale_lists_and_attributed_search_picks_highest_seq(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        reg_c_seed in any::<[u8; 32]>(),
        seq_low in 1u64..500,
        seq_delta in 1u64..500,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed && reg_b_seed != reg_c_seed && reg_a_seed != reg_c_seed);
        let world_id = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let seq_high = seq_low.saturating_add(seq_delta);
        let lifetime = 3_600u64;

        let Ok(ann_low) = make_announcement(world_seed, "Harbor", seq_low, BASE_NOW - 100, lifetime) else {
            return Err(TestCaseError::fail("make ann_low failed"));
        };
        let Ok(ann_high) = make_announcement(world_seed, "Harbor", seq_high, BASE_NOW - 50, lifetime) else {
            return Err(TestCaseError::fail("make ann_high failed"));
        };

        let Ok(mut reg_a) = Registry::new(SigningKey::from_bytes(&reg_a_seed), "a") else {
            return Err(TestCaseError::fail("reg_a init failed"));
        };
        let Ok(mut reg_b) = Registry::new(SigningKey::from_bytes(&reg_b_seed), "b") else {
            return Err(TestCaseError::fail("reg_b init failed"));
        };
        let Ok(mut reg_c) = Registry::new(SigningKey::from_bytes(&reg_c_seed), "c") else {
            return Err(TestCaseError::fail("reg_c init failed"));
        };

        if reg_a.include(ann_low, BASE_NOW - 90).is_err()
            || reg_b.include(ann_high, BASE_NOW - 40).is_err()
            || reg_c.delist(world_id, "removed", BASE_NOW - 30).is_err()
        {
            return Err(TestCaseError::fail("registry mutation failed"));
        }

        let Ok(list_a) = reg_a.publish(BASE_NOW - 80) else {
            return Err(TestCaseError::fail("publish a failed"));
        };
        let Ok(list_b) = reg_b.publish(BASE_NOW - 30) else {
            return Err(TestCaseError::fail("publish b failed"));
        };
        let Ok(list_c) = reg_c.publish(BASE_NOW - 20) else {
            return Err(TestCaseError::fail("publish c failed"));
        };

        let all = [list_a.clone(), list_b.clone(), list_c];
        let rows = attributed_search(&all, "harbor", Some(Occupancy::HasRoom), BASE_NOW);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_high);
        let rf = row.freshness(BASE_NOW);
        prop_assert_eq!(rf.seq, seq_high);
        prop_assert_eq!(rf.issued_at, BASE_NOW - 50);
        prop_assert_eq!(rf.age, 50);

        let key_a = SigningKey::from_bytes(&reg_a_seed).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&reg_b_seed).verifying_key().to_bytes();
        prop_assert_eq!(row.listed_by(), vec![key_a, key_b]);
        prop_assert!(
            matches!(row.attribution[2].1, Standing::Delisted { .. }),
            "expected Standing::Delisted"
        );

        // fresh_search at BASE_NOW + lifetime + 10 must refuse list_a (older than lifetime)
        // while still evaluating list_b if fresh, or refusing both when stale.
        let search_now = BASE_NOW - 80 + lifetime + 1;
        let lists = [list_a, list_b];
        let fs = fresh_search(&lists, "harbor", None, search_now);
        prop_assert_eq!(fs.refused.len(), 1);
        prop_assert_eq!(fs.lists.len(), 1);
        prop_assert_eq!(fs.lists[0].registry_key, key_b);
    }
}
