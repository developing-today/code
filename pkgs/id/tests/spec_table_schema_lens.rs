#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test table: `schema_lens` primitive lenses, rename chains,
//! composite `SchemaPlan` projection/reversal, and JSON wire round-trips (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/schema_lens.rs`:
//! - `RenameLens` and `WrapLens` enforce valid distinct field names, require root JSON
//!   objects, reject missing sources or colliding destinations, and satisfy `reverse(project(x)) == x`.
//! - `RenameChain` requires 1..=32 steps and reports failing step indices in forward order.
//! - `AddLens`, `RemoveLens`, and `ConvertLens` validate field names, scalar bijective
//!   conversion tables, and round-trip unmodified fields.
//! - `SchemaPlan` composes `Rename`, `Wrap`, `Add`, `Remove`, `Convert`, `Hoist`, `Plunge`,
//!   `In`, `Map`, and `Head` steps with `MAX_PLAN_DEPTH == 4` and deterministic JSON wire
//!   serialization (`to_json` / `from_json`).

use id_core::schema_lens::{
    AddLens, ConvertLens, FieldLensError, HeadLens, HoistLens, InLens, MAX_PLAN_DEPTH, MapLens,
    PlungeLens, RemoveLens, RenameChain, RenameChainError, RenameError, RenameLens, SchemaPlan,
    SchemaPlanError, SchemaStep, WrapError, WrapLens,
};
use serde_json::json;

#[test]
fn spec_table_schema_lens_rename_and_wrap() {
    assert_eq!(MAX_PLAN_DEPTH, 4);

    // RenameLens validation
    assert_eq!(RenameLens::new("", "b"), Err(RenameError::InvalidField));
    assert_eq!(RenameLens::new("a", "a"), Err(RenameError::IdenticalFields));
    assert_eq!(
        RenameLens::new(&"x".repeat(129), "b"),
        Err(RenameError::InvalidField)
    );

    let r = RenameLens::new("old_name", "new_name").unwrap();
    assert_eq!(r.old_field(), "old_name");
    assert_eq!(r.new_field(), "new_name");
    assert_eq!(
        r.lens_hash(),
        RenameLens::new("old_name", "new_name").unwrap().lens_hash()
    );
    assert_ne!(
        r.lens_hash(),
        RenameLens::new("old_name", "other").unwrap().lens_hash()
    );

    let src = json!({"old_name": 42, "keep": true});
    let proj = r.project(&src).unwrap();
    assert_eq!(proj, json!({"new_name": 42, "keep": true}));
    assert_eq!(r.reverse(&proj).unwrap(), src);

    assert_eq!(r.project(&json!(123)), Err(RenameError::NotAnObject));
    assert_eq!(
        r.project(&json!({"keep": 1})),
        Err(RenameError::MissingSource)
    );
    assert_eq!(
        r.project(&json!({"old_name": 1, "new_name": 2})),
        Err(RenameError::DestinationExists)
    );

    // WrapLens validation and round-trip
    assert_eq!(WrapLens::new("x", "x"), Err(WrapError::InvalidDeclaration));
    let w = WrapLens::new("city", "address").unwrap();
    let w_src = json!({"city": "Osseo", "id": 7});
    let w_proj = w.project(&w_src).unwrap();
    assert_eq!(w_proj, json!({"address": {"city": "Osseo"}, "id": 7}));
    assert_eq!(w.reverse(&w_proj).unwrap(), w_src);
    assert_eq!(
        w.reverse(&json!({"address": {"city": "Osseo", "extra": 1}})),
        Err(WrapError::InvalidWrapper)
    );
}

#[test]
fn spec_table_schema_lens_rename_chain_and_field_lenses() {
    assert_eq!(
        RenameChain::new(vec![]),
        Err(RenameChainError::InvalidLength)
    );
    let too_long: Vec<_> = (0..33)
        .map(|i| RenameLens::new(&format!("f{i}"), &format!("g{i}")).unwrap())
        .collect();
    assert_eq!(
        RenameChain::new(too_long),
        Err(RenameChainError::InvalidLength)
    );

    let chain = RenameChain::new(vec![
        RenameLens::new("a", "b").unwrap(),
        RenameLens::new("b", "c").unwrap(),
    ])
    .unwrap();
    assert_eq!(chain.len(), 2);
    assert!(!chain.is_empty());

    let input = json!({"a": "hello"});
    let out = chain.project(&input).unwrap();
    assert_eq!(out, json!({"c": "hello"}));
    assert_eq!(chain.reverse(&out).unwrap(), input);

    // Failing step index reported in forward order
    assert_eq!(
        chain.project(&json!({"a": 1, "c": 2})),
        Err(RenameChainError::Step {
            index: 1,
            reason: RenameError::DestinationExists,
        })
    );

    // AddLens / RemoveLens / ConvertLens
    let add = AddLens::new("status", json!("active")).unwrap();
    let added = add.project(&json!({"id": 1})).unwrap();
    assert_eq!(added, json!({"id": 1, "status": "active"}));
    assert_eq!(add.reverse(&added).unwrap(), json!({"id": 1}));

    let rem = RemoveLens::new("legacy", json!(0)).unwrap();
    let removed = rem.project(&json!({"id": 1, "legacy": 9})).unwrap();
    assert_eq!(removed, json!({"id": 1}));
    assert_eq!(
        rem.reverse(&removed).unwrap(),
        json!({"id": 1, "legacy": 0})
    );

    // ConvertLens rejects empty or non-bijective tables
    assert_eq!(
        ConvertLens::new("tier", vec![]),
        Err(FieldLensError::InvalidDeclaration)
    );
    assert_eq!(
        ConvertLens::new("tier", vec![(json!("a"), json!(1)), (json!("b"), json!(1))]),
        Err(FieldLensError::InvalidDeclaration)
    );

    let conv = ConvertLens::new(
        "tier",
        vec![(json!("free"), json!(0)), (json!("pro"), json!(1))],
    )
    .unwrap();
    let c_proj = conv.project(&json!({"tier": "pro"})).unwrap();
    assert_eq!(c_proj, json!({"tier": 1}));
    assert_eq!(conv.reverse(&c_proj).unwrap(), json!({"tier": "pro"}));
    assert_eq!(
        conv.project(&json!({"tier": "enterprise"})),
        Err(FieldLensError::Unmapped)
    );
}

#[test]
fn spec_table_schema_lens_plan_composition_and_json_wire() {
    assert_eq!(SchemaPlan::new(vec![]), Err(SchemaPlanError::InvalidLength));

    let inner = SchemaPlan::new(vec![SchemaStep::Rename(
        RenameLens::new("k", "key").unwrap(),
    )])
    .unwrap();

    let plan = SchemaPlan::new(vec![
        SchemaStep::Hoist(HoistLens::new("meta", "tag").unwrap()),
        SchemaStep::Plunge(PlungeLens::new("meta", "tag").unwrap()),
        SchemaStep::In(InLens::new("meta", inner.clone()).unwrap()),
        SchemaStep::Map(MapLens::new("items", inner).unwrap()),
        SchemaStep::Head(HeadLens::new("singleton").unwrap()),
    ])
    .unwrap();

    assert_eq!(plan.len(), 5);
    assert_eq!(plan.depth(), 2);

    let doc = json!({
        "meta": {"tag": "v1", "k": 10},
        "items": [{"k": 1}, {"k": 2}],
        "singleton": ["only"]
    });
    let projected = plan.project(&doc).unwrap();
    assert_eq!(
        projected,
        json!({
            "meta": {"tag": "v1", "key": 10},
            "items": [{"key": 1}, {"key": 2}],
            "singleton": "only"
        })
    );
    assert_eq!(plan.reverse(&projected).unwrap(), doc);

    // JSON wire round-trip preserves exact plan and plan_hash
    let wire = plan.to_json().unwrap();
    let decoded = SchemaPlan::from_json(&wire).unwrap();
    assert_eq!(decoded, plan);
    assert_eq!(decoded.plan_hash(), plan.plan_hash());
}

#[test]
fn table_rename_lens_validation_roundtrip_and_errors() {
    // Construction errors.
    assert_eq!(RenameLens::new("", "b"), Err(RenameError::InvalidField));
    assert_eq!(RenameLens::new("a", ""), Err(RenameError::InvalidField));
    assert_eq!(
        RenameLens::new("a\x00", "b"),
        Err(RenameError::InvalidField)
    );
    assert_eq!(
        RenameLens::new("same", "same"),
        Err(RenameError::IdenticalFields)
    );

    let lens = RenameLens::new("title", "headline").unwrap();
    assert_eq!(lens.old_field(), "title");
    assert_eq!(lens.new_field(), "headline");

    // Round-trip projection and reverse.
    let src = json!({"title": "Hello", "count": 3});
    let projected = lens.project(&src).unwrap();
    assert_eq!(projected, json!({"headline": "Hello", "count": 3}));
    assert_eq!(lens.reverse(&projected).unwrap(), src);

    // Runtime refusals.
    assert_eq!(lens.project(&json!(42)), Err(RenameError::NotAnObject));
    assert_eq!(
        lens.project(&json!({"other": 1})),
        Err(RenameError::MissingSource)
    );
    assert_eq!(
        lens.project(&json!({"title": "a", "headline": "b"})),
        Err(RenameError::DestinationExists)
    );
}
#[test]
fn table_wrap_lens_roundtrip_and_domain_separated_hashes() {
    assert_eq!(WrapLens::new("x", "x"), Err(WrapError::InvalidDeclaration));
    assert_eq!(WrapLens::new("", "w"), Err(WrapError::InvalidDeclaration));

    let wrap = WrapLens::new("name", "profile").unwrap();
    let rename = RenameLens::new("name", "profile").unwrap();
    assert_ne!(
        wrap.lens_hash(),
        rename.lens_hash(),
        "wrap and rename hashes must be domain-separated"
    );

    let src = json!({"name": "Ada", "active": true});
    let wrapped = wrap.project(&src).unwrap();
    assert_eq!(wrapped, json!({"profile": {"name": "Ada"}, "active": true}));
    assert_eq!(wrap.reverse(&wrapped).unwrap(), src);

    // Reverse refuses wrapper objects with extra unexpected fields.
    assert_eq!(
        wrap.reverse(&json!({"profile": {"name": "Ada", "extra": 1}})),
        Err(WrapError::InvalidWrapper)
    );
}
#[test]
fn table_add_remove_and_convert_field_lenses() {
    // AddLens adds default on project, drops matching value on reverse.
    let add = AddLens::new("status", json!("draft")).unwrap();
    let base = json!({"id": 1});
    let added = add.project(&base).unwrap();
    assert_eq!(added, json!({"id": 1, "status": "draft"}));
    assert_eq!(add.reverse(&added).unwrap(), base);
    assert!(add.project(&added).is_err());

    // RemoveLens drops field on project, restores default on reverse.
    let rem = RemoveLens::new("legacy", json!(false)).unwrap();
    let with_legacy = json!({"id": 1, "legacy": false});
    let stripped = rem.project(&with_legacy).unwrap();
    assert_eq!(stripped, json!({"id": 1}));
    assert_eq!(rem.reverse(&stripped).unwrap(), with_legacy);

    // ConvertLens bijective table.
    let conv = ConvertLens::new(
        "level",
        vec![(json!("low"), json!(1)), (json!("high"), json!(2))],
    )
    .unwrap();
    let v1 = json!({"level": "high"});
    let v2 = conv.project(&v1).unwrap();
    assert_eq!(v2, json!({"level": 2}));
    assert_eq!(conv.reverse(&v2).unwrap(), v1);

    // Non-bijective duplicate output rejected at construction.
    assert_eq!(
        ConvertLens::new(
            "level",
            vec![(json!("a"), json!(1)), (json!("b"), json!(1))],
        ),
        Err(FieldLensError::InvalidDeclaration)
    );
}
#[test]
fn table_rename_chain_and_schema_plan_composition() {
    assert_eq!(
        RenameChain::new(vec![]),
        Err(RenameChainError::InvalidLength)
    );
    assert_eq!(SchemaPlan::new(vec![]), Err(SchemaPlanError::InvalidLength));

    let plan = SchemaPlan::new(vec![
        SchemaStep::Rename(RenameLens::new("title", "name").unwrap()),
        SchemaStep::Wrap(WrapLens::new("name", "meta").unwrap()),
        SchemaStep::Add(AddLens::new("version", json!(2)).unwrap()),
    ])
    .unwrap();
    assert_eq!(plan.len(), 3);
    assert!(!plan.is_empty());
    assert_eq!(plan.depth(), 1);
    assert!(plan.steps()[0].is_rename());
    assert!(plan.steps()[1].is_wrap());

    let input = json!({"title": "Spec", "id": 7});
    let output = plan.project(&input).unwrap();
    assert_eq!(
        output,
        json!({"meta": {"name": "Spec"}, "id": 7, "version": 2})
    );
    assert_eq!(plan.reverse(&output).unwrap(), input);

    // Plan hash is deterministic and order-sensitive.
    let plan_same = SchemaPlan::new(plan.steps().to_vec()).unwrap();
    assert_eq!(plan.plan_hash(), plan_same.plan_hash());
    assert_eq!(
        plan.project(&json!("not-object")),
        Err(SchemaPlanError::NotAnObject)
    );
}
