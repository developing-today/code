//! Spec-derived test table: `schema_lens` reversible lenses and plans (issue #20793).
//!
//! Contract in `pkgs/id/crates/id-core/src/schema_lens.rs`:
//! - `RenameLens` requires distinct valid field names (`InvalidField`, `IdenticalFields`),
//!   renames one root object field reversibly, and refuses non-objects (`NotAnObject`),
//!   absent sources (`MissingSource`), and destination collisions (`DestinationExists`).
//! - `WrapLens` requires distinct valid field/wrapper names (`InvalidDeclaration`),
//!   moves a root field into `{ wrapper: { field: v } }` and reverses only when the
//!   wrapper is a single-member object containing `field` (`InvalidWrapper` otherwise).
//! - `RenameChain` requires 1..=32 steps (`InvalidLength`) and reports forward-order
//!   step indices on failure in both directions.
//! - `AddLens`, `RemoveLens`, and `ConvertLens` validate field names / bijective scalar
//!   tables (`InvalidDeclaration`), project and reverse cleanly, and refuse unmapped
//!   conversion values (`Unmapped`).
//! - `SchemaPlan` composes mixed `SchemaStep` operations, enforces `MAX_PLAN_DEPTH == 4`,
//!   produces deterministic `plan_hash()`, and round-trips via `to_json()` / `from_json()`.
//!
//! Coverage statement: covers RenameLens, WrapLens, RenameChain, AddLens, RemoveLens,
//! ConvertLens, and mixed SchemaPlan projection, reversal, error tables, and JSON wire
//! round-trip.

use id_core::schema_lens::{
    AddLens, ConvertLens, FieldLensError, MAX_PLAN_DEPTH, RemoveLens, RenameChain,
    RenameChainError, RenameError, RenameLens, SchemaPlan, SchemaPlanError, SchemaStep, WrapError,
    WrapLens,
};
use serde_json::json;

#[test]
fn spec_table_rename_and_wrap_lens_roundtrip_and_errors() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(RenameLens::new("", "b"), Err(RenameError::InvalidField));
    assert_eq!(RenameLens::new("a\n", "b"), Err(RenameError::InvalidField));
    assert_eq!(RenameLens::new("same", "same"), Err(RenameError::IdenticalFields));

    let rename = RenameLens::new("title", "name")?;
    assert_eq!(rename.old_field(), "title");
    assert_eq!(rename.new_field(), "name");

    let doc = json!({"title": "hello", "keep": 1});
    let projected = rename.project(&doc)?;
    assert_eq!(projected, json!({"name": "hello", "keep": 1}));
    assert_eq!(rename.reverse(&projected)?, doc);

    assert_eq!(rename.project(&json!(42)), Err(RenameError::NotAnObject));
    assert_eq!(rename.project(&json!({"other": 1})), Err(RenameError::MissingSource));
    assert_eq!(
        rename.project(&json!({"title": "a", "name": "b"})),
        Err(RenameError::DestinationExists)
    );

    assert_eq!(WrapLens::new("x", "x"), Err(WrapError::InvalidDeclaration));
    assert_eq!(WrapLens::new("", "w"), Err(WrapError::InvalidDeclaration));

    let wrap = WrapLens::new("email", "contact")?;
    assert_eq!(wrap.field(), "email");
    assert_eq!(wrap.wrapper(), "contact");

    let raw = json!({"email": "a@b.test", "id": 7});
    let wrapped = wrap.project(&raw)?;
    assert_eq!(wrapped, json!({"contact": {"email": "a@b.test"}, "id": 7}));
    assert_eq!(wrap.reverse(&wrapped)?, raw);
    assert_eq!(
        wrap.reverse(&json!({"contact": {"email": "a@b.test", "extra": 1}})),
        Err(WrapError::InvalidWrapper)
    );
    assert_eq!(
        wrap.reverse(&json!({"contact": "not-an-object"})),
        Err(WrapError::InvalidWrapper)
    );
    Ok(())
}

#[test]
fn spec_table_rename_chain_and_field_lenses() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(RenameChain::new(Vec::new()), Err(RenameChainError::InvalidLength));

    let chain = RenameChain::new(vec![
        RenameLens::new("a", "b")?,
        RenameLens::new("b", "c")?,
    ])?;
    assert_eq!(chain.len(), 2);
    assert!(!chain.is_empty());

    let input = json!({"a": "val"});
    let out = chain.project(&input)?;
    assert_eq!(out, json!({"c": "val"}));
    assert_eq!(chain.reverse(&out)?, input);

    assert_eq!(
        chain.project(&json!({"a": 1, "c": 2})),
        Err(RenameChainError::Step {
            index: 1,
            reason: RenameError::DestinationExists,
        })
    );

    let add = AddLens::new("version", json!(2))?;
    assert_eq!(add.field(), "version");
    assert_eq!(add.default_value(), &json!(2));
    let added = add.project(&json!({"id": 1}))?;
    assert_eq!(added, json!({"id": 1, "version": 2}));
    assert_eq!(add.reverse(&added)?, json!({"id": 1}));
    assert_eq!(
        add.project(&json!({"version": 1})),
        Err(FieldLensError::DestinationExists)
    );

    let remove = RemoveLens::new("legacy", json!(false))?;
    let removed = remove.project(&json!({"legacy": true, "id": 1}))?;
    assert_eq!(removed, json!({"id": 1}));
    assert_eq!(
        remove.reverse(&removed)?,
        json!({"legacy": false, "id": 1})
    );

    // Non-bijective conversion table is refused.
    assert_eq!(
        ConvertLens::new(
            "status",
            vec![
                (json!("open"), json!(1)),
                (json!("active"), json!(1)),
            ],
        ),
        Err(FieldLensError::InvalidDeclaration)
    );
    let convert = ConvertLens::new(
        "status",
        vec![
            (json!("open"), json!(1)),
            (json!("closed"), json!(2)),
        ],
    )?;
    let conv_out = convert.project(&json!({"status": "open"}))?;
    assert_eq!(conv_out, json!({"status": 1}));
    assert_eq!(convert.reverse(&conv_out)?, json!({"status": "open"}));
    assert_eq!(
        convert.project(&json!({"status": "unknown"})),
        Err(FieldLensError::Unmapped)
    );
    Ok(())
}

#[test]
fn spec_table_schema_plan_composition_and_json_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(MAX_PLAN_DEPTH, 4);
    assert_eq!(SchemaPlan::new(Vec::new()), Err(SchemaPlanError::InvalidLength));

    let plan = SchemaPlan::new(vec![
        SchemaStep::Rename(RenameLens::new("user_name", "handle")?),
        SchemaStep::Wrap(WrapLens::new("handle", "profile")?),
        SchemaStep::Add(AddLens::new("schema_rev", json!(2))?),
        SchemaStep::Convert(ConvertLens::new(
            "role",
            vec![
                (json!("member"), json!("m")),
                (json!("admin"), json!("a")),
            ],
        )?),
    ])?;

    assert_eq!(plan.len(), 4);
    assert!(!plan.is_empty());
    assert_eq!(plan.depth(), 0);
    assert!(plan.steps()[0].is_rename());
    assert!(plan.steps()[1].is_wrap());

    let doc = json!({"user_name": "drew", "role": "admin"});
    let projected = plan.project(&doc)?;
    assert_eq!(
        projected,
        json!({"profile": {"handle": "drew"}, "schema_rev": 2, "role": "a"})
    );
    assert_eq!(plan.reverse(&projected)?, doc);

    let wire = plan.to_json()?;
    let decoded = SchemaPlan::from_json(&wire)?;
    assert_eq!(decoded.plan_hash(), plan.plan_hash());
    assert_eq!(decoded.project(&doc)?, projected);
    Ok(())
}
