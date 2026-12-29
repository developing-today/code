#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world_cache::{
    CacheKeyInput, CacheScope, Lookup, StoreOutcome, WorldCache, artifact_hash, cache_key,
    dll_closure_hash, validate_lru_bytes,
};

fn sample_key() -> CacheKeyInput {
    CacheKeyInput {
        platform_tree_hash: "p".repeat(64),
        source_closure_hash: "s".repeat(64),
        dll_closure_hash: dll_closure_hash(&[]),
        compiler_blake3: "c".repeat(64),
        target: "wasm32-unknown-unknown".to_owned(),
        interface_hash: None,
    }
}

#[test]
fn world_cache_stores_hits_and_invalidates_by_compiler() {
    validate_lru_bytes(4 * 1024 * 1024, 1024 * 1024).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cache = WorldCache::open(dir.path().to_path_buf(), 4 * 1024 * 1024).unwrap();

    let key = sample_key();
    assert_eq!(cache_key(&key).len(), 64);

    let artifact = b"\0asm\x01\0\0\0cached-module";
    let hash = artifact_hash(artifact);
    assert_eq!(
        cache
            .store(&key, "author-a", CacheScope::Author, artifact, "roc-0.1")
            .unwrap(),
        StoreOutcome::Stored
    );
    assert_eq!(cache.entry_count(), 1);

    match cache.lookup(&key, "author-a").unwrap() {
        Lookup::Hit {
            artifact: got,
            entry,
        } => {
            assert_eq!(got, artifact);
            assert_eq!(entry.artifact_hash, hash);
        }
        other => panic!("expected cache hit, got {other:?}"),
    }

    assert_eq!(cache.invalidate_compiler(&key.compiler_blake3), 1);
    assert_eq!(cache.entry_count(), 0);
}
