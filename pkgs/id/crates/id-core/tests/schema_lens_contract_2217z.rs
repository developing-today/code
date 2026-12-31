//! Contract tests for reversible v1 JSON schema lenses (`id_core::schema_lens`).
//!
//! Exercises `RenameLens`, `WrapLens`, `RenameChain`, and `SchemaPlan`
//! roundtrip reversibility, BLAKE3 identity hashing, and error refusals.

use id_core::schema_lens::{
    RenameChain, RenameError, RenameLens, SchemaPlan, SchemaStep, WrapError, WrapLens,
};
use serde_json::json;

#[test]
fn rename_lens_projects_reverses_and_hashes_deterministically() -> Result<(), String> {
    assert_eq!(RenameLens::new("", "b"), Err(RenameError::InvalidField));
    assert_eq!(RenameLens::new("a\nb", "c"), Err(RenameError::InvalidField));
    assert_eq!(
        RenameLens::new("same", "same"),
        Err(RenameError::IdenticalFields)
    );

    let lens = RenameLens::new("old_name", "new_name")
        .map_err(|err| format!("RenameLens::new failed: {err:?}"))?;
    assert_eq!(lens.old_field(), "old_name");
    assert_eq!(lens.new_field(), "new_name");
    assert_eq!(lens.lens_hash(), lens.lens_hash());

    let rev_lens = RenameLens::new("new_name", "old_name")
        .map_err(|err| format!("reverse RenameLens::new failed: {err:?}"))?;
    assert_ne!(lens.lens_hash(), rev_lens.lens_hash());

    let input = json!({"old_name": 42, "keep": true});
    let projected = lens
        .project(&input)
        .map_err(|err| format!("project failed: {err:?}"))?;
    assert_eq!(projected, json!({"new_name": 42, "keep": true}));

    let restored = lens
        .reverse(&projected)
        .map_err(|err| format!("reverse failed: {err:?}"))?;
    assert_eq!(restored, input);

    assert_eq!(lens.project(&json!(123)), Err(RenameError::NotAnObject));
    assert_eq!(
        lens.project(&json!({"other": 1})),
        Err(RenameError::MissingSource)
    );
    assert_eq!(
        lens.project(&json!({"old_name": 1, "new_name": 2})),
        Err(RenameError::DestinationExists)
    );
    Ok(())
}

#[test]
fn wrap_lens_wraps_unwraps_and_rejects_malformed_wrappers() -> Result<(), String> {
    assert_eq!(WrapLens::new("x", "x"), Err(WrapError::InvalidDeclaration));
    assert_eq!(
        WrapLens::new("", "wrap"),
        Err(WrapError::InvalidDeclaration)
    );

    let lens =
        WrapLens::new("title", "meta").map_err(|err| format!("WrapLens::new failed: {err:?}"))?;
    assert_eq!(lens.field(), "title");
    assert_eq!(lens.wrapper(), "meta");

    let input = json!({"title": "Guide", "version": 1});
    let wrapped = lens
        .project(&input)
        .map_err(|err| format!("wrap project failed: {err:?}"))?;
    assert_eq!(wrapped, json!({"meta": {"title": "Guide"}, "version": 1}));

    let unwrapped = lens
        .reverse(&wrapped)
        .map_err(|err| format!("wrap reverse failed: {err:?}"))?;
    assert_eq!(unwrapped, input);

    assert_eq!(
        lens.reverse(&json!({"meta": {"title": "Guide", "extra": 1}})),
        Err(WrapError::InvalidWrapper)
    );
    assert_eq!(
        lens.reverse(&json!({"meta": "not-an-object"})),
        Err(WrapError::InvalidWrapper)
    );
    Ok(())
}

#[test]
fn rename_chain_and_schema_plan_compose_reversibly_with_json_wire_roundtrip() -> Result<(), String>
{
    let step1 = RenameLens::new("a", "b").map_err(|err| format!("step1 failed: {err:?}"))?;
    let step2 = RenameLens::new("b", "c").map_err(|err| format!("step2 failed: {err:?}"))?;
    let chain = RenameChain::new(vec![step1.clone(), step2.clone()])
        .map_err(|err| format!("RenameChain::new failed: {err:?}"))?;
    assert_eq!(chain.len(), 2);
    assert!(!chain.is_empty());

    let doc = json!({"a": "hello", "untouched": 7});
    let moved = chain
        .project(&doc)
        .map_err(|err| format!("chain project failed: {err:?}"))?;
    assert_eq!(moved, json!({"c": "hello", "untouched": 7}));
    let back = chain
        .reverse(&moved)
        .map_err(|err| format!("chain reverse failed: {err:?}"))?;
    assert_eq!(back, doc);

    let wrap = WrapLens::new("c", "envelope").map_err(|err| format!("wrap failed: {err:?}"))?;
    let plan = SchemaPlan::new(vec![
        SchemaStep::Rename(step1),
        SchemaStep::Rename(step2),
        SchemaStep::Wrap(wrap),
    ])
    .map_err(|err| format!("SchemaPlan::new failed: {err:?}"))?;
    assert_eq!(plan.len(), 3);
    assert!(!plan.is_empty());

    let wire = plan
        .to_json()
        .map_err(|err| format!("plan to_json failed: {err:?}"))?;
    let decoded =
        SchemaPlan::from_json(&wire).map_err(|err| format!("plan from_json failed: {err:?}"))?;
    assert_eq!(decoded.plan_hash(), plan.plan_hash());

    let out = decoded
        .project(&doc)
        .map_err(|err| format!("plan project failed: {err:?}"))?;
    assert_eq!(out, json!({"envelope": {"c": "hello"}, "untouched": 7}));
    let restored = decoded
        .reverse(&out)
        .map_err(|err| format!("plan reverse failed: {err:?}"))?;
    assert_eq!(restored, doc);
    Ok(())
}
