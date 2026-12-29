//! Contract tests for `WANTS_PROTOCOL.md` Section 5.1 & 5.2:
//! - `parse_lock_doc` TOML `[lock.<verb>]` parsing and serialized JSON
//!   kebab-case expression shape equivalence (and rejection of JSON input).
//! - Unknown top-level TOML tables rejected with `lock.parse`
//!   (`#[serde(deny_unknown_fields)]`), unknown verbs rejected with
//!   `lock.unknown_verb`, and `MAX_LOCK_DOC_BYTES` (16384) enforced before
//!   parsing with `lock.too_large`.
//! - Empty `all-of` passes and empty `any-of` fails, both with `deciding == None`.

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, MAX_LOCK_DOC_BYTES, NoLocks, Verb, evaluate,
    parse_lock_doc,
};

#[test]
fn parse_lock_doc_toml_matches_documented_json_expression_shape_and_rejects_json_input() {
    let toml_doc = r#"
[lock.speak]
all-of = [{ role = "member" }, { not = { tag = "muted" } }]
"#;
    let parsed = parse_lock_doc(toml_doc);
    assert!(parsed.is_ok());

    if let Ok(locks) = parsed {
        assert_eq!(locks.len(), 1);
        let speak = locks.get(&Verb::Speak);
        assert!(speak.is_some());
        if let Some(expr) = speak {
            let encoded = serde_json::to_string(expr);
            assert_eq!(
                encoded.ok().as_deref(),
                Some(r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#)
            );
        }
    }

    // JSON encoding is not a second input format for parse_lock_doc.
    let json_input = r#"{"lock":{"speak":{"all-of":[{"role":"member"}]}}}"#;
    let err = parse_lock_doc(json_input);
    assert!(matches!(err, Err(LockError::Parse(_))));
    if let Err(e) = err {
        assert_eq!(e.code(), "lock.parse");
    }
}

#[test]
fn parse_lock_doc_rejects_unknown_top_level_tables_unknown_verbs_and_oversized_docs() {
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    let unknown_table = r#"
[lock.enter]
const = true

[extra]
flag = true
"#;
    let err_table = parse_lock_doc(unknown_table);
    assert!(matches!(err_table, Err(LockError::Parse(_))));
    if let Err(e) = err_table {
        assert_eq!(e.code(), "lock.parse");
    }

    let unknown_verb = r#"
[lock.teleport]
const = true
"#;
    let err_verb = parse_lock_doc(unknown_verb);
    assert_eq!(err_verb, Err(LockError::UnknownVerb(String::from("teleport"))));
    if let Err(e) = err_verb {
        assert_eq!(e.code(), "lock.unknown_verb");
    }

    let base = "[lock.enter]\nconst = true\n";
    let pad_exact = " ".repeat(MAX_LOCK_DOC_BYTES - base.len());
    let exact_doc = format!("{base}{pad_exact}");
    assert_eq!(exact_doc.len(), MAX_LOCK_DOC_BYTES);
    assert!(parse_lock_doc(&exact_doc).is_ok());

    let over_doc = format!("{exact_doc} ");
    assert_eq!(over_doc.len(), MAX_LOCK_DOC_BYTES + 1);
    let err_large = parse_lock_doc(&over_doc);
    assert_eq!(err_large, Err(LockError::TooLarge));
    if let Err(e) = err_large {
        assert_eq!(e.code(), "lock.too_large");
    }
}

#[test]
fn empty_all_of_passes_and_empty_any_of_fails_with_none_deciding() {
    let facts = AdmissionFacts::default();

    let empty_all = LockExpr::AllOf(Vec::new());
    let all_decision = evaluate(&empty_all, &facts, &NoLocks);
    assert!(all_decision.admitted);
    assert_eq!(all_decision.deciding, None);

    let empty_any = LockExpr::AnyOf(Vec::new());
    let any_decision = evaluate(&empty_any, &facts, &NoLocks);
    assert!(!any_decision.admitted);
    assert_eq!(any_decision.deciding, None);

    let not_empty_all = LockExpr::Not(Box::new(empty_all));
    let not_all_decision = evaluate(&not_empty_all, &facts, &NoLocks);
    assert!(!not_all_decision.admitted);
    assert_eq!(not_all_decision.deciding, None);

    let not_empty_any = LockExpr::Not(Box::new(empty_any));
    let not_any_decision = evaluate(&not_empty_any, &facts, &NoLocks);
    assert!(not_any_decision.admitted);
    assert_eq!(not_any_decision.deciding, None);
}
