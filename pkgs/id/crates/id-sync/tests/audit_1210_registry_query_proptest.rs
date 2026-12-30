//! Property-based tests for `id_sync::registry_query` freshness and search partitioning.
//!
//! Covers `staleness_bound`, `list_freshness`, `StaleList` formatting,
//! `fresh_search` order-preserving fresh/stale partitioning, and
//! `attributed_search` empty-list invariants (`Refs #4406`, `Refs #25105`).

use id_sync::announcement::{MAX_LIFETIME_SECONDS, Occupancy};
use id_sync::registry::{RegistryList, SignedRegistryList};
use id_sync::registry_query::{attributed_search, fresh_search, list_freshness, staleness_bound};
use proptest::prelude::*;

fn empty_signed_list(registry_key: [u8; 32], seq: u64, published_at: u64) -> SignedRegistryList {
    SignedRegistryList {
        list: RegistryList {
            registry_key,
            policy: "open".to_owned(),
            seq,
            published_at,
            entries: Vec::new(),
            tombstones: Vec::new(),
        },
        signature: [0u8; 64],
    }
}

fn occupancy_strategy() -> impl Strategy<Value = Option<Occupancy>> {
    prop_oneof![
        Just(None),
        Just(Some(Occupancy::HasRoom)),
        Just(Some(Occupancy::NearFull)),
        Just(Some(Occupancy::Full)),
    ]
}

proptest! {
    #[test]
    fn proptest_list_freshness_exact_boundary_and_copy_age(
        registry_key in any::<[u8; 32]>(),
        seq in any::<u64>(),
        published_at in 0u64..(u64::MAX - MAX_LIFETIME_SECONDS - 10_000),
        now in any::<u64>(),
    ) {
        let signed = empty_signed_list(registry_key, seq, published_at);
        prop_assert_eq!(staleness_bound(&signed.list), MAX_LIFETIME_SECONDS);

        let expected_age = now.saturating_sub(published_at);
        let res = list_freshness(&signed, now);
        if expected_age <= MAX_LIFETIME_SECONDS {
            let Ok(fresh) = res else {
                return Err(TestCaseError::fail("expected Ok(ListFreshness) within bound"));
            };
            prop_assert_eq!(fresh.registry_key, registry_key);
            prop_assert_eq!(fresh.seq, seq);
            prop_assert_eq!(fresh.published_at, published_at);
            prop_assert_eq!(fresh.copy_age, expected_age);
        } else {
            let Err(stale) = res else {
                return Err(TestCaseError::fail("expected Err(StaleList) past bound"));
            };
            prop_assert_eq!(stale.bound, MAX_LIFETIME_SECONDS);
            prop_assert_eq!(stale.list.registry_key, registry_key);
            prop_assert_eq!(stale.list.seq, seq);
            prop_assert_eq!(stale.list.published_at, published_at);
            prop_assert_eq!(stale.list.copy_age, expected_age);
            prop_assert!(!stale.to_string().is_empty());
        }

        // Exact boundary: age == MAX_LIFETIME_SECONDS is still fresh; +1 is stale.
        let at_bound = published_at.saturating_add(MAX_LIFETIME_SECONDS);
        prop_assert!(list_freshness(&signed, at_bound).is_ok());
        let past_bound = at_bound.saturating_add(1);
        prop_assert!(list_freshness(&signed, past_bound).is_err());
    }

    #[test]
    fn proptest_fresh_search_partitions_and_preserves_order(
        now in (MAX_LIFETIME_SECONDS + 100)..(u64::MAX / 2),
        specs in prop::collection::vec(
            (any::<[u8; 32]>(), any::<u64>(), 0u64..(MAX_LIFETIME_SECONDS * 2 + 10)),
            0..16,
        ),
        query in "[a-zA-Z0-9 ]{0,16}",
        occupancy in occupancy_strategy(),
    ) {
        let registries: Vec<SignedRegistryList> = specs
            .iter()
            .map(|(key, seq, age)| empty_signed_list(*key, *seq, now.saturating_sub(*age)))
            .collect();

        let result = fresh_search(&registries, &query, occupancy, now);

        prop_assert_eq!(result.lists.len() + result.refused.len(), registries.len());
        prop_assert!(result.rows.is_empty());

        let expected_fresh_seqs: Vec<u64> = specs
            .iter()
            .filter(|(_, _, age)| *age <= MAX_LIFETIME_SECONDS)
            .map(|(_, seq, _)| *seq)
            .collect();
        let actual_fresh_seqs: Vec<u64> = result.lists.iter().map(|l| l.seq).collect();
        prop_assert_eq!(actual_fresh_seqs, expected_fresh_seqs);

        let expected_stale_seqs: Vec<u64> = specs
            .iter()
            .filter(|(_, _, age)| *age > MAX_LIFETIME_SECONDS)
            .map(|(_, seq, _)| *seq)
            .collect();
        let actual_stale_seqs: Vec<u64> = result.refused.iter().map(|s| s.list.seq).collect();
        prop_assert_eq!(actual_stale_seqs, expected_stale_seqs);

        for fresh in &result.lists {
            prop_assert!(fresh.copy_age <= MAX_LIFETIME_SECONDS);
        }
        for stale in &result.refused {
            prop_assert!(stale.list.copy_age > stale.bound);
        }

        prop_assert!(attributed_search(&registries, &query, occupancy, now).is_empty());
    }

    #[test]
    fn proptest_empty_registry_slice_search_is_empty(
        query in "[a-zA-Z0-9 _-]{0,24}",
        occupancy in occupancy_strategy(),
        now in any::<u64>(),
    ) {
        let res = fresh_search(&[], &query, occupancy, now);
        prop_assert!(res.lists.is_empty());
        prop_assert!(res.refused.is_empty());
        prop_assert!(res.rows.is_empty());
        prop_assert!(attributed_search(&[], &query, occupancy, now).is_empty());
    }
}
