//! Contract tests for `WANTS_PROTOCOL.md` §5 (`Admission locks` — name validation for new vs
//! stored locks, `scope_by_name` table, reference validation, and branch evaluation semantics):
//! - Both `validate_lock` and `validate_stored_lock` reject empty names (`LockError::BadName`)
//! - `validate_lock` rejects whitespace-padded and control-character names; `validate_stored_lock`
//!   enforces length-only validation so legacy journal entries reopen
//! - `scope_by_name` maps all 7 documented scope names (`join`, `chat`, `input`, `delegate`,
//!   `history`, `builder`, `moderator`) and rejects unknown names
//! - `validate_references` allows missing targets and rejects self-cycles with `LockError::Cycle`
//! - `evaluate`: empty `all-of` passes, empty `any-of` fails, missing indirect ref and unknown
//!   role/tag evaluate false, and a passing `any-of` branch still admits
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, NoLocks, Verb, evaluate, scope_by_name,
    validate_lock, validate_references, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn validate_lock_vs_stored_lock_name_rules_and_scope_by_name_table() {
    let empty = LockExpr::Role(String::new());
    assert_eq!(validate_lock(&empty), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&empty), Err(LockError::BadName));

    for legacy in [" member", "member ", "bad\nname", "bad\x00name"] {
        let expr = LockExpr::Role(legacy.into());
        assert_eq!(validate_lock(&expr), Err(LockError::BadName));
        assert!(
            validate_stored_lock(&expr).is_ok(),
            "stored lock must accept legacy name {legacy:?} within length limit"
        );
    }

    let scopes = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, expected) in scopes {
        assert_eq!(scope_by_name(name), Some(expected));
    }
    assert_eq!(scope_by_name("owner"), None);
}

#[test]
fn validate_references_and_evaluate_branch_semantics() {
    let at = LockRef {
        domain: "world".into(),
        verb: Verb::Speak,
    };
    let missing_ref = LockExpr::Lock(LockRef {
        domain: "room:lobby".into(),
        verb: Verb::Enter,
    });
    assert!(validate_references(&at, &missing_ref, &NoLocks).is_ok());
    assert!(matches!(
        validate_references(&at, &LockExpr::Lock(at.clone()), &NoLocks),
        Err(LockError::Cycle(ref r)) if r == &at
    ));

    let facts = AdmissionFacts::default();
    assert!(evaluate(&LockExpr::AllOf(vec![]), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::AnyOf(vec![]), &facts, &NoLocks).admitted);
    assert!(!evaluate(&missing_ref, &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Role("missing".into()), &facts, &NoLocks).admitted);
    assert!(
        evaluate(
            &LockExpr::AnyOf(vec![missing_ref, LockExpr::Const(true)]),
            &facts,
            &NoLocks
        )
        .admitted
    );
}
