#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world_cache::{
    CacheKeyInput, CacheScope, Lookup, StoreOutcome, WorldCache, artifact_hash, cache_key,
    dll_closure_hash, validate_lru_bytes,
};

fn key_input(compiler: &str, platform: &str) -> CacheKeyInput {
    CacheKeyInput {
        platform_tree_hash: platform.to_owned(),
        source_closure_hash: "src-1".to_owned(),
        dll_closure_hash: dll_closure_hash(&["b".to_owned(), "a".to_owned()]),
        compiler_blake3: compiler.to_owned(),
        target: "wasm32-unknown-unknown".to_owned(),
        interface_hash: Some("iface-1".to_owned()),
    }
}

#[test]
fn cache_store_lookup_scoping_and_invalidation() {
    assert_eq!(
        dll_closure_hash(&["b".to_owned(), "a".to_owned()]),
        dll_closure_hash(&["a".to_owned(), "b".to_owned()])
    );
    validate_lru_bytes(4096, 1024).unwrap();
    assert!(validate_lru_bytes(512, 1024).is_err());

    let dir = tempfile::tempdir().unwrap();
    let cache = WorldCache::open(dir.path().to_path_buf(), 1024 * 1024).unwrap();
    let input = key_input("comp-v1", "plat-v1");
    assert_eq!(cache_key(&input), cache_key(&input));

    let bytes = b"\0asm\x01\0\0\0 cached-module";
    let h = artifact_hash(bytes);
    assert!(
        cache
            .record_determinism_proof("comp-v1", "plat-v1", &h, &h)
            .unwrap()
    );
    assert!(cache.has_determinism_proof("comp-v1", "plat-v1"));

    let outcome = cache
        .store(&input, "alice", CacheScope::Author, bytes, "1.0.0")
        .unwrap();
    assert!(matches!(outcome, StoreOutcome::Stored));
    assert_eq!(cache.entry_count(), 1);

    assert!(matches!(
        cache.lookup(&input, "alice").unwrap(),
        Lookup::Hit { ref artifact, .. } if artifact == bytes
    ));
    assert!(matches!(cache.lookup(&input, "bob").unwrap(), Lookup::Miss));

    let removed = cache.invalidate_compiler("comp-v1");
    assert_eq!(removed, 1);
    assert_eq!(cache.entry_count(), 0);
}
