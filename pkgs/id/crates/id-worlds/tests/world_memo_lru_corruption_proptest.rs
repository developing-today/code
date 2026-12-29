//! Property-based tests for `world_memo` key domain separation, fail-closed
//! eligibility, scope visibility, LRU byte budgets, corruption eviction, and
//! reopen orphan sweeping.
//!
//! Refs #20785.

use id_worlds::world_cache::CacheScope;
use id_worlds::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue, PureCallMemo,
    content_hash, memo_key,
};
use proptest::prelude::*;

fn make_key_input(tag: &str, input_bytes: &[u8]) -> MemoKeyInput {
    MemoKeyInput {
        artifact_hash: content_hash(format!("artifact-{tag}").as_bytes()),
        interface_hash: content_hash(b"interface-v1"),
        prior_snapshot_hash: content_hash(b"prior-snap"),
        input_hash: content_hash(input_bytes),
        engine_config: "wasmtime-default".to_owned(),
        hardware_class: "x86_64-generic".to_owned(),
    }
}

fn scope_strategy() -> impl Strategy<Value = CacheScope> {
    prop::sample::select(vec![
        CacheScope::Author,
        CacheScope::Server,
        CacheScope::Public,
    ])
}

proptest! {
    #[test]
    fn memo_key_is_deterministic_hex_and_boundary_injective(
        prefix in "[a-z0-9]{0,8}",
        middle in "[a-z0-9]{1,8}",
        suffix in "[a-z0-9]{0,8}",
        engine in "[a-z0-9_-]{0,12}",
        hw in "[a-z0-9_-]{0,12}",
    ) {
        let first = MemoKeyInput {
            artifact_hash: format!("{prefix}{middle}"),
            interface_hash: suffix.clone(),
            prior_snapshot_hash: "snap".to_owned(),
            input_hash: "inp".to_owned(),
            engine_config: engine.clone(),
            hardware_class: hw.clone(),
        };
        let second = MemoKeyInput {
            artifact_hash: prefix,
            interface_hash: format!("{middle}{suffix}"),
            prior_snapshot_hash: "snap".to_owned(),
            input_hash: "inp".to_owned(),
            engine_config: engine,
            hardware_class: hw,
        };
        let k1 = memo_key(&first);
        let k1_again = memo_key(&first);
        let k2 = memo_key(&second);

        prop_assert_eq!(&k1, &k1_again);
        prop_assert_eq!(k1.len(), 64);
        prop_assert!(k1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
        prop_assert_ne!(k1, k2);
    }

    #[test]
    fn eligibility_is_strictly_fail_closed(
        certified_pure in any::<bool>(),
        grants in prop::collection::vec("[a-z0-9.*:_-]{1,12}", 0..4),
        output in prop::collection::vec(any::<u8>(), 0..64),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let elig = MemoEligibility::new(certified_pure, grants.clone());
        let expected_eligible = certified_pure && grants.is_empty();
        prop_assert_eq!(elig.is_eligible(), expected_eligible);
        prop_assert_eq!(elig.certified_pure(), certified_pure);

        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let Ok(memo) = PureCallMemo::open(dir.path().to_path_buf(), 1024) else {
            prop_assert!(false, "failed to open PureCallMemo");
            return Ok(());
        };

        let key_in = make_key_input("elig", &output);
        let val = MemoValue { output, next_snapshot };

        let Ok(store_outcome) = memo.store(&key_in, "alice", CacheScope::Author, &elig, &val) else {
            prop_assert!(false, "store returned unexpected error");
            return Ok(());
        };

        if expected_eligible {
            prop_assert_eq!(store_outcome, MemoStoreOutcome::Stored);
            prop_assert_eq!(memo.entry_count(), 1);
            // Lookup with a newly added grant must still fail closed.
            let granted_elig = MemoEligibility::new(true, vec!["*".to_owned()]);
            let Ok(lookup_denied) = memo.lookup(&key_in, "alice", &granted_elig) else {
                prop_assert!(false, "lookup returned unexpected error");
                return Ok(());
            };
            prop_assert_eq!(lookup_denied, MemoLookup::Miss);
            prop_assert_eq!(memo.stats().ineligible_refusals, 1);
            prop_assert_eq!(memo.stats().misses, 1);
        } else {
            prop_assert_eq!(store_outcome, MemoStoreOutcome::Ineligible);
            prop_assert_eq!(memo.entry_count(), 0);
            prop_assert_eq!(memo.stats().stores, 0);
            prop_assert_eq!(memo.stats().ineligible_refusals, 1);
        }
    }

    #[test]
    fn scope_visibility_and_roundtrip_integrity(
        scope in scope_strategy(),
        output in prop::collection::vec(any::<u8>(), 0..128),
        next_snapshot in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let Ok(memo) = PureCallMemo::open(dir.path().to_path_buf(), 4096) else {
            prop_assert!(false, "failed to open PureCallMemo");
            return Ok(());
        };
        let pure = MemoEligibility::new(true, Vec::<String>::new());
        let key_in = make_key_input("scope", &output);
        let val = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };

        let Ok(outcome) = memo.store(&key_in, "author-a", scope, &pure, &val) else {
            prop_assert!(false, "store failed");
            return Ok(());
        };
        prop_assert_eq!(outcome, MemoStoreOutcome::Stored);

        // Same author always hits with exact payload.
        let Ok(hit_same) = memo.lookup(&key_in, "author-a", &pure) else {
            prop_assert!(false, "lookup for same author failed");
            return Ok(());
        };
        match hit_same {
            MemoLookup::Hit { value, entry } => {
                prop_assert_eq!(value.output, output.clone());
                prop_assert_eq!(value.next_snapshot, next_snapshot.clone());
                prop_assert_eq!(entry.scope, scope);
            }
            MemoLookup::Miss => {
                prop_assert!(false, "expected hit for storing author");
            }
        }

        // Different author hits only for Server/Public scopes.
        let Ok(lookup_other) = memo.lookup(&key_in, "author-b", &pure) else {
            prop_assert!(false, "lookup for other author failed");
            return Ok(());
        };
        match scope {
            CacheScope::Author => prop_assert_eq!(lookup_other, MemoLookup::Miss),
            CacheScope::Server | CacheScope::Public => match lookup_other {
                MemoLookup::Hit { value, .. } => {
                    prop_assert_eq!(value.output, output);
                    prop_assert_eq!(value.next_snapshot, next_snapshot);
                }
                MemoLookup::Miss => {
                    prop_assert!(false, "expected cross-author hit for non-Author scope");
                }
            },
        }
    }

    #[test]
    fn lru_budget_never_exceeded_and_oversize_rejected(
        lru_bytes in 32_u64..=256_u64,
        items in prop::collection::vec(
            (
                prop::collection::vec(any::<u8>(), 1..180),
                prop::collection::vec(any::<u8>(), 1..180),
            ),
            1..12,
        ),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let Ok(memo) = PureCallMemo::open(dir.path().to_path_buf(), lru_bytes) else {
            prop_assert!(false, "failed to open PureCallMemo");
            return Ok(());
        };
        prop_assert_eq!(memo.lru_bytes(), lru_bytes);

        let pure = MemoEligibility::new(true, Vec::<String>::new());
        for (idx, (output, next_snapshot)) in items.into_iter().enumerate() {
            let Ok(out_len) = u64::try_from(output.len()) else {
                prop_assert!(false, "output len conversion failed");
                return Ok(());
            };
            let Ok(snap_len) = u64::try_from(next_snapshot.len()) else {
                prop_assert!(false, "snapshot len conversion failed");
                return Ok(());
            };
            let charged = out_len.saturating_add(snap_len);
            let key_in = make_key_input(&format!("item-{idx}"), &output);
            let val = MemoValue { output, next_snapshot };

            let Ok(outcome) = memo.store(&key_in, "alice", CacheScope::Server, &pure, &val) else {
                prop_assert!(false, "store failed");
                return Ok(());
            };
            if charged > lru_bytes {
                prop_assert_eq!(outcome, MemoStoreOutcome::Oversize);
            } else {
                prop_assert_eq!(outcome, MemoStoreOutcome::Stored);
                // Just-stored entry is exempt from its own eviction pass.
                let Ok(lookup) = memo.lookup(&key_in, "alice", &pure) else {
                    prop_assert!(false, "lookup after store failed");
                    return Ok(());
                };
                prop_assert!(matches!(lookup, MemoLookup::Hit { .. }), "expected MemoLookup::Hit");
            }
            prop_assert!(memo.total_bytes() <= lru_bytes);
        }
    }

    #[test]
    fn corrupt_blob_evicts_and_reopen_sweeps_orphans(
        output in prop::collection::vec(any::<u8>(), 1..96),
        next_snapshot in prop::collection::vec(any::<u8>(), 1..96),
        corrupt_output in any::<bool>(),
    ) {
        let Ok(dir) = tempfile::tempdir() else {
            prop_assert!(false, "failed to create tempdir");
            return Ok(());
        };
        let pure = MemoEligibility::new(true, Vec::<String>::new());
        let key_in = make_key_input("corrupt", &output);
        let val = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };

        {
            let Ok(memo) = PureCallMemo::open(dir.path().to_path_buf(), 4096) else {
                prop_assert!(false, "failed to open PureCallMemo");
                return Ok(());
            };
            let Ok(outcome) = memo.store(&key_in, "alice", CacheScope::Server, &pure, &val) else {
                prop_assert!(false, "store failed");
                return Ok(());
            };
            prop_assert_eq!(outcome, MemoStoreOutcome::Stored);

            // Corrupt one of the two content-addressed blobs on disk.
            let target_hash = if corrupt_output {
                content_hash(&output)
            } else {
                content_hash(&next_snapshot)
            };
            let blob_path = dir.path().join("values").join(target_hash);
            let mut tampered = if corrupt_output {
                output.clone()
            } else {
                next_snapshot.clone()
            };
            if let Some(first) = tampered.first_mut() {
                *first ^= 0xFF;
            }
            let Ok(()) = std::fs::write(&blob_path, &tampered) else {
                prop_assert!(false, "failed to tamper blob");
                return Ok(());
            };

            let Ok(lookup) = memo.lookup(&key_in, "alice", &pure) else {
                prop_assert!(false, "lookup on corrupt blob returned error");
                return Ok(());
            };
            prop_assert_eq!(lookup, MemoLookup::Miss);
            prop_assert_eq!(memo.stats().corrupt_evictions, 1);
            prop_assert_eq!(memo.entry_count(), 0);
        }

        // Plant an unreferenced orphan blob and stale staging file, then reopen.
        let orphan_path = dir.path().join("values").join("deadbeef_orphan");
        let stale_tmp = dir.path().join("values").join(".stale_staging.tmp");
        let Ok(()) = std::fs::write(&orphan_path, b"orphan") else {
            prop_assert!(false, "failed to write orphan blob");
            return Ok(());
        };
        let Ok(()) = std::fs::write(&stale_tmp, b"staging") else {
            prop_assert!(false, "failed to write stale tmp");
            return Ok(());
        };

        let Ok(reopened) = PureCallMemo::open(dir.path().to_path_buf(), 4096) else {
            prop_assert!(false, "failed to reopen PureCallMemo");
            return Ok(());
        };
        prop_assert_eq!(reopened.entry_count(), 0);
        prop_assert!(!orphan_path.exists());
        prop_assert!(!stale_tmp.exists());
    }
}
