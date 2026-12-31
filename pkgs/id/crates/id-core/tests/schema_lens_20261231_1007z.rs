//! Integration tests for `id_core::schema_lens` reversible projections,
//! domain-separated hashes, chain/plan composition, and JSON wire round-trips.
//!
//! Refs #30150.

use id_core::schema_lens::{
    PlanWireError, RenameChain, RenameChainError, RenameError, RenameLens, SchemaPlan,
    SchemaPlanError, SchemaStep, SchemaStepError, WrapError, WrapLens,
};
use serde_json::json;

#[test]
fn rename_lens_validates_declarations_hashes_and_round_trips() {
    assert_eq!(RenameLens::new("", "b"), Err(RenameError::InvalidField));
    assert_eq!(
        RenameLens::new("a", "b\x07"),
        Err(RenameError::InvalidField)
    );
    assert_eq!(
        RenameLens::new("same", "same"),
        Err(RenameError::IdenticalFields)
    );

    let forward = RenameLens::new("title", "headline");
    let swapped = RenameLens::new("headline", "title");
    assert!(forward.is_ok());
    assert!(swapped.is_ok());

    if let (Ok(forward), Ok(swapped)) = (forward, swapped) {
        assert_eq!(forward.old_field(), "title");
        assert_eq!(forward.new_field(), "headline");
        // Ordered declaration hash differs when old/new are swapped.
        assert_ne!(forward.lens_hash(), swapped.lens_hash());

        let original = json!({"title": "Hello", "count": 3});
        let projected = forward.project(&original);
        assert_eq!(projected, Ok(json!({"headline": "Hello", "count": 3})));

        if let Ok(projected) = projected {
            assert_eq!(forward.reverse(&projected), Ok(original));
        }

        // Refusals: non-object, missing source, and destination collision.
        assert_eq!(
            forward.project(&json!([1, 2])),
            Err(RenameError::NotAnObject)
        );
        assert_eq!(
            forward.project(&json!({"other": 1})),
            Err(RenameError::MissingSource)
        );
        assert_eq!(
            forward.project(&json!({"title": "a", "headline": "b"})),
            Err(RenameError::DestinationExists)
        );
    }
}

#[test]
fn wrap_lens_domain_separates_hash_and_rejects_extra_wrapper_fields() {
    assert_eq!(WrapLens::new("x", "x"), Err(WrapError::InvalidDeclaration));
    assert_eq!(WrapLens::new("", "box"), Err(WrapError::InvalidDeclaration));

    let wrap = WrapLens::new("body", "envelope");
    let rename = RenameLens::new("body", "envelope");
    assert!(wrap.is_ok());
    assert!(rename.is_ok());

    if let (Ok(wrap), Ok(rename)) = (wrap, rename) {
        assert_eq!(wrap.field(), "body");
        assert_eq!(wrap.wrapper(), "envelope");
        // Wrap and Rename with identical names must have distinct hashes.
        assert_ne!(wrap.lens_hash(), rename.lens_hash());

        let input = json!({"body": "payload", "id": 7});
        let wrapped = wrap.project(&input);
        assert_eq!(
            wrapped,
            Ok(json!({"envelope": {"body": "payload"}, "id": 7}))
        );

        if let Ok(wrapped) = wrapped {
            assert_eq!(wrap.reverse(&wrapped), Ok(input));
        }

        // Extra sibling inside wrapper cannot be silently dropped on reverse.
        assert_eq!(
            wrap.reverse(&json!({"envelope": {"body": "payload", "extra": 1}})),
            Err(WrapError::InvalidWrapper)
        );
        assert_eq!(
            wrap.reverse(&json!({"envelope": "not-an-object"})),
            Err(WrapError::InvalidWrapper)
        );
    }
}

#[test]
fn rename_chain_applies_in_order_reverses_and_reports_forward_step_index() {
    assert_eq!(
        RenameChain::new(Vec::new()),
        Err(RenameChainError::InvalidLength)
    );

    let s0 = RenameLens::new("a", "b");
    let s1 = RenameLens::new("b", "c");
    assert!(s0.is_ok());
    assert!(s1.is_ok());

    if let (Ok(s0), Ok(s1)) = (s0, s1) {
        let chain = RenameChain::new(vec![s0, s1]);
        assert!(chain.is_ok());
        if let Ok(chain) = chain {
            assert_eq!(chain.len(), 2);
            assert!(!chain.is_empty());
            assert_eq!(chain.steps().len(), 2);

            let input = json!({"a": 99, "keep": true});
            let projected = chain.project(&input);
            assert_eq!(projected, Ok(json!({"c": 99, "keep": true})));

            if let Ok(projected) = projected {
                assert_eq!(chain.reverse(&projected), Ok(input));
            }

            // Missing source on reverse reports step index 1 (forward order).
            assert_eq!(
                chain.reverse(&json!({"other": 1})),
                Err(RenameChainError::Step {
                    index: 1,
                    reason: RenameError::MissingSource,
                })
            );
        }
    }
}

#[test]
fn schema_plan_wire_json_round_trips_and_rejects_invalid_declarations() {
    assert_eq!(
        SchemaPlan::new(Vec::new()),
        Err(SchemaPlanError::InvalidLength)
    );

    let s0 = RenameLens::new("old_name", "name");
    let s1 = WrapLens::new("name", "meta");
    assert!(s0.is_ok());
    assert!(s1.is_ok());

    if let (Ok(s0), Ok(s1)) = (s0, s1) {
        let step0 = SchemaStep::Rename(s0);
        let step1 = SchemaStep::Wrap(s1);
        assert!(step0.is_rename());
        assert!(!step0.is_wrap());
        assert!(step1.is_wrap());
        assert!(!step1.is_rename());

        let plan = SchemaPlan::new(vec![step0, step1]);
        assert!(plan.is_ok());
        if let Ok(plan) = plan {
            assert_eq!(plan.len(), 2);
            assert!(!plan.is_empty());
            assert_eq!(plan.depth(), 1);

            let wire_bytes = plan.to_json();
            assert!(wire_bytes.is_ok());
            if let Ok(wire_bytes) = wire_bytes {
                let decoded = SchemaPlan::from_json(&wire_bytes);
                assert_eq!(decoded, Ok(plan.clone()));
                if let Ok(decoded) = decoded {
                    assert_eq!(decoded.plan_hash(), plan.plan_hash());

                    let doc = json!({"old_name": "alpha", "version": 1});
                    let projected = decoded.project(&doc);
                    assert_eq!(
                        projected,
                        Ok(json!({"meta": {"name": "alpha"}, "version": 1}))
                    );
                    if let Ok(projected) = projected {
                        assert_eq!(decoded.reverse(&projected), Ok(doc));
                    }
                }
            }
        }
    }

    // Wire error paths: unsupported format, empty steps, unknown field, invalid step.
    assert_eq!(
        SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v99","steps":[]}"#),
        Err(PlanWireError::UnsupportedFormat)
    );
    assert_eq!(
        SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[]}"#),
        Err(PlanWireError::InvalidLength)
    );
    assert_eq!(
        SchemaPlan::from_json(br#"{"format":"id.schema-lens.plan.v1","steps":[],"extra":1}"#),
        Err(PlanWireError::InvalidJson)
    );
    assert_eq!(
        SchemaPlan::from_json(
            br#"{"format":"id.schema-lens.plan.v1","steps":[{"op":"rename","from":"x","to":"x"}]}"#
        ),
        Err(PlanWireError::InvalidStep {
            index: 0,
            reason: SchemaStepError::Rename(RenameError::IdenticalFields),
        })
    );
}
