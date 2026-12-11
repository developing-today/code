#![allow(clippy::unwrap_used, clippy::expect_used)]

use atlas_core::trace::{
    TRACE_SCHEMA, TraceContext, canonical_json, new_query_id, parameters_hash, query_text_hash,
    rfc3339_utc, sha256_hex,
};
use serde_json::json;

#[test]
fn trace_hashing_canonical_json_and_utc_formatting() {
    assert_eq!(TRACE_SCHEMA, "atlas-query-trace/v1");

    let ctx = TraceContext::new("cli", "agent", "worker-1");
    assert_eq!(ctx.surface, "cli");
    assert_eq!(ctx.requester_kind, "agent");
    assert_eq!(ctx.requester_id, "worker-1");

    let id1 = new_query_id();
    let id2 = new_query_id();
    assert!(!id1.is_empty());
    assert_ne!(id1, id2);

    assert_eq!(sha256_hex(b"").len(), 64);
    assert_eq!(query_text_hash("hello"), query_text_hash("hello"));
    assert_ne!(query_text_hash("hello"), query_text_hash("world"));

    let c1 = canonical_json(&json!({"b": 1, "a": 2}));
    let c2 = canonical_json(&json!({"a": 2, "b": 1}));
    assert_eq!(c1, c2);
    assert_eq!(
        parameters_hash(&json!({"b": 1, "a": 2})),
        parameters_hash(&json!({"a": 2, "b": 1}))
    );

    assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
}
