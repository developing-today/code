#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_cache::CacheScope;
use id_worlds::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue, PureCallMemo,
    content_hash, memo_key,
};

fn sample_key() -> MemoKeyInput {
    MemoKeyInput {
        artifact_hash: content_hash(b"mod"),
        interface_hash: content_hash(b"iface"),
        prior_snapshot_hash: content_hash(b"snap0"),
        input_hash: content_hash(b"in0"),
        engine_config: "v1".to_owned(),
        hardware_class: "x86_64".to_owned(),
    }
}

#[test]
fn memo_enforces_purity_eligibility_and_round_trips_values() {
    let dir = tempfile::tempdir().unwrap();
    let memo = PureCallMemo::open(dir.path().to_path_buf(), 1024 * 1024).unwrap();
    let key = sample_key();
    assert_eq!(memo_key(&key), memo_key(&key));

    let impure = MemoEligibility::new(false, Vec::<String>::new());
    assert!(!impure.is_eligible());
    let val = MemoValue {
        output: b"out-1".to_vec(),
        next_snapshot: b"snap-1".to_vec(),
    };
    let refused = memo
        .store(&key, "alice", CacheScope::Author, &impure, &val)
        .unwrap();
    assert!(matches!(refused, MemoStoreOutcome::Ineligible));
    assert_eq!(memo.stats().ineligible_refusals, 1);

    let pure = MemoEligibility::new(true, Vec::<String>::new());
    assert!(pure.is_eligible());
    let stored = memo
        .store(&key, "alice", CacheScope::Author, &pure, &val)
        .unwrap();
    assert!(matches!(stored, MemoStoreOutcome::Stored));
    assert_eq!(memo.entry_count(), 1);

    assert!(matches!(
        memo.lookup(&key, "alice", &pure).unwrap(),
        MemoLookup::Hit { ref value, .. } if value.output == b"out-1" && value.next_snapshot == b"snap-1"
    ));
    assert!(matches!(
        memo.lookup(&key, "bob", &pure).unwrap(),
        MemoLookup::Miss
    ));
}
