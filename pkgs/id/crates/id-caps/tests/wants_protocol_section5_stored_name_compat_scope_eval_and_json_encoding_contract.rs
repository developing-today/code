//! Contract tests pinning `WANTS_PROTOCOL.md` Section 5 (`Admission locks`):
//! - `validate_lock` vs `validate_stored_lock` compatibility on legacy names with surrounding
//!   whitespace or control characters vs length bounds (`1..=MAX_NAME_BYTES`)
//! - All 7 `scope_by_name` names, 5 `Verb` scope mappings, `facts.scopes` evaluation (`None` vs
//!   `Some`), and nested `not(scope)` / `not(lock)` refusal (`lock.negated_presented_fact`)
//! - Equivalent JSON encoding of `LockExpr` vs TOML-only `parse_lock_doc` (`lock.parse`)
//! - Exact `MAX_LOCK_DEPTH` (12), `MAX_LOCK_NODES` (128), and `LockExpr::references()` extraction

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_LOCK_DEPTH, MAX_LOCK_NODES, MAX_NAME_BYTES,
    NoLocks, Verb, evaluate, parse_lock_doc, scope_by_name, validate_lock, validate_stored_lock,
};
use serde_json::json;

#[test]
fn validate_lock_vs_validate_stored_lock_preserves_legacy_names_within_length_bounds() {
    let legacy_names = [" member ", "leading", "role\t1", "tag\n2"];
    for name in [legacy_names[0], legacy_names[2], legacy_names[3]] {
        for expr in [
            LockExpr::Role(name.to_owned()),
            LockExpr::Tag(name.to_owned()),
            LockExpr::Lock(LockRef {
                domain: name.to_owned(),
                verb: Verb::Enter,
            }),
        ] {
            let err = validate_lock(&expr).expect_err("new lock must reject whitespace/control");
            assert_eq!(err, LockError::BadName);
            assert_eq!(err.code(), "lock.bad_name");
            assert!(
                validate_stored_lock(&expr).is_ok(),
                "stored lock must accept legacy name within length bounds: {name:?}"
            );
        }
    }

    let max_name = "a".repeat(MAX_NAME_BYTES);
    let over_name = "a".repeat(MAX_NAME_BYTES + 1);
    assert!(validate_lock(&LockExpr::Role(max_name.clone())).is_ok());
    assert!(validate_stored_lock(&LockExpr::Role(max_name)).is_ok());

    for invalid in ["", over_name.as_str()] {
        let expr = LockExpr::Role(invalid.to_owned());
        assert_eq!(validate_lock(&expr), Err(LockError::BadName));
        assert_eq!(validate_stored_lock(&expr), Err(LockError::BadName));
    }
}

#[test]
fn verb_scopes_scope_evaluation_and_nested_negated_presented_fact_refusals() {
    let verb_pairs = [
        (Verb::Enter, "enter", "join"),
        (Verb::Use, "use", "input"),
        (Verb::Speak, "speak", "chat"),
        (Verb::Build, "build", "builder"),
        (Verb::Delegate, "delegate", "delegate"),
    ];
    assert_eq!(Verb::ALL.len(), verb_pairs.len());
    for (verb, verb_name, scope_name) in verb_pairs {
        assert_eq!(verb.name(), verb_name);
        assert_eq!(Verb::from_name(verb_name), Some(verb));
        let expected_scope = scope_by_name(scope_name).expect("known scope");
        assert_eq!(verb.scope(), expected_scope);
    }

    for extra_scope in ["history", "moderator"] {
        assert!(scope_by_name(extra_scope).is_some());
    }
    assert!(scope_by_name("admin").is_none());

    let no_scopes = AdmissionFacts::default();
    assert!(!evaluate(&LockExpr::Scope("join".to_owned()), &no_scopes, &NoLocks).admitted);

    let with_chat = AdmissionFacts {
        scopes: scope_by_name("chat"),
        ..AdmissionFacts::default()
    };
    assert!(evaluate(&LockExpr::Scope("chat".to_owned()), &with_chat, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Scope("builder".to_owned()), &with_chat, &NoLocks).admitted);

    let nested_neg_scope = LockExpr::Not(Box::new(LockExpr::AllOf(vec![LockExpr::Scope(
        "join".to_owned(),
    )])));
    let err_scope = validate_lock(&nested_neg_scope).expect_err("negated scope must fail");
    assert_eq!(err_scope, LockError::NegatedPresentedFact);
    assert_eq!(err_scope.code(), "lock.negated_presented_fact");

    let nested_neg_lock = LockExpr::Not(Box::new(LockExpr::AnyOf(vec![LockExpr::Lock(LockRef {
        domain: "lobby".to_owned(),
        verb: Verb::Enter,
    })])));
    let err_lock = validate_lock(&nested_neg_lock).expect_err("negated lock ref must fail");
    assert_eq!(err_lock, LockError::NegatedPresentedFact);
    assert_eq!(err_lock.code(), "lock.negated_presented_fact");
}

#[test]
fn section5_toml_example_serializes_to_expected_json_and_json_is_rejected_as_doc_input() {
    let toml_doc =
        "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let locks = parse_lock_doc(toml_doc).expect("valid Section 5.1 TOML example");
    let speak_lock = locks.get(&Verb::Speak).expect("speak lock present");

    let encoded = serde_json::to_value(speak_lock).expect("serialize LockExpr to JSON");
    assert_eq!(
        encoded,
        json!({"all-of": [{"role": "member"}, {"not": {"tag": "muted"}}]})
    );

    let json_input = r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#;
    let err = parse_lock_doc(json_input).expect_err("JSON is not a parse_lock_doc input format");
    assert_eq!(err.code(), "lock.parse");
}

#[test]
fn depth_node_count_limits_and_references_extraction_match_section5() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);

    let mut at_depth = LockExpr::Const(true);
    assert_eq!(at_depth.depth(), 1);
    for _ in 1..MAX_LOCK_DEPTH {
        at_depth = LockExpr::Not(Box::new(at_depth));
    }
    assert_eq!(at_depth.depth(), MAX_LOCK_DEPTH);
    assert!(validate_lock(&at_depth).is_ok());

    let too_deep = LockExpr::Not(Box::new(at_depth));
    assert_eq!(too_deep.depth(), MAX_LOCK_DEPTH + 1);
    let deep_err = validate_lock(&too_deep).expect_err("depth 13 must fail");
    assert_eq!(deep_err, LockError::TooDeep);
    assert_eq!(deep_err.code(), "lock.too_deep");

    let at_nodes = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES - 1]);
    assert_eq!(at_nodes.node_count(), MAX_LOCK_NODES);
    assert!(validate_lock(&at_nodes).is_ok());

    let too_many = LockExpr::AllOf(vec![LockExpr::Const(true); MAX_LOCK_NODES]);
    assert_eq!(too_many.node_count(), MAX_LOCK_NODES + 1);
    let nodes_err = validate_lock(&too_many).expect_err("129 nodes must fail");
    assert_eq!(nodes_err, LockError::TooManyNodes);
    assert_eq!(nodes_err.code(), "lock.too_many_nodes");

    let r1 = LockRef {
        domain: "room-a".to_owned(),
        verb: Verb::Enter,
    };
    let r2 = LockRef {
        domain: "room-b".to_owned(),
        verb: Verb::Speak,
    };
    let combined = LockExpr::AnyOf(vec![
        LockExpr::Lock(r1.clone()),
        LockExpr::AllOf(vec![LockExpr::Lock(r2.clone()), LockExpr::Lock(r1.clone())]),
    ]);
    assert_eq!(combined.references(), BTreeSet::from([r1, r2]));
}
