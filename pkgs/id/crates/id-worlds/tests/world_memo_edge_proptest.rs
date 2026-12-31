//! Property-based edge-case tests for [`id_worlds::world_memo`].

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use id_worlds::world_cache::CacheScope;
use id_worlds::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue, PureCallMemo,
    content_hash, memo_key,
};
use proptest::prelude::*;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    fn new(tag: &str) -> Result<Self, std::io::Error> {
        let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let path = std::env::temp_dir().join(format!("id-worlds-memo-edge-{tag}-{pid}-{seq}"));
        std::fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    fn path(&self) -> PathBuf {
        self.path.clone()
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn token_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z0-9_.:-]{1,24}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("tok".to_owned()).boxed())
}

fn memo_key_input_strategy() -> impl Strategy<Value = MemoKeyInput> {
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn memo_key_deterministic_and_sensitive_to_every_component(
        base in memo_key_input_strategy(),
        alt_suffix in "[a-z0-9]{1,6}",
    ) {
        let k1 = memo_key(&base);
        let k2 = memo_key(&base);
        prop_assert_eq!(&k1, &k2);
        prop_assert_eq!(k1.len(), 64);
        prop_assert!(k1.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        let mut mod_artifact = base.clone();
        mod_artifact.artifact_hash.push_str(&alt_suffix);
        prop_assert_ne!(&k1, &memo_key(&mod_artifact));

        let mut mod_interface = base.clone();
        mod_interface.interface_hash.push_str(&alt_suffix);
        prop_assert_ne!(&k1, &memo_key(&mod_interface));

        let mut mod_snapshot = base.clone();
        mod_snapshot.prior_snapshot_hash.push_str(&alt_suffix);
        prop_assert_ne!(&k1, &memo_key(&mod_snapshot));

        let mut mod_input = base.clone();
        mod_input.input_hash.push_str(&alt_suffix);
        prop_assert_ne!(&k1, &memo_key(&mod_input));

        let mut mod_engine = base.clone();
        mod_engine.engine_config.push_str(&alt_suffix);
        prop_assert_ne!(&k1, &memo_key(&mod_engine));

        let mut mod_hw = base;
        mod_hw.hardware_class.push_str(&alt_suffix);
        prop_assert_ne!(&k1, &memo_key(&mod_hw));
    }

    #[test]
    fn memo_eligibility_requires_certified_pure_and_empty_grants(
        certified_pure in any::<bool>(),
        grants in proptest::collection::vec(token_strategy(), 0..6),
    ) {
        let expected_empty = grants.is_empty();
        let elig = MemoEligibility::new(certified_pure, grants);
        prop_assert_eq!(elig.certified_pure(), certified_pure);
        prop_assert_eq!(elig.granted().is_empty(), expected_empty);
        prop_assert_eq!(elig.is_eligible(), certified_pure && expected_empty);
    }

    #[test]
    fn pure_call_memo_store_lookup_roundtrip_and_author_scope_isolation(
        key_input in memo_key_input_strategy(),
        output in proptest::collection::vec(any::<u8>(), 0..128),
        next_snapshot in proptest::collection::vec(any::<u8>(), 0..128),
        author_a in token_strategy(),
        author_suffix in "[a-z0-9]{1,6}",
    ) {
        let dir = ScratchDir::new("roundtrip")
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let memo = PureCallMemo::open(dir.path(), 4096)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let elig = MemoEligibility::new(true, std::iter::empty::<String>());
        let value = MemoValue {
            output: output.clone(),
            next_snapshot: next_snapshot.clone(),
        };

        let store_res = memo
            .store(&key_input, &author_a, CacheScope::Author, &elig, &value)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(store_res, MemoStoreOutcome::Stored);

        let hit = memo
            .lookup(&key_input, &author_a, &elig)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        match hit {
            MemoLookup::Hit { value: got, entry } => {
                prop_assert_eq!(&got.output, &output);
                prop_assert_eq!(&got.next_snapshot, &next_snapshot);
                prop_assert_eq!(&entry.output_hash, &content_hash(&output));
                prop_assert_eq!(&entry.next_snapshot_hash, &content_hash(&next_snapshot));
                prop_assert_eq!(entry.scope, CacheScope::Author);
            }
            MemoLookup::Miss => {
                return Err(TestCaseError::fail("expected Hit for storing author"));
            }
        }

        let other_author = format!("{author_a}-{author_suffix}");
        let other_lookup = memo
            .lookup(&key_input, &other_author, &elig)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(other_lookup, MemoLookup::Miss);
    }

    #[test]
    fn pure_call_memo_rejects_ineligible_and_oversize_values(
        key_input in memo_key_input_strategy(),
        cap_name in token_strategy(),
        extra_bytes in 1usize..32usize,
    ) {
        let dir = ScratchDir::new("reject")
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let budget = 16u64;
        let memo = PureCallMemo::open(dir.path(), budget)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        let small_val = MemoValue {
            output: vec![1u8; 4],
            next_snapshot: vec![2u8; 4],
        };
        let inelig_uncertified = MemoEligibility::new(false, std::iter::empty::<String>());
        let out_uncert = memo
            .store(&key_input, "alice", CacheScope::Server, &inelig_uncertified, &small_val)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(out_uncert, MemoStoreOutcome::Ineligible);

        let inelig_cap = MemoEligibility::new(true, [cap_name]);
        let out_cap = memo
            .store(&key_input, "alice", CacheScope::Server, &inelig_cap, &small_val)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(out_cap, MemoStoreOutcome::Ineligible);

        let pure = MemoEligibility::new(true, std::iter::empty::<String>());
        let oversize_len = 16usize.saturating_add(extra_bytes);
        let big_val = MemoValue {
            output: vec![7u8; oversize_len],
            next_snapshot: Vec::new(),
        };
        let out_big = memo
            .store(&key_input, "alice", CacheScope::Server, &pure, &big_val)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(out_big, MemoStoreOutcome::Oversize);
        prop_assert_eq!(memo.entry_count(), 0);
        prop_assert_eq!(memo.total_bytes(), 0);
    }

    #[test]
    fn pure_call_memo_lru_budget_bounds_total_bytes_across_stores(
        payload_lens in proptest::collection::vec(1usize..48usize, 2..10),
        budget in 48u64..160u64,
    ) {
        let dir = ScratchDir::new("lru")
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let memo = PureCallMemo::open(dir.path(), budget)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let pure = MemoEligibility::new(true, std::iter::empty::<String>());

        for (idx, len) in payload_lens.into_iter().enumerate() {
            let input = MemoKeyInput {
                artifact_hash: "art".to_owned(),
                interface_hash: "iface".to_owned(),
                prior_snapshot_hash: "snap".to_owned(),
                input_hash: format!("in-{idx}"),
                engine_config: "cfg".to_owned(),
                hardware_class: "hw".to_owned(),
            };
            let val = MemoValue {
                output: vec![0x5Au8; len],
                next_snapshot: Vec::new(),
            };
            let outcome = memo
                .store(&input, "alice", CacheScope::Server, &pure, &val)
                .map_err(|err| TestCaseError::fail(err.to_string()))?;
            prop_assert_eq!(outcome, MemoStoreOutcome::Stored);
            prop_assert!(memo.total_bytes() <= memo.lru_bytes());
        }
    }
}
