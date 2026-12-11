//! Contract tests for `atlas_core::embed_cache`.

use atlas_core::embed_cache::{
    cache_key, normalize_query_text, QueryEmbeddingCache, DEFAULT_MEMORY_CAPACITY,
    ENV_TURSO_TOKEN, ENV_TURSO_URL,
};

#[test]
fn constants_normalization_and_cache_keys() {
    assert_eq!(DEFAULT_MEMORY_CAPACITY, 10_000);
    assert_eq!(ENV_TURSO_URL, "ATLAS_EMBED_CACHE_TURSO_URL");
    assert_eq!(ENV_TURSO_TOKEN, "ATLAS_EMBED_CACHE_TURSO_TOKEN");

    assert_eq!(normalize_query_text("  hello   world \n"), "hello world");

    let k1 = cache_key("m1", "r1", "hello world");
    let k2 = cache_key("m1", "r1", "hello world");
    let k3 = cache_key("m1", "r2", "hello world");
    assert_eq!(k1, k2);
    assert_ne!(k1, k3);
}

#[test]
fn memory_cache_put_and_get_roundtrip() {
    let cache = QueryEmbeddingCache::new("model-a", "rev-1");
    assert!(cache.get("rust tests").is_none());
    cache.put("rust tests", vec![0.6, 0.8]);
    assert_eq!(cache.get("rust tests"), Some(vec![0.6, 0.8]));
}
