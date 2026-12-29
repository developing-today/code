//! Contract tests for `WANTS_PROTOCOL.md` Section 5 ("Admission locks")
//! evaluation facts, case-insensitive 64-hex `key`/`member` matching,
//! `scopes: None` vs `Some(...)` branch evaluation, and `LockExpr`
//! `depth`/`node_count`/`references` with `NoLocks` missing-target fallback.

use std::collections::BTreeSet;

use id_caps::admission_lock::{
    AdmissionFacts, LockExpr, LockRef, NoLocks, Verb, evaluate, scope_by_name, validate_lock,
};

#[test]
fn scope_atom_requires_matching_presented_scope_and_none_fails_branch() {
    let chat_scope_expr = LockExpr::Scope(String::from("chat"));
    assert!(validate_lock(&chat_scope_expr).is_ok());

    let no_scopes = AdmissionFacts::default();
    let d_none = evaluate(&chat_scope_expr, &no_scopes, &NoLocks);
    assert!(!d_none.admitted);
    assert_eq!(d_none.deciding, Some(chat_scope_expr.clone()));

    let join_only = AdmissionFacts {
        scopes: scope_by_name("join"),
        ..AdmissionFacts::default()
    };
    let d_join = evaluate(&chat_scope_expr, &join_only, &NoLocks);
    assert!(!d_join.admitted);
    assert_eq!(d_join.deciding, Some(chat_scope_expr.clone()));

    let with_chat = AdmissionFacts {
        scopes: scope_by_name("chat"),
        ..AdmissionFacts::default()
    };
    let d_chat = evaluate(&chat_scope_expr, &with_chat, &NoLocks);
    assert!(d_chat.admitted);
    assert_eq!(d_chat.deciding, Some(chat_scope_expr));
}

#[test]
fn key_and_member_atoms_match_case_insensitively_across_agent_keys_and_members() {
    let agent_bytes = [0xab; 32];
    let account_key_bytes = [0xcd; 32];
    let member_bytes = [0xef; 32];

    let mut keys = BTreeSet::new();
    keys.insert(account_key_bytes);
    let mut members = BTreeSet::new();
    members.insert(member_bytes);

    let facts = AdmissionFacts {
        agent: agent_bytes,
        keys,
        members,
        ..AdmissionFacts::default()
    };

    let agent_upper = LockExpr::Key("AB".repeat(32));
    let account_lower = LockExpr::Key("cd".repeat(32));
    let unknown_key = LockExpr::Key("01".repeat(32));
    let member_mixed = LockExpr::Member("Ef".repeat(32));
    let unknown_member = LockExpr::Member("02".repeat(32));

    assert!(evaluate(&agent_upper, &facts, &NoLocks).admitted);
    assert!(evaluate(&account_lower, &facts, &NoLocks).admitted);
    assert!(!evaluate(&unknown_key, &facts, &NoLocks).admitted);
    assert!(evaluate(&member_mixed, &facts, &NoLocks).admitted);
    assert!(!evaluate(&unknown_member, &facts, &NoLocks).admitted);
}

#[test]
fn unknown_role_tag_and_missing_lock_ref_fail_as_branch_results_inside_any_of() {
    let missing_ref = LockRef {
        domain: String::from("room:alpha"),
        verb: Verb::Speak,
    };
    let expr = LockExpr::AnyOf(vec![
        LockExpr::Role(String::from("nonexistent-role")),
        LockExpr::Tag(String::from("nonexistent-tag")),
        LockExpr::Lock(missing_ref.clone()),
        LockExpr::Const(true),
    ]);

    assert!(validate_lock(&expr).is_ok());
    assert_eq!(expr.depth(), 2);
    assert_eq!(expr.node_count(), 5);

    let refs = expr.references();
    assert_eq!(refs.len(), 1);
    assert!(refs.contains(&missing_ref));

    let facts = AdmissionFacts::default();
    let d_pass = evaluate(&expr, &facts, &NoLocks);
    assert!(d_pass.admitted);
    assert_eq!(d_pass.deciding, Some(LockExpr::Const(true)));

    let all_fail = LockExpr::AnyOf(vec![
        LockExpr::Role(String::from("nonexistent-role")),
        LockExpr::Lock(missing_ref.clone()),
    ]);
    let d_fail = evaluate(&all_fail, &facts, &NoLocks);
    assert!(!d_fail.admitted);
    assert_eq!(d_fail.deciding, Some(LockExpr::Lock(missing_ref)));
}

#[test]
fn references_collects_nested_lock_targets_in_deterministic_order() {
    let ref_b = LockRef {
        domain: String::from("room:beta"),
        verb: Verb::Use,
    };
    let ref_a = LockRef {
        domain: String::from("parcel:alpha"),
        verb: Verb::Enter,
    };
    let expr = LockExpr::AllOf(vec![
        LockExpr::Lock(ref_b.clone()),
        LockExpr::AnyOf(vec![
            LockExpr::Lock(ref_a.clone()),
            LockExpr::Lock(ref_b.clone()),
        ]),
    ]);

    assert_eq!(expr.depth(), 3);
    assert_eq!(expr.node_count(), 5);

    let collected: Vec<LockRef> = expr.references().into_iter().collect();
    assert_eq!(collected, vec![ref_a, ref_b]);
}
