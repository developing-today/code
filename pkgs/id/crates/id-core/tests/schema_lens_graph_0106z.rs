//! Integration tests for `id_core::schema_lens_graph` (#22021).

use serde_json::json;

use id_core::id_shape::{ContentId, HashProfile};
use id_core::schema_lens::{
    AddLens, RemoveLens, RenameError, RenameLens, SchemaPlan, SchemaPlanError, SchemaStep,
    SchemaStepError,
};
use id_core::schema_lens_graph::{
    BlobError, GraphError, LensGraph, MAX_HOPS, TranslateError, plan_blob, plan_from_blob,
};

fn schema(n: u32) -> Result<ContentId, Box<dyn std::error::Error>> {
    Ok(ContentId::of_bytes(
        HashProfile::RawBlake3_256,
        format!("schema-v{n}").as_bytes(),
    )?)
}

fn rename_plan(from: &str, to: &str) -> Result<SchemaPlan, Box<dyn std::error::Error>> {
    Ok(SchemaPlan::new(vec![SchemaStep::Rename(RenameLens::new(
        from, to,
    )?)])?)
}

#[test]
fn graph_empty_idempotent_duplicate_and_conflict_invariants()
-> Result<(), Box<dyn std::error::Error>> {
    let mut graph = LensGraph::new();
    assert!(graph.is_empty());
    assert_eq!(graph.len(), 0);

    let s1 = schema(1)?;
    let s2 = schema(2)?;
    let p_a = rename_plan("a", "b")?;
    let p_other = rename_plan("a", "c")?;

    // Self-edge is always refused.
    assert_eq!(graph.insert(&s1, &s1, p_a.clone()), Err(GraphError::SameSchema));
    assert!(graph.is_empty());

    // First insert succeeds; identical re-insert is idempotent.
    assert_eq!(graph.insert(&s1, &s2, p_a.clone()), Ok(()));
    assert!(!graph.is_empty());
    assert_eq!(graph.len(), 1);
    assert_eq!(graph.insert(&s1, &s2, p_a.clone()), Ok(()));
    assert_eq!(graph.len(), 1);

    // Different plan on same direction or any plan on reverse direction is Conflict.
    assert_eq!(graph.insert(&s1, &s2, p_other), Err(GraphError::Conflict));
    assert_eq!(
        graph.insert(&s2, &s1, rename_plan("b", "a")?),
        Err(GraphError::Conflict)
    );
    assert_eq!(graph.len(), 1);
    Ok(())
}

#[test]
fn mixed_forward_and_reverse_chain_round_trips_and_reports_mid_chain_hop_index()
-> Result<(), Box<dyn std::error::Error>> {
    let s1 = schema(1)?;
    let s2 = schema(2)?;
    let s3 = schema(3)?;
    let s4 = schema(4)?;

    let mut graph = LensGraph::new();
    graph.insert(&s1, &s2, rename_plan("author", "writer")?)?;
    graph.insert(
        &s3,
        &s2,
        SchemaPlan::new(vec![SchemaStep::Remove(RemoveLens::new(
            "draft",
            json!(false),
        )?)])?,
    )?;
    graph.insert(&s3, &s4, rename_plan("writer", "creator")?)?;

    // Same-schema translation is a zero-hop identity.
    let v1 = json!({"author": "Ada", "body": "hello"});
    assert_eq!(graph.path(&s1, &s1).map(|h| h.len()), Some(0));
    assert_eq!(graph.translate(&s1, &s1, &v1), Ok(v1.clone()));

    // s1 -> s2 (forward) -> s3 (reverse Remove restores default) -> s4 (forward).
    let Some(hops) = graph.path(&s1, &s4) else {
        assert!(graph.path(&s1, &s4).is_some());
        return Ok(());
    };
    assert_eq!(hops.len(), 3);
    assert!(!hops[0].reverse);
    assert!(hops[1].reverse);
    assert!(!hops[2].reverse);

    let v4 = graph.translate(&s1, &s4, &v1)?;
    assert_eq!(
        v4,
        json!({"creator": "Ada", "body": "hello", "draft": false})
    );
    assert_eq!(graph.translate(&s4, &s1, &v4), Ok(v1));

    // A record missing "writer" passes hop 0 (s3 -> s2? no, test s2 -> s4 where hop 0 is reverse Remove
    // adding "draft": false, and hop 1 is Rename("writer", "creator") which refuses MissingSource).
    let broken_v2 = json!({"body": "no writer"});
    assert_eq!(
        graph.translate(&s2, &s4, &broken_v2),
        Err(TranslateError::Hop {
            index: 1,
            error: SchemaPlanError::Step {
                index: 0,
                reason: SchemaStepError::Rename(RenameError::MissingSource),
            },
        })
    );
    Ok(())
}

#[test]
fn bfs_path_is_deterministic_across_insertion_orders_and_enforces_max_hops()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(MAX_HOPS, 16);

    // Diamond graph: s0 -> s1 -> s3 and s0 -> s2 -> s3; insertion order must not change chosen path.
    let s0 = schema(100)?;
    let s1 = schema(101)?;
    let s2 = schema(102)?;
    let s3 = schema(103)?;

    let e01 = rename_plan("k", "k1")?;
    let e13 = rename_plan("k1", "k3")?;
    let e02 = rename_plan("k", "k2")?;
    let e23 = rename_plan("k2", "k3")?;

    let mut g_a = LensGraph::new();
    g_a.insert(&s0, &s1, e01.clone())?;
    g_a.insert(&s1, &s3, e13.clone())?;
    g_a.insert(&s0, &s2, e02.clone())?;
    g_a.insert(&s2, &s3, e23.clone())?;

    let mut g_b = LensGraph::new();
    g_b.insert(&s2, &s3, e23)?;
    g_b.insert(&s0, &s2, e02)?;
    g_b.insert(&s1, &s3, e13)?;
    g_b.insert(&s0, &s1, e01)?;

    let path_a: Option<Vec<_>> = g_a
        .path(&s0, &s3)
        .map(|h| h.iter().map(|hop| (hop.plan.plan_hash(), hop.reverse)).collect());
    let path_b: Option<Vec<_>> = g_b
        .path(&s0, &s3)
        .map(|h| h.iter().map(|hop| (hop.plan.plan_hash(), hop.reverse)).collect());
    assert_eq!(path_a, path_b);
    assert_eq!(path_a.as_ref().map(Vec::len), Some(2));

    // Exact MAX_HOPS chain succeeds; MAX_HOPS + 1 returns NoPath.
    let mut chain = LensGraph::new();
    let max_u32 = u32::try_from(MAX_HOPS)?;
    for n in 0..=max_u32 {
        let plan = SchemaPlan::new(vec![SchemaStep::Add(AddLens::new(
            &format!("f{n}"),
            json!(n),
        )?)])?;
        chain.insert(&schema(n)?, &schema(n + 1)?, plan)?;
    }
    assert_eq!(
        chain.path(&schema(0)?, &schema(max_u32)?).map(|h| h.len()),
        Some(MAX_HOPS)
    );
    assert!(chain.path(&schema(0)?, &schema(max_u32 + 1)?).is_none());
    assert_eq!(
        chain.translate(&schema(0)?, &schema(max_u32 + 1)?, &json!({})),
        Err(TranslateError::NoPath)
    );
    Ok(())
}

#[test]
fn plan_blob_round_trips_and_rejects_wrong_name_or_corrupt_wire()
-> Result<(), Box<dyn std::error::Error>> {
    let plan = rename_plan("old_key", "new_key")?;
    let (hash, bytes) = plan_blob(&plan)?;
    assert_eq!(hash, plan.plan_hash());
    assert_eq!(plan_from_blob(&hash, &bytes), Ok(plan));

    let mut wrong_hash = hash;
    wrong_hash[0] ^= 0xFF;
    assert_eq!(plan_from_blob(&wrong_hash, &bytes), Err(BlobError::WrongName));
    assert!(matches!(
        plan_from_blob(&hash, b"not-valid-json"),
        Err(BlobError::Wire(_))
    ));
    Ok(())
}
