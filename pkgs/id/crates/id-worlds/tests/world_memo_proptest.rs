//! Property-based tests for `world_memo` key derivation, eligibility gating,
//! scope visibility, and LRU budget enforcement (Refs #20785).

#![allow(missing_docs)]

use id_worlds::world_cache::CacheScope;
use id_worlds::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue, PureCallMemo,
    content_hash, memo_key,
};
use proptest::prelude::*;

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_.:-]{1,20}"
}

fn key_input_strategy() -> impl Strategy<Value = MemoKeyInput> {
    (
        token_strategy(),
        token_strategy(),
        token_strategy(),
        token_strategy(),
        token_strategy(),
        token_strategy(),
    )
        .prop_map(
            |(
                artifact_hash,
                interface_hash,
                prior_snapshot_hash,
                input_hash,
                engine_config,
                hardware_class,
            )| MemoKeyInput {
                artifact_hash,
                interface_hash,
                prior_snapshot_hash,
                input_hash,
                engine_config,
                hardware_class,
            },
        )
}

fn scope_strategy() -> impl Strategy<Value = CacheScope> {
    prop_oneof![
        Just(CacheScope::Author),
        Just(CacheScope::Server),
        Just(CacheScope::Public),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_memo_key_is_deterministic_64_hex_and_boundary_collision_resistant(
        input in key_input_strategy(),
        field_idx in 0u8..6u8,
    ) {
        let key1 = memo_key(&input);
        let key2 = memo_key(&input);
        prop_assert_eq!(&key1, &key2);
        prop_assert_eq!(key1.len(), 64);
        prop_assert!(key1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let mut mutated = input.clone();
        match field_idx {
            0 => mutated.artifact_hash.push('x'),
            1 => mutated.interface_hash.push('x'),
            2 => mutated.prior_snapshot_hash.push('x'),
            3 => mutated.input_hash.push('x'),
            4 => mutated.engine_config.push('x'),
            _ => mutated.hardware_class.push('x'),
        }
        prop_assert_ne!(memo_key(&mutated), key1);

        // Shifting one character across adjacent components must not collide.
        let mut shifted = input;
        if let Some(ch) = shifted.artifact_hash.pop() {
            let mut next_iface = String::with_capacity(shifted.interface_hash.len() + 1);
            next_iface.push(ch);
            next_iface.push_str(&shifted.interface_hash);
            shifted.interface_hash = next_iface;
            prop_assert_ne!(memo_key(&shifted), key2);
        }
    }

    #[test]
    fn prop_memo_eligibility_requires_certified_pure_and_zero_grants(
        certified_pure in any::<bool>(),
        grants in prop::collection::vec("[a-z.*_-]{1,12}", 0..=4),
    ) {
        let expected = certified_pure && grants.is_empty();
        let elig = MemoEligibility::new(certified_pure, grants);
        prop_assert_eq!(elig.certified_pure(), certified_pure);
        prop_assert_eq!(elig.is_eligible(), expected);
    }

    #[test]
    fn prop_pure_call_memo_roundtrip_scope_visibility_and_oversize_rejection(
        input in key_input_strategy(),
        author_a in "[a-z][a-z0-9]{2,10}",
        author_b_suffix in "[a-z0-9]{1,4}",
        scope in scope_strategy(),
        output in prop::collection::vec(any::<u8>(), 0..=128),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let author_b = format!("{author_a}-{author_b_suffix}");
        let Ok(dir) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let lru_bytes = 512u64;
        let Ok(memo) = PureCallMemo::open(dir.path().to_path_buf(), lru_bytes) else {
            return Err(TestCaseError::fail("failed to open PureCallMemo"));
        };

        let eligible = MemoEligibility::new(true, Vec::<String>::new());
        let ineligible = MemoEligibility::new(true, vec!["*".to_owned()]);
        let value = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };

        // Ineligible calls are always refused.
        let Ok(outcome_inelig) = memo.store(&input, &author_a, scope, &ineligible, &value) else {
            return Err(TestCaseError::fail("ineligible store returned Err"));
        };
        prop_assert_eq!(outcome_inelig, MemoStoreOutcome::Ineligible);

        // Oversize values are rejected without storing.
        let oversize = MemoValue {
            output: vec![0u8; (lru_bytes as usize) + 1],
            next_snapshot: Vec::new(),
        };
        let Ok(outcome_over) = memo.store(&input, &author_a, scope, &eligible, &oversize) else {
            return Err(TestCaseError::fail("oversize store returned Err"));
        };
        prop_assert_eq!(outcome_over, MemoStoreOutcome::Oversize);

        // Eligible within-budget value stores and serves verified hits.
        let Ok(outcome_ok) = memo.store(&input, &author_a, scope, &eligible, &value) else {
            return Err(TestCaseError::fail("eligible store returned Err"));
        };
        prop_assert_eq!(outcome_ok, MemoStoreOutcome::Stored);

        let Ok(hit_a) = memo.lookup(&input, &author_a, &eligible) else {
            return Err(TestCaseError::fail("lookup for author_a failed"));
        };
        match hit_a {
            MemoLookup::Hit { value: got, entry } => {
                prop_assert_eq!(got, value);
                prop_assert_eq!(entry.output_hash, content_hash(&output));
                prop_assert_eq!(entry.next_snapshot_hash, content_hash(&next_snapshot));
            }
            MemoLookup::Miss => {
                return Err(TestCaseError::fail("expected Hit for storing author"));
            }
        }

        // Cross-author visibility follows CacheScope.
        let Ok(lookup_b) = memo.lookup(&input, &author_b, &eligible) else {
            return Err(TestCaseError::fail("lookup for author_b failed"));
        };
        match scope {
            CacheScope::Author => prop_assert_eq!(lookup_b, MemoLookup::Miss),
            CacheScope::Server | CacheScope::Public => {
                prop_assert!(matches!(lookup_b, MemoLookup::Hit { .. }));
            }
        }

        // Ineligible lookup never serves a previously stored entry.
        let Ok(refused) = memo.lookup(&input, &author_a, &ineligible) else {
            return Err(TestCaseError::fail("ineligible lookup returned Err"));
        };
        prop_assert_eq!(refused, MemoLookup::Miss);
    }
}
