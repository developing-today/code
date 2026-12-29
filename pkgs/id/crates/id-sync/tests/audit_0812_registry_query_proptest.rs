//! Property-based tests for `id_sync::registry_query` attributed search and freshness invariants (#4406, #25105).

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::registry::Registry;
use id_sync::registry_query::{
    Standing, attributed_search, fresh_search, list_freshness, staleness_bound,
};
use proptest::prelude::*;

fn sign_world(
    world_seed: [u8; 32],
    node_id: [u8; 32],
    name: &str,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&world_seed);
    let announcement = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "registry query proptest world".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy,
        tags: vec!["query".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, announcement)
        .map_err(|err| TestCaseError::fail(format!("failed to sign announcement: {err:#}")))
}

fn new_registry(seed: [u8; 32], policy: &str) -> Result<Registry, TestCaseError> {
    Registry::new(SigningKey::from_bytes(&seed), policy)
        .map_err(|err| TestCaseError::fail(format!("failed to create registry: {err:#}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn attributed_search_union_picks_highest_seq_and_preserves_registry_order(
        world_seed in any::<[u8; 32]>(),
        reg_a_seed in any::<[u8; 32]>(),
        reg_b_seed in any::<[u8; 32]>(),
        reg_c_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq_a in 1u64..=10_000,
        seq_b in 1u64..=10_000,
        issued_at in 1_700_000_000u64..1_800_000_000,
        age_offset in 0u64..=1_800,
    ) {
        prop_assume!(reg_a_seed != reg_b_seed && reg_b_seed != reg_c_seed && reg_a_seed != reg_c_seed);
        prop_assume!(seq_a != seq_b);

        let expires_at = issued_at.saturating_add(7_200);
        let world_id = SigningKey::from_bytes(&world_seed)
            .verifying_key()
            .to_bytes();

        let ann_a = sign_world(world_seed, node_id, "Harbor", Occupancy::HasRoom, issued_at, expires_at, seq_a)?;
        let ann_b = sign_world(world_seed, node_id, "Harbor", Occupancy::HasRoom, issued_at, expires_at, seq_b)?;

        let mut reg_a = new_registry(reg_a_seed, "policy A")?;
        let mut reg_b = new_registry(reg_b_seed, "policy B")?;
        let mut reg_c = new_registry(reg_c_seed, "policy C")?;

        if reg_a.include(ann_a.clone(), issued_at).is_err()
            || reg_b.include(ann_b, issued_at).is_err()
            || reg_c.include(ann_a, issued_at).is_err()
            || reg_c.delist(world_id, "policy removal", issued_at + 10).is_err()
        {
            return Err(TestCaseError::fail("registry setup failed"));
        }

        let (Ok(list_a), Ok(list_b), Ok(list_c)) = (
            reg_a.publish(issued_at),
            reg_b.publish(issued_at),
            reg_c.publish(issued_at + 10),
        ) else {
            return Err(TestCaseError::fail("registry publish failed"));
        };

        let key_a = reg_a.registry_key();
        let key_b = reg_b.registry_key();
        let key_c = reg_c.registry_key();
        let now = issued_at.saturating_add(age_offset);

        let lists = vec![list_a, list_c, list_b];
        let rows = attributed_search(&lists, "", None, now);
        prop_assert_eq!(rows.len(), 1);
        let row = &rows[0];
        prop_assert_eq!(row.shown.announcement.announcement.seq, seq_a.max(seq_b));
        prop_assert_eq!(row.attribution.len(), 3);
        prop_assert_eq!(row.attribution[0].0, key_a);
        prop_assert_eq!(row.attribution[1].0, key_c);
        prop_assert_eq!(row.attribution[2].0, key_b);
        prop_assert!(matches!(row.attribution[0].1, Standing::Listed { seq, .. } if seq == seq_a), "expected Standing::Listed");
        prop_assert!(matches!(row.attribution[1].1, Standing::Delisted { .. }), "expected Standing::Delisted");
        prop_assert!(matches!(row.attribution[2].1, Standing::Listed { seq, .. } if seq == seq_b), "expected Standing::Listed");
        prop_assert_eq!(row.listed_by(), vec![key_a, key_b]);

        let freshness = row.freshness(now);
        prop_assert_eq!(freshness.seq, seq_a.max(seq_b));
        prop_assert_eq!(freshness.issued_at, issued_at);
        prop_assert_eq!(freshness.age, age_offset);
    }

    #[test]
    fn silent_and_delisted_registries_appear_without_vetoing_live_listing(
        world_seed in any::<[u8; 32]>(),
        reg_live_seed in any::<[u8; 32]>(),
        reg_silent_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
    ) {
        prop_assume!(reg_live_seed != reg_silent_seed);
        let expires_at = issued_at.saturating_add(3_600);
        let ann = sign_world(world_seed, node_id, "Beacon", Occupancy::NearFull, issued_at, expires_at, 1)?;

        let mut reg_live = new_registry(reg_live_seed, "live policy")?;
        let mut reg_silent = new_registry(reg_silent_seed, "silent policy")?;
        if reg_live.include(ann, issued_at).is_err() {
            return Err(TestCaseError::fail("include failed"));
        }
        let (Ok(list_live), Ok(list_silent)) = (reg_live.publish(issued_at), reg_silent.publish(issued_at)) else {
            return Err(TestCaseError::fail("publish failed"));
        };

        let lists = vec![list_live, list_silent];
        let rows = attributed_search(&lists, "beacon", Some(Occupancy::NearFull), issued_at);
        prop_assert_eq!(rows.len(), 1);
        prop_assert_eq!(&rows[0].attribution[1].1, &Standing::Silent);
        prop_assert_eq!(rows[0].listed_by(), vec![reg_live.registry_key()]);

        let wrong_occ = attributed_search(&lists, "beacon", Some(Occupancy::Full), issued_at);
        prop_assert!(wrong_occ.is_empty());
    }

    #[test]
    fn staleness_bound_and_list_freshness_enforce_exact_boundary(
        world_seed in any::<[u8; 32]>(),
        reg_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        lifetime in 2u64..=MAX_LIFETIME_SECONDS,
        extra in 1u64..=10_000,
    ) {
        let expires_at = issued_at.saturating_add(lifetime);
        let ann = sign_world(world_seed, node_id, "Harbor", Occupancy::HasRoom, issued_at, expires_at, 1)?;

        let mut empty_reg = new_registry(reg_seed, "empty policy")?;
        let Ok(empty_list) = empty_reg.publish(issued_at) else {
            return Err(TestCaseError::fail("empty publish failed"));
        };
        prop_assert_eq!(staleness_bound(&empty_list.list), MAX_LIFETIME_SECONDS);

        let mut reg = new_registry(reg_seed, "timed policy")?;
        if reg.include(ann, issued_at).is_err() {
            return Err(TestCaseError::fail("include failed"));
        }
        let Ok(list) = reg.publish(issued_at) else {
            return Err(TestCaseError::fail("publish failed"));
        };

        prop_assert_eq!(staleness_bound(&list.list), lifetime);

        let at_bound = issued_at.saturating_add(lifetime);
        let Ok(fresh) = list_freshness(&list, at_bound) else {
            return Err(TestCaseError::fail("list should be fresh at exact bound"));
        };
        prop_assert_eq!(fresh.copy_age, lifetime);

        let past_bound = at_bound.saturating_add(extra);
        let Err(stale) = list_freshness(&list, past_bound) else {
            return Err(TestCaseError::fail("list should be stale past bound"));
        };
        prop_assert_eq!(stale.bound, lifetime);
        prop_assert_eq!(stale.list.copy_age, lifetime.saturating_add(extra));
    }

    #[test]
    fn fresh_search_excludes_stale_lists_from_rows_and_attribution(
        world_seed in any::<[u8; 32]>(),
        reg_fresh_seed in any::<[u8; 32]>(),
        reg_stale_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        issued_at in 1_700_000_000u64..1_800_000_000,
        short_lifetime in 60u64..=3_600,
    ) {
        prop_assume!(reg_fresh_seed != reg_stale_seed);
        let short_expires = issued_at.saturating_add(short_lifetime);
        let long_expires = issued_at.saturating_add(short_lifetime.saturating_mul(2));

        let ann_stale = sign_world(world_seed, node_id, "Harbor", Occupancy::HasRoom, issued_at, short_expires, 1)?;
        let ann_fresh = sign_world(world_seed, node_id, "Harbor", Occupancy::HasRoom, issued_at, long_expires, 2)?;

        let mut reg_stale = new_registry(reg_stale_seed, "stale policy")?;
        let mut reg_fresh = new_registry(reg_fresh_seed, "fresh policy")?;
        if reg_stale.include(ann_stale, issued_at).is_err()
            || reg_fresh.include(ann_fresh, issued_at).is_err()
        {
            return Err(TestCaseError::fail("include failed"));
        }
        let (Ok(list_stale), Ok(list_fresh)) = (
            reg_stale.publish(issued_at),
            reg_fresh.publish(issued_at),
        ) else {
            return Err(TestCaseError::fail("publish failed"));
        };

        // At now = issued_at + short_lifetime + 1: list_stale is stale, list_fresh is still fresh and live.
        let now = issued_at.saturating_add(short_lifetime).saturating_add(1);
        let lists = vec![list_stale, list_fresh];
        let result = fresh_search(&lists, "", None, now);

        prop_assert_eq!(result.lists.len(), 1);
        prop_assert_eq!(result.refused.len(), 1);
        prop_assert_eq!(result.lists[0].registry_key, reg_fresh.registry_key());
        prop_assert_eq!(result.refused[0].list.registry_key, reg_stale.registry_key());
        prop_assert_eq!(result.rows.len(), 1);
        prop_assert_eq!(result.rows[0].attribution.len(), 1);
        prop_assert_eq!(result.rows[0].attribution[0].0, reg_fresh.registry_key());
    }
}
