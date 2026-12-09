//! Contract tests for `atlas_core::embed`.

use atlas_core::embed::{finish_query_vector, FixedEmbedder, QueryEmbedder, QUERY_PROMPT};

#[test]
fn finish_query_vector_normalizes_and_truncates() {
    assert_eq!(QUERY_PROMPT, "query: ");

    let v = finish_query_vector(vec![3.0, 4.0, 100.0], 2).expect("valid vector");
    assert_eq!(v.len(), 2);
    assert!((v[0] - 0.6).abs() < 1e-5);
    assert!((v[1] - 0.8).abs() < 1e-5);

    assert!(finish_query_vector(vec![0.0, 0.0], 2).is_err());
}

#[test]
fn fixed_embedder_returns_configured_vector() {
    let emb = FixedEmbedder {
        vector: vec![3.0, 4.0],
    };
    let out = emb.embed_query("hello", 2).expect("fixed embedder succeeds");
    assert_eq!(out.len(), 2);
}
