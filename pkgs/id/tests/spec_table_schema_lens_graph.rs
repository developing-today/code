//! Spec-derived test table: Schema Lens Graph (issue #20793).
//!
//! Contract source: `pkgs/id/crates/id-core/src/schema_lens_graph.rs`
//! (#22021, #23177).
//!
//! - `LensGraph::insert` rejects self-edges (`GraphError::SameSchema`),
//!   accepts idempotent re-insertion of the exact same plan in the same
//!   direction, and rejects any different plan or reverse-direction duplicate
//!   with `GraphError::Conflict`.
//! - `LensGraph::path` returns an empty chain for identical schemas, finds the
//!   shortest BFS path up to `MAX_HOPS` (16) using forward and reverse edges,
//!   and returns `None` when disconnected or exceeding `MAX_HOPS`.
//! - `LensGraph::translate` executes the chosen chain forward/backward and
//!   reports `TranslateError::NoPath` or `TranslateError::Hop { index, error }`
//!   on the first failing step.
//! - `plan_blob` and `plan_from_blob` encode/decode content-addressed v1 plans
//!   keyed by `plan_hash`, rejecting wire errors and hash mismatches.
//!
//! Coverage statement: covers `MAX_HOPS`, `GraphError`, `TranslateError`,
//! `BlobError`, `Hop`, `LensGraph::{new, len, is_empty, insert, path,
//! translate}`, `plan_blob`, and `plan_from_blob`. Does not cover network blob
//! fetching or schema registry discovery.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_shape::{ContentId, HashProfile};
use id_core::schema_lens::{
    RenameError, RenameLens, SchemaPlan, SchemaPlanError, SchemaStep, SchemaStepError,
};
use id_core::schema_lens_graph::{
    BlobError, GraphError, LensGraph, MAX_HOPS, TranslateError, plan_blob, plan_from_blob,
};
use serde_json::json;

fn schema_id(tag: &str) -> ContentId {
    ContentId::of_bytes(HashProfile::RawBlake3_256, tag.as_bytes()).unwrap()
}

fn rename_plan(old: &str, new: &str) -> SchemaPlan {
    SchemaPlan::new(vec![SchemaStep::Rename(RenameLens::new(old, new).unwrap())]).unwrap()
}

#[test]
fn insert_enforces_same_schema_idempotence_and_conflict() {
    let mut graph = LensGraph::new();
    assert!(graph.is_empty());
    assert_eq!(graph.len(), 0);

    let s1 = schema_id("schema-v1");
    let s2 = schema_id("schema-v2");
    let p_a = rename_plan("a", "b");
    let p_alt = rename_plan("a", "c");

    // Self-loop refused.
    assert_eq!(
        graph.insert(&s1, &s1, p_a.clone()),
        Err(GraphError::SameSchema)
    );
    assert!(graph.is_empty());

    // First insert succeeds.
    graph.insert(&s1, &s2, p_a.clone()).unwrap();
    assert!(!graph.is_empty());
    assert_eq!(graph.len(), 1);

    // Identical plan in same direction is idempotent.
    graph.insert(&s1, &s2, p_a.clone()).unwrap();
    assert_eq!(graph.len(), 1);

    // Different plan in same direction conflicts.
    assert_eq!(graph.insert(&s1, &s2, p_alt), Err(GraphError::Conflict));

    // Any plan in the opposite direction conflicts (edges are already reversible).
    assert_eq!(graph.insert(&s2, &s1, p_a), Err(GraphError::Conflict));
    assert_eq!(graph.len(), 1);
}

#[test]
fn path_handles_identity_shortest_chain_reverse_and_max_hops() {
    let mut graph = LensGraph::new();
    let s0 = schema_id("v0");
    let s1 = schema_id("v1");
    let s2 = schema_id("v2");

    // Same schema always yields an empty path, even on an empty graph.
    let empty_path = graph.path(&s0, &s0).unwrap();
    assert!(empty_path.is_empty());

    // Disconnected schemas yield None.
    assert!(graph.path(&s0, &s1).is_none());

    // Build two-hop chain s0 -> s1 -> s2, then add direct shortcut s0 -> s2.
    graph.insert(&s0, &s1, rename_plan("f0", "f1")).unwrap();
    graph.insert(&s1, &s2, rename_plan("f1", "f2")).unwrap();

    let two_hop = graph.path(&s0, &s2).unwrap();
    assert_eq!(two_hop.len(), 2);
    assert!(!two_hop[0].reverse);
    assert!(!two_hop[1].reverse);

    let rev_two_hop = graph.path(&s2, &s0).unwrap();
    assert_eq!(rev_two_hop.len(), 2);
    assert!(rev_two_hop[0].reverse);
    assert!(rev_two_hop[1].reverse);

    graph.insert(&s0, &s2, rename_plan("f0", "f2")).unwrap();
    let shortcut = graph.path(&s0, &s2).unwrap();
    assert_eq!(shortcut.len(), 1);
    assert!(!shortcut[0].reverse);

    // Verify MAX_HOPS boundary: chain of MAX_HOPS succeeds, MAX_HOPS + 1 returns None.
    assert_eq!(MAX_HOPS, 16);
    let mut chain = LensGraph::new();
    let nodes: Vec<ContentId> = (0..=(MAX_HOPS + 1))
        .map(|i| schema_id(&format!("chain-node-{i}")))
        .collect();
    for i in 0..=MAX_HOPS {
        let plan = rename_plan(&format!("k{i}"), &format!("k{}", i + 1));
        chain.insert(&nodes[i], &nodes[i + 1], plan).unwrap();
    }

    let at_limit = chain.path(&nodes[0], &nodes[MAX_HOPS]).unwrap();
    assert_eq!(at_limit.len(), MAX_HOPS);
    assert!(chain.path(&nodes[0], &nodes[MAX_HOPS + 1]).is_none());
}

#[test]
fn translate_chains_forward_reverse_and_reports_hop_errors() {
    let mut graph = LensGraph::new();
    let s0 = schema_id("rec-v0");
    let s1 = schema_id("rec-v1");
    let s2 = schema_id("rec-v2");
    let isolated = schema_id("rec-isolated");

    graph
        .insert(&s0, &s1, rename_plan("title", "name"))
        .unwrap();
    graph
        .insert(&s1, &s2, rename_plan("name", "label"))
        .unwrap();

    let rec0 = json!({"title": "hello", "keep": 42});
    let rec2 = graph.translate(&s0, &s2, &rec0).unwrap();
    assert_eq!(rec2, json!({"label": "hello", "keep": 42}));

    // Reverse translation across both hops restores the original record.
    let roundtrip = graph.translate(&s2, &s0, &rec2).unwrap();
    assert_eq!(roundtrip, rec0);

    // Identity translation is a no-op clone.
    assert_eq!(graph.translate(&s0, &s0, &rec0).unwrap(), rec0);

    // Disconnected target -> NoPath.
    assert_eq!(
        graph.translate(&s0, &isolated, &rec0),
        Err(TranslateError::NoPath)
    );

    // Hop 0 fails when source field is missing.
    let missing_hop0 = json!({"other": 1});
    assert_eq!(
        graph.translate(&s0, &s2, &missing_hop0),
        Err(TranslateError::Hop {
            index: 0,
            error: SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Rename(RenameError::MissingSource),
            },
        })
    );

    // Hop 1 fails when destination field already exists on the record.
    let collide_hop1 = json!({"title": "hello", "label": "existing"});
    assert_eq!(
        graph.translate(&s0, &s2, &collide_hop1),
        Err(TranslateError::Hop {
            index: 1,
            error: SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Rename(RenameError::DestinationExists),
            },
        })
    );
}

#[test]
fn plan_blob_and_plan_from_blob_verify_content_addressing() {
    let plan = rename_plan("old_field", "new_field");
    let (hash, bytes) = plan_blob(&plan).unwrap();
    assert_eq!(hash, plan.plan_hash());

    let decoded = plan_from_blob(&hash, &bytes).unwrap();
    assert_eq!(decoded, plan);

    let mut wrong_hash = hash;
    wrong_hash[0] ^= 0xff;
    assert_eq!(
        plan_from_blob(&wrong_hash, &bytes),
        Err(BlobError::WrongName)
    );

    assert!(matches!(
        plan_from_blob(&hash, b"not-valid-plan-json"),
        Err(BlobError::Wire(_))
    ));
}
