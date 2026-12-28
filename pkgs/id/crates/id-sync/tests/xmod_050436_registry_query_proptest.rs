//! Property-based invariants for `id_sync::registry_query` (#10712).
//!
//! Covers:
//! - `staleness_bound` and `list_freshness` exact boundary behavior (`copy_age <= bound` vs `> bound`).
//! - `attributed_search` union deduplication, `(name, world_id)` ordering, per-registry attribution
//!   preservation, tombstone non-veto, `listed_by`, and `RowFreshness` saturating age.
//! - Dedupe-before-filter semantics (stale `seq = 1` metadata cannot match when a fresher `seq = 2`
//!   announcement exists) and ASCII case/whitespace folding.
//! - `fresh_search` partitioning of fresh vs. refused lists and exclusion of stale lists from rows
//!   and attribution.

use std::collections::BTreeSet;

use anyhow::{Result, ensure};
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

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sign_world(
    seed: u8,
    seq: u64,
    name: String,
    description: String,
    tag: String,
    occupancy: Occupancy,
    issued_at: u64,
    expires_at: u64,
) -> Result<SignedAnnouncement> {
    let key = signing_key(seed);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name,
        description,
        subject: Subject::Endpoint {
            node_id: [0x33; 32],
            relay: None,
        },
        occupancy,
        tags: vec![tag],
        visibility: Visibility::Listed,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann)
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_ascii_word() -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 2..=9)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

proptest! {
    #[test]
    fn staleness_bound_and_list_freshness_boundary_invariants(
        lifetimes in proptest::collection::vec(60u64..=3_600u64, 1..=6),
        extra_stale in 1u64..=10_000u64,
    ) {
        let mut reg = Registry::new(signing_key(201), "policy")
            .map_err(|e| TestCaseError::fail(format!("registry new failed: {e}")))?;
        let issued_at = NOW.saturating_sub(50);
        let mut expected_max = 0u64;

        for (idx, lifetime) in lifetimes.iter().enumerate() {
            let seed = u8::try_from(idx.saturating_add(1))
                .map_err(|e| TestCaseError::fail(format!("seed overflow: {e}")))?;
            let ann = sign_world(
                seed,
                1,
                format!("world-{idx}"),
                "desc".to_owned(),
                "tag".to_owned(),
                Occupancy::HasRoom,
                issued_at,
                issued_at.saturating_add(*lifetime),
            )
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;
            reg.include(ann, issued_at.saturating_add(5))
                .map_err(|e| TestCaseError::fail(format!("include failed: {e}")))?;
            if *lifetime > expected_max {
                expected_max = *lifetime;
            }
        }

        let published_at = NOW;
        let signed_list = reg
            .publish(published_at)
            .map_err(|e| TestCaseError::fail(format!("publish failed: {e}")))?;

        let bound = staleness_bound(&signed_list.list);
        prop_assert_eq!(bound, expected_max);

        // Before published_at: copy_age saturates to 0 and list is fresh.
        let before = list_freshness(&signed_list, published_at.saturating_sub(10))
            .map_err(|e| TestCaseError::fail(format!("expected fresh before publish: {e}")))?;
        prop_assert_eq!(before.copy_age, 0);
        prop_assert_eq!(before.published_at, published_at);

        // Exact boundary (copy_age == bound): still fresh.
        let at_bound = list_freshness(&signed_list, published_at.saturating_add(bound))
            .map_err(|e| TestCaseError::fail(format!("expected fresh at bound: {e}")))?;
        prop_assert_eq!(at_bound.copy_age, bound);

        // Strictly past boundary (copy_age > bound): refused as StaleList.
        let stale_now = published_at
            .saturating_add(bound)
            .saturating_add(extra_stale);
        let Err(stale) = list_freshness(&signed_list, stale_now) else {
            return Err(TestCaseError::fail("expected StaleList past bound"));
        };
        prop_assert_eq!(stale.bound, bound);
        prop_assert_eq!(stale.list.copy_age, bound.saturating_add(extra_stale));
        let rendered = stale.to_string();
        prop_assert!(rendered.contains(&bound.to_string()));
        prop_assert!(rendered.contains(&stale.list.copy_age.to_string()));
    }

    #[test]
    fn attributed_search_union_dedupe_ordering_and_non_veto_invariants(
        specs in proptest::collection::vec(
            (1u8..=40u8, arb_ascii_word(), arb_occupancy(), 1u64..=10u64, 1u64..=10u64),
            1..=7
        ),
        delist_reason in arb_ascii_word(),
    ) {
        let mut reg_a = Registry::new(signing_key(210), "reg a")
            .map_err(|e| TestCaseError::fail(format!("reg_a new failed: {e}")))?;
        let mut reg_b = Registry::new(signing_key(211), "reg b")
            .map_err(|e| TestCaseError::fail(format!("reg_b new failed: {e}")))?;
        let mut reg_c = Registry::new(signing_key(212), "reg c")
            .map_err(|e| TestCaseError::fail(format!("reg_c new failed: {e}")))?;

        let mut seen = BTreeSet::new();
        let mut expected_max_seq = std::collections::BTreeMap::new();
        for (seed, name, occ, seq_a, seq_b) in &specs {
            let wid = signing_key(*seed).verifying_key().to_bytes();
            if !seen.insert(wid) {
                continue;
            }
            let ann_a = sign_world(
                *seed,
                *seq_a,
                name.clone(),
                "desc".to_owned(),
                "tag".to_owned(),
                *occ,
                NOW.saturating_sub(60),
                NOW.saturating_add(3_600),
            )
            .map_err(|e| TestCaseError::fail(format!("sign a failed: {e}")))?;
            reg_a
                .include(ann_a, NOW.saturating_sub(30))
                .map_err(|e| TestCaseError::fail(format!("include a failed: {e}")))?;

            let ann_b = sign_world(
                *seed,
                *seq_b,
                name.clone(),
                "desc".to_owned(),
                "tag".to_owned(),
                *occ,
                NOW.saturating_sub(60),
                NOW.saturating_add(3_600),
            )
            .map_err(|e| TestCaseError::fail(format!("sign b failed: {e}")))?;
            reg_b
                .include(ann_b, NOW.saturating_sub(25))
                .map_err(|e| TestCaseError::fail(format!("include b failed: {e}")))?;

            expected_max_seq.insert(wid, (*seq_a).max(*seq_b));
        }

        // Dedicated world delisted in reg_a, listed live in reg_b, silent in reg_c.
        let disputed_seed = 99u8;
        let disputed_wid = signing_key(disputed_seed).verifying_key().to_bytes();
        let disputed_ann = sign_world(
            disputed_seed,
            2,
            "disputed".to_owned(),
            "alive".to_owned(),
            "tag".to_owned(),
            Occupancy::HasRoom,
            NOW.saturating_sub(45),
            NOW.saturating_add(3_600),
        )
        .map_err(|e| TestCaseError::fail(format!("sign disputed failed: {e}")))?;
        reg_a
            .include(disputed_ann.clone(), NOW.saturating_sub(35))
            .map_err(|e| TestCaseError::fail(format!("include disputed a failed: {e}")))?;
        reg_a
            .delist(disputed_wid, &delist_reason, NOW.saturating_sub(20))
            .map_err(|e| TestCaseError::fail(format!("delist disputed a failed: {e}")))?;
        reg_b
            .include(disputed_ann, NOW.saturating_sub(20))
            .map_err(|e| TestCaseError::fail(format!("include disputed b failed: {e}")))?;
        expected_max_seq.insert(disputed_wid, 2);

        let list_a = reg_a
            .publish(NOW.saturating_sub(10))
            .map_err(|e| TestCaseError::fail(format!("publish a failed: {e}")))?;
        let list_b = reg_b
            .publish(NOW.saturating_sub(10))
            .map_err(|e| TestCaseError::fail(format!("publish b failed: {e}")))?;
        let list_c = reg_c
            .publish(NOW.saturating_sub(10))
            .map_err(|e| TestCaseError::fail(format!("publish c failed: {e}")))?;

        let key_a = list_a.list.registry_key;
        let key_b = list_b.list.registry_key;
        let key_c = list_c.list.registry_key;
        let registries: Vec<SignedRegistryList> = vec![list_a, list_b, list_c];

        let rows = attributed_search(&registries, "", None, NOW);
        prop_assert_eq!(rows.len(), expected_max_seq.len());

        // Rows sorted by (name, world_id).
        for pair in rows.windows(2) {
            let a = &pair[0].shown.announcement.announcement;
            let b = &pair[1].shown.announcement.announcement;
            prop_assert!((&a.name, &a.world_id) <= (&b.name, &b.world_id));
        }

        let mut saw_disputed = false;
        for row in &rows {
            let ann = &row.shown.announcement.announcement;
            prop_assert_eq!(expected_max_seq.get(&ann.world_id), Some(&ann.seq));
            prop_assert_eq!(row.attribution.len(), 3);
            prop_assert_eq!(row.attribution[0].0, key_a);
            prop_assert_eq!(row.attribution[1].0, key_b);
            prop_assert_eq!(row.attribution[2].0, key_c);
            prop_assert_eq!(&row.attribution[2].1, &Standing::Silent);
            prop_assert!(!row.listed_by().is_empty());

            let fresh_now = row.freshness(NOW);
            prop_assert_eq!(fresh_now.seq, ann.seq);
            prop_assert_eq!(fresh_now.issued_at, ann.issued_at);
            prop_assert_eq!(fresh_now.age, NOW.saturating_sub(ann.issued_at));
            prop_assert_eq!(row.freshness(ann.issued_at.saturating_sub(5)).age, 0);

            if ann.world_id == disputed_wid {
                saw_disputed = true;
                prop_assert!(matches!(
                    &row.attribution[0].1,
                    Standing::Delisted { reason, .. } if reason == &delist_reason
                ), "expected Delisted standing with matching reason");
                prop_assert!(matches!(
                    row.attribution[1].1,
                    Standing::Listed { seq: 2, .. }
                ), "expected Listed standing with seq 2");
                prop_assert_eq!(row.listed_by(), vec![key_b]);
            }
        }
        prop_assert!(saw_disputed);
    }

    #[test]
    fn attributed_search_filters_after_dedupe_and_folds_ascii_case(
        seed in 1u8..=80u8,
        old_base in arb_ascii_word(),
        new_base in arb_ascii_word(),
        seq_old in 1u64..=20u64,
        seq_delta in 1u64..=20u64,
    ) {
        let old_name = format!("old-{old_base}");
        let new_name = format!("new-{new_base}");

        let mut reg_old = Registry::new(signing_key(220), "old")
            .map_err(|e| TestCaseError::fail(format!("reg_old failed: {e}")))?;
        let mut reg_new = Registry::new(signing_key(221), "new")
            .map_err(|e| TestCaseError::fail(format!("reg_new failed: {e}")))?;

        let ann_old = sign_world(
            seed,
            seq_old,
            old_name.clone(),
            "stale-desc".to_owned(),
            "stale-tag".to_owned(),
            Occupancy::HasRoom,
            NOW.saturating_sub(60),
            NOW.saturating_add(3_600),
        )
        .map_err(|e| TestCaseError::fail(format!("sign old failed: {e}")))?;
        reg_old
            .include(ann_old, NOW.saturating_sub(30))
            .map_err(|e| TestCaseError::fail(format!("include old failed: {e}")))?;

        let ann_new = sign_world(
            seed,
            seq_old.saturating_add(seq_delta),
            new_name.clone(),
            "fresh-desc".to_owned(),
            "fresh-tag".to_owned(),
            Occupancy::Full,
            NOW.saturating_sub(50),
            NOW.saturating_add(3_600),
        )
        .map_err(|e| TestCaseError::fail(format!("sign new failed: {e}")))?;
        reg_new
            .include(ann_new, NOW.saturating_sub(20))
            .map_err(|e| TestCaseError::fail(format!("include new failed: {e}")))?;

        let lists = vec![
            reg_old
                .publish(NOW.saturating_sub(10))
                .map_err(|e| TestCaseError::fail(format!("publish old failed: {e}")))?,
            reg_new
                .publish(NOW.saturating_sub(10))
                .map_err(|e| TestCaseError::fail(format!("publish new failed: {e}")))?,
        ];

        // Superseded name or occupancy must NOT match.
        prop_assert!(attributed_search(&lists, &old_name, None, NOW).is_empty());
        prop_assert!(attributed_search(&lists, "", Some(Occupancy::HasRoom), NOW).is_empty());

        // Current name (uppercase + padded) and occupancy MUST match the fresher seq.
        let padded_upper = format!("  {}  ", new_name.to_ascii_uppercase());
        let matched = attributed_search(&lists, &padded_upper, Some(Occupancy::Full), NOW);
        prop_assert_eq!(matched.len(), 1);
        prop_assert_eq!(
            matched[0].shown.announcement.announcement.seq,
            seq_old.saturating_add(seq_delta)
        );
    }

    #[test]
    fn fresh_search_partitions_lists_and_excludes_stale_attribution(
        fresh_seed in 1u8..=50u8,
        stale_seed in 51u8..=100u8,
        fresh_name in arb_ascii_word(),
        stale_name in arb_ascii_word(),
    ) {
        let mut reg_fresh = Registry::new(signing_key(230), "fresh")
            .map_err(|e| TestCaseError::fail(format!("reg_fresh failed: {e}")))?;
        let mut reg_stale = Registry::new(signing_key(231), "stale")
            .map_err(|e| TestCaseError::fail(format!("reg_stale failed: {e}")))?;

        let ann_fresh = sign_world(
            fresh_seed,
            1,
            fresh_name,
            "fresh-desc".to_owned(),
            "tag".to_owned(),
            Occupancy::HasRoom,
            NOW.saturating_sub(60),
            NOW.saturating_add(1_800),
        )
        .map_err(|e| TestCaseError::fail(format!("sign fresh failed: {e}")))?;
        reg_fresh
            .include(ann_fresh, NOW.saturating_sub(30))
            .map_err(|e| TestCaseError::fail(format!("include fresh failed: {e}")))?;

        // Stale registry published 5_000s ago with a 600s announcement lifetime.
        let stale_published = NOW.saturating_sub(5_000);
        let ann_stale = sign_world(
            stale_seed,
            1,
            stale_name,
            "stale-desc".to_owned(),
            "tag".to_owned(),
            Occupancy::NearFull,
            stale_published.saturating_sub(60),
            stale_published.saturating_add(540),
        )
        .map_err(|e| TestCaseError::fail(format!("sign stale failed: {e}")))?;
        reg_stale
            .include(ann_stale, stale_published.saturating_sub(10))
            .map_err(|e| TestCaseError::fail(format!("include stale failed: {e}")))?;

        let list_fresh = reg_fresh
            .publish(NOW.saturating_sub(10))
            .map_err(|e| TestCaseError::fail(format!("publish fresh failed: {e}")))?;
        let list_stale = reg_stale
            .publish(stale_published)
            .map_err(|e| TestCaseError::fail(format!("publish stale failed: {e}")))?;

        let fresh_key = list_fresh.list.registry_key;
        let stale_key = list_stale.list.registry_key;
        let registries = vec![list_stale, list_fresh.clone()];

        let result = fresh_search(&registries, "", None, NOW);
        prop_assert_eq!(result.lists.len(), 1);
        prop_assert_eq!(result.refused.len(), 1);
        prop_assert_eq!(result.lists[0].registry_key, fresh_key);
        prop_assert_eq!(result.refused[0].list.registry_key, stale_key);

        let expected_rows = attributed_search(std::slice::from_ref(&list_fresh), "", None, NOW);
        prop_assert_eq!(result.rows.len(), expected_rows.len());
        for row in &result.rows {
            prop_assert_eq!(row.attribution.len(), 1);
            prop_assert_eq!(row.attribution[0].0, fresh_key);
        }
    }
}

#[test]
fn empty_registry_list_staleness_bound_defaults_to_max_lifetime() -> Result<()> {
    let mut reg = Registry::new(signing_key(240), "empty")?;
    let list = reg.publish(NOW)?;
    ensure!(
        staleness_bound(&list.list) == MAX_LIFETIME_SECONDS,
        "empty registry list must default to MAX_LIFETIME_SECONDS"
    );
    Ok(())
}

#[test]
fn empty_registries_slice_returns_empty_results() -> Result<()> {
    let empty: Vec<SignedRegistryList> = Vec::new();
    ensure!(attributed_search(&empty, "", None, NOW).is_empty());
    let fs = fresh_search(&empty, "", None, NOW);
    ensure!(fs.lists.is_empty());
    ensure!(fs.refused.is_empty());
    ensure!(fs.rows.is_empty());
    Ok(())
}
