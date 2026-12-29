#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_worlds::world_memo`.
//!
//! Exercises length-prefixed `memo_key` injectivity across all 6 components,
//! `MemoEligibility` fail-closed gate, `PureCallMemo` scope isolation
//! (`Author` vs `Server`/`Public`), LRU byte-budget enforcement and oversize
//! refusal, hit re-verification & corrupt-blob eviction, and durable reopen
//! with orphan blob sweeping.

use id_worlds::world_cache::CacheScope;
use id_worlds::world_memo::{
    DEFAULT_MEMO_LRU_BYTES, MEMO_LOG_TARGET, MemoEligibility, MemoKeyInput, MemoLookup,
    MemoStoreOutcome, MemoValue, PureCallMemo, content_hash, memo_key,
};
use proptest::prelude::*;

fn arb_component() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_.:/-]{0,24}"
}

fn arb_key_input() -> impl Strategy<Value = MemoKeyInput> {
    (
        arb_component(),
        arb_component(),
        arb_component(),
        arb_component(),
        arb_component(),
        arb_component(),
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

fn arb_memo_value(max_len: usize) -> impl Strategy<Value = MemoValue> {
    (
        prop::collection::vec(any::<u8>(), 0..=max_len),
        prop::collection::vec(any::<u8>(), 0..=max_len),
    )
        .prop_map(|(output, next_snapshot)| MemoValue {
            output,
            next_snapshot,
        })
}

fn pure() -> MemoEligibility {
    MemoEligibility::new(true, Vec::<String>::new())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn memo_key_is_deterministic_64_lower_hex_and_boundary_collision_free(
        a in arb_key_input(),
        b in arb_key_input(),
        split in 0usize..=12usize,
        combined in "[a-z0-9]{1,12}",
    ) {
        let ka = memo_key(&a);
        prop_assert_eq!(ka.len(), 64);
        prop_assert!(ka.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_eq!(&ka, &memo_key(&a));

        if a != b {
            prop_assert_ne!(&ka, &memo_key(&b));
        }

        // Length-prefixing prevents concatenation collisions between adjacent fields
        let idx = split.min(combined.len());
        let (left, right) = combined.split_at(idx);
        let mut x = a.clone();
        x.engine_config = left.to_owned();
        x.hardware_class = right.to_owned();
        let mut y = a;
        y.engine_config = combined.clone();
        y.hardware_class = String::new();
        if x != y {
            prop_assert_ne!(memo_key(&x), memo_key(&y));
        }
    }

    #[test]
    fn eligibility_is_fail_closed_for_impure_or_granted_functions(
        certified_pure in any::<bool>(),
        grants in prop::collection::vec("[a-z_*]{1,12}", 0..=4),
    ) {
        let elig = MemoEligibility::new(certified_pure, grants.clone());
        prop_assert_eq!(elig.certified_pure(), certified_pure);
        prop_assert_eq!(elig.is_eligible(), certified_pure && grants.is_empty());
    }

    #[test]
    fn scope_visibility_and_ineligible_refusal_hold_on_store_and_lookup(
        input in arb_key_input(),
        value in arb_memo_value(64),
        author_a in "[a-z0-9]{4,12}",
        author_b in "[a-z0-9]{4,12}",
        is_author_scope in any::<bool>(),
    ) {
        prop_assume!(author_a != author_b);
        let dir = tempfile::tempdir().unwrap();
        let memo = PureCallMemo::open(dir.path().to_path_buf(), 4096).unwrap();

        let ineligible = MemoEligibility::new(true, ["net".to_owned()]);
        prop_assert_eq!(
            memo.store(&input, &author_a, CacheScope::Server, &ineligible, &value)
                .unwrap(),
            MemoStoreOutcome::Ineligible
        );
        prop_assert_eq!(memo.entry_count(), 0);
        prop_assert_eq!(memo.stats().ineligible_refusals, 1);

        let scope = if is_author_scope {
            CacheScope::Author
        } else {
            CacheScope::Server
        };
        prop_assert_eq!(
            memo.store(&input, &author_a, scope, &pure(), &value).unwrap(),
            MemoStoreOutcome::Stored
        );
        prop_assert_eq!(memo.entry_count(), 1);

        // Ineligible lookup never serves even a stored entry
        prop_assert_eq!(
            memo.lookup(&input, &author_a, &ineligible).unwrap(),
            MemoLookup::Miss
        );

        // Author always hits their own stored entry
        match memo.lookup(&input, &author_a, &pure()).unwrap() {
            MemoLookup::Hit { value: got, entry } => {
                prop_assert_eq!(got, value.clone());
                prop_assert_eq!(entry.output_hash, content_hash(&value.output));
                prop_assert_eq!(
                    entry.next_snapshot_hash,
                    content_hash(&value.next_snapshot)
                );
            }
            MemoLookup::Miss => prop_assert!(false, "expected hit for owning author"),
        }

        // Another author sees Server scope but never Author scope
        let other = memo.lookup(&input, &author_b, &pure()).unwrap();
        if is_author_scope {
            prop_assert_eq!(other, MemoLookup::Miss);
        } else {
            prop_assert!(matches!(other, MemoLookup::Hit { .. }), "expected MemoLookup::Hit");
        }
    }

    #[test]
    fn lru_budget_rejects_oversize_and_evicts_oldest_until_within_budget(
        values in prop::collection::vec(arb_memo_value(32), 2..=6),
        budget in 16u64..=96u64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let memo = PureCallMemo::open(dir.path().to_path_buf(), budget).unwrap();
        prop_assert_eq!(memo.lru_bytes(), budget);

        for (i, val) in values.iter().enumerate() {
            let key_in = MemoKeyInput {
                artifact_hash: "art".to_owned(),
                interface_hash: "iface".to_owned(),
                prior_snapshot_hash: "prior".to_owned(),
                input_hash: format!("in-{i}"),
                engine_config: "eng".to_owned(),
                hardware_class: "hw".to_owned(),
            };
            let charged = (val.output.len() as u64) + (val.next_snapshot.len() as u64);
            let outcome = memo
                .store(&key_in, "alice", CacheScope::Author, &pure(), val)
                .unwrap();
            if charged > budget {
                prop_assert_eq!(outcome, MemoStoreOutcome::Oversize);
            } else {
                prop_assert_eq!(outcome, MemoStoreOutcome::Stored);
            }
            prop_assert!(memo.total_bytes() <= budget);
        }
    }

    #[test]
    fn corrupt_blob_is_detected_and_evicted_on_lookup_and_reopen_preserves_valid_entries(
        input in arb_key_input(),
        value in arb_memo_value(48),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        {
            let memo = PureCallMemo::open(root.clone(), 4096).unwrap();
            prop_assert_eq!(
                memo.store(&input, "alice", CacheScope::Public, &pure(), &value)
                    .unwrap(),
                MemoStoreOutcome::Stored
            );
        }

        // Plant an orphan blob and reopen: orphan must be swept, valid entry survives
        let orphan = root.join("values").join("0000000000000000000000000000000000000000000000000000000000000000");
        std::fs::write(&orphan, b"orphan").unwrap();
        let reopened = PureCallMemo::open(root.clone(), 4096).unwrap();
        prop_assert!(!orphan.exists());
        prop_assert_eq!(reopened.entry_count(), 1);

        // Corrupt the stored output blob on disk; lookup must detect and evict
        let out_hash = content_hash(&value.output);
        let blob_path = root.join("values").join(&out_hash);
        let mut bad = value.output.clone();
        bad.push(0xff);
        std::fs::write(&blob_path, &bad).unwrap();

        prop_assert_eq!(
            reopened.lookup(&input, "alice", &pure()).unwrap(),
            MemoLookup::Miss
        );
        prop_assert_eq!(reopened.entry_count(), 0);
        prop_assert_eq!(reopened.stats().corrupt_evictions, 1);
    }
}

#[test]
fn memo_constants_match_contract() {
    assert_eq!(DEFAULT_MEMO_LRU_BYTES, 512 * 1024 * 1024);
    assert_eq!(MEMO_LOG_TARGET, "world_pure_memo");
}
