//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (`## 5. Admission locks`):
//! canonical Section 5.1 TOML-to-JSON expression equivalence (and JSON rejection by
//! `parse_lock_doc`), case-insensitive 64-hex `key` (`agent` and `keys`) and `member`
//! evaluation, `any-of` fallback over missing or hop-exceeded indirect references, and
//! `validate_references` self-replacement vs self-loop refusal.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, NoLocks, Verb, evaluate, parse_lock_doc,
    validate_references,
};

#[test]
fn section5_canonical_toml_serializes_to_exact_json_and_rejects_raw_json_input() {
    let toml_doc =
        "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let parsed = parse_lock_doc(toml_doc);
    assert!(parsed.is_ok());

    let expected_json = r#"{"all-of":[{"role":"member"},{"not":{"tag":"muted"}}]}"#;
    if let Ok(locks) = parsed {
        assert_eq!(locks.len(), 1);
        let speak = locks.get(&Verb::Speak);
        assert!(speak.is_some());
        if let Some(expr) = speak {
            let encoded = serde_json::to_string(expr);
            assert_eq!(encoded.ok().as_deref(), Some(expected_json));

            let decoded = serde_json::from_str::<LockExpr>(expected_json);
            assert_eq!(decoded.ok().as_ref(), Some(expr));
        }
    }

    // Section 5.1: JSON is the serialized expression shape, not a second input format.
    let json_as_doc = parse_lock_doc(expected_json);
    assert!(matches!(json_as_doc, Err(LockError::Parse(_))));
    if let Err(err) = json_as_doc {
        assert_eq!(err.code(), "lock.parse");
    }
}

#[test]
fn key_and_member_atoms_match_agent_account_keys_and_members_case_insensitively() {
    let agent = [0xab; 32];
    let alt_key = [0xcd; 32];
    let writer_set = [0xef; 32];

    let facts = AdmissionFacts {
        agent,
        keys: BTreeSet::from([alt_key]),
        members: BTreeSet::from([writer_set]),
        ..AdmissionFacts::default()
    };

    let agent_upper = LockExpr::Key("AB".repeat(32));
    let alt_mixed = LockExpr::Key("Cd".repeat(32));
    let other_key = LockExpr::Key("01".repeat(32));
    let member_upper = LockExpr::Member("EF".repeat(32));
    let unknown_member = LockExpr::Member("99".repeat(32));

    assert!(evaluate(&agent_upper, &facts, &NoLocks).admitted);
    assert!(evaluate(&alt_mixed, &facts, &NoLocks).admitted);
    assert!(!evaluate(&other_key, &facts, &NoLocks).admitted);
    assert!(evaluate(&member_upper, &facts, &NoLocks).admitted);
    assert!(!evaluate(&unknown_member, &facts, &NoLocks).admitted);
}

#[test]
fn any_of_still_passes_when_earlier_indirect_branch_is_missing_or_exceeds_hops() {
    let mut resolver = BTreeMap::new();
    for idx in 0..5_u8 {
        let from = LockRef {
            domain: format!("room:hop{idx}"),
            verb: Verb::Enter,
        };
        let to = LockRef {
            domain: format!("room:hop{}", idx + 1),
            verb: Verb::Enter,
        };
        resolver.insert(from, LockExpr::Lock(to));
    }
    resolver.insert(
        LockRef {
            domain: "room:hop5".to_owned(),
            verb: Verb::Enter,
        },
        LockExpr::Const(true),
    );

    let facts = AdmissionFacts {
        roles: BTreeSet::from(["member".to_owned()]),
        ..AdmissionFacts::default()
    };

    let missing_ref = LockExpr::Lock(LockRef {
        domain: "room:does_not_exist".to_owned(),
        verb: Verb::Enter,
    });
    let deep_ref = LockExpr::Lock(LockRef {
        domain: "room:hop0".to_owned(),
        verb: Verb::Enter,
    });
    let fallback_role = LockExpr::Role("member".to_owned());

    assert!(!evaluate(&missing_ref, &facts, &resolver).admitted);
    assert!(!evaluate(&deep_ref, &facts, &resolver).admitted);

    let combined = LockExpr::AnyOf(vec![missing_ref, deep_ref, fallback_role.clone()]);
    let decision = evaluate(&combined, &facts, &resolver);
    assert!(decision.admitted);
    assert_eq!(decision.deciding, Some(fallback_role));
}

#[test]
fn validate_references_allows_replacing_stale_cycle_and_refuses_self_loop() {
    let target = LockRef {
        domain: "room:stage".to_owned(),
        verb: Verb::Speak,
    };
    let peer = LockRef {
        domain: "room:lobby".to_owned(),
        verb: Verb::Speak,
    };

    // Existing resolver has a stale cycle target -> peer -> target; saving an acyclic
    // lock at `target` replaces its old entry and is accepted.
    let mut resolver = BTreeMap::new();
    resolver.insert(target.clone(), LockExpr::Lock(peer.clone()));
    resolver.insert(peer, LockExpr::Lock(target.clone()));

    let replacement = LockExpr::Role("speaker".to_owned());
    assert!(validate_references(&target, &replacement, &resolver).is_ok());

    let self_loop = LockExpr::Lock(target.clone());
    let err = validate_references(&target, &self_loop, &resolver);
    assert_eq!(err, Err(LockError::Cycle(target)));
    if let Err(cycle_err) = err {
        assert_eq!(cycle_err.code(), "lock.cycle");
    }
}
