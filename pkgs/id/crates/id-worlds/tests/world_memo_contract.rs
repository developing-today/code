#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world_cache::CacheScope;
use id_worlds::world_memo::{
    MemoEligibility, MemoKeyInput, MemoLookup, MemoStoreOutcome, MemoValue, PureCallMemo,
    content_hash, memo_key,
};

fn sample_input() -> MemoKeyInput {
    MemoKeyInput {
        artifact_hash: "a".repeat(64),
        interface_hash: "i".repeat(64),
        prior_snapshot_hash: content_hash(b"snap-0"),
        input_hash: content_hash(b"input-0"),
        engine_config: "wasmtime-default".to_owned(),
        hardware_class: "x86_64".to_owned(),
    }
}

#[test]
fn pure_call_memo_gates_eligibility_and_roundtrips_values() {
    let pure = MemoEligibility::new(true, std::iter::empty::<String>());
    assert!(pure.is_eligible());

    let impure = MemoEligibility::new(true, ["net.fetch".to_owned()]);
    assert!(!impure.is_eligible());

    let dir = tempfile::tempdir().unwrap();
    let memo = PureCallMemo::open(dir.path().to_path_buf(), 4 * 1024 * 1024).unwrap();
    let input = sample_input();
    assert_eq!(memo_key(&input).len(), 64);

    let val = MemoValue {
        output: b"result-bytes".to_vec(),
        next_snapshot: b"snap-1".to_vec(),
    };

    assert_eq!(
        memo.store(&input, "author-1", CacheScope::Author, &impure, &val)
            .unwrap(),
        MemoStoreOutcome::Ineligible
    );
    assert_eq!(
        memo.store(&input, "author-1", CacheScope::Author, &pure, &val)
            .unwrap(),
        MemoStoreOutcome::Stored
    );
    assert_eq!(memo.entry_count(), 1);

    match memo.lookup(&input, "author-1", &pure).unwrap() {
        MemoLookup::Hit { value, .. } => assert_eq!(value, val),
        other => panic!("expected memo hit, got {other:?}"),
    }
}
