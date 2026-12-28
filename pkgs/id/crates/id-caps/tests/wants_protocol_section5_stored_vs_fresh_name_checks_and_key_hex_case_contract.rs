//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (`Admission locks`):
//! fresh vs. stored name validation (`validate_lock` vs. `validate_stored_lock`),
//! case-insensitive 64-hex `decode_key_hex` and `key`/`member` evaluation, and
//! case-sensitive `scope_by_name` resolution across all 7 presented scopes.

use std::collections::BTreeSet;

use id_caps::admission_lock::{
    AdmissionFacts, LockError, LockExpr, LockRef, MAX_NAME_BYTES, NoLocks, Verb, decode_key_hex,
    evaluate, scope_by_name, validate_lock, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn validate_lock_vs_validate_stored_lock_name_rules() {
    assert_eq!(MAX_NAME_BYTES, 64);

    let max_len_name = "a".repeat(MAX_NAME_BYTES);
    let over_len_name = "a".repeat(MAX_NAME_BYTES + 1);

    // Clean max-length names pass both fresh and stored validation.
    assert!(validate_lock(&LockExpr::Role(max_len_name.clone())).is_ok());
    assert!(validate_stored_lock(&LockExpr::Role(max_len_name)).is_ok());

    // Empty and over-length names fail both fresh and stored validation with lock.bad_name.
    for bad in [String::new(), over_len_name] {
        let fresh = validate_lock(&LockExpr::Tag(bad.clone()));
        assert_eq!(fresh, Err(LockError::BadName));
        if let Err(err) = fresh {
            assert_eq!(err.code(), "lock.bad_name");
        }
        assert_eq!(
            validate_stored_lock(&LockExpr::Tag(bad)),
            Err(LockError::BadName)
        );
    }

    // Legacy names with surrounding whitespace or control characters are rejected on new saves
    // (`validate_lock`) across Role, Tag, and Lock domain, but accepted by `validate_stored_lock`.
    let legacy_names = [
        String::from(" padded"),
        String::from("padded "),
        String::from("ctrl\x07char"),
        String::from("line\nbreak"),
    ];
    for legacy in legacy_names {
        let role_expr = LockExpr::Role(legacy.clone());
        let tag_expr = LockExpr::Tag(legacy.clone());
        let lock_expr = LockExpr::Lock(LockRef {
            domain: legacy,
            verb: Verb::Enter,
        });

        assert_eq!(validate_lock(&role_expr), Err(LockError::BadName));
        assert_eq!(validate_lock(&tag_expr), Err(LockError::BadName));
        assert_eq!(validate_lock(&lock_expr), Err(LockError::BadName));

        assert!(validate_stored_lock(&role_expr).is_ok());
        assert!(validate_stored_lock(&tag_expr).is_ok());
        assert!(validate_stored_lock(&lock_expr).is_ok());
    }

    // Stored validation still enforces non-name invariants (bad key, unknown scope, negated scope).
    assert_eq!(
        validate_stored_lock(&LockExpr::Key(String::from("not-64-hex"))),
        Err(LockError::BadKey(String::from("not-64-hex")))
    );
    assert_eq!(
        validate_stored_lock(&LockExpr::Scope(String::from("admin"))),
        Err(LockError::UnknownScope(String::from("admin")))
    );
    assert_eq!(
        validate_stored_lock(&LockExpr::Not(Box::new(LockExpr::Scope(String::from(
            "join"
        ))))),
        Err(LockError::NegatedPresentedFact)
    );
}

#[test]
fn decode_key_hex_and_key_member_eval_are_case_insensitive_and_strict_on_length() {
    let lower = "ab".repeat(32);
    let upper = "AB".repeat(32);
    let mixed = "aB".repeat(32);
    let expected = [0xabu8; 32];

    assert_eq!(decode_key_hex(&lower), Some(expected));
    assert_eq!(decode_key_hex(&upper), Some(expected));
    assert_eq!(decode_key_hex(&mixed), Some(expected));

    // Reject 63-char, 65-char, non-hex, and padded strings.
    let invalid_cases = [
        "a".repeat(63),
        "a".repeat(65),
        format!("{}g", "a".repeat(63)),
        format!(" {} ", "a".repeat(62)),
    ];
    for bad in invalid_cases {
        assert_eq!(decode_key_hex(&bad), None);
        let res = validate_lock(&LockExpr::Key(bad.clone()));
        assert_eq!(res, Err(LockError::BadKey(bad.clone())));
        if let Err(err) = res {
            assert_eq!(err.code(), "lock.bad_key");
        }
        assert_eq!(
            validate_lock(&LockExpr::Member(bad.clone())),
            Err(LockError::BadKey(bad))
        );
    }

    // Evaluation matches `facts.agent` or `facts.keys` for `Key`, and `facts.members` for `Member`.
    let account_key = [0xcdu8; 32];
    let member_id = [0xefu8; 32];
    let facts = AdmissionFacts {
        agent: expected,
        keys: [account_key].into_iter().collect::<BTreeSet<_>>(),
        members: [member_id].into_iter().collect::<BTreeSet<_>>(),
        ..AdmissionFacts::default()
    };

    assert!(evaluate(&LockExpr::Key(upper), &facts, &NoLocks).admitted);
    assert!(evaluate(&LockExpr::Key("Cd".repeat(32)), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Key("ef".repeat(32)), &facts, &NoLocks).admitted);

    assert!(evaluate(&LockExpr::Member("EF".repeat(32)), &facts, &NoLocks).admitted);
    assert!(!evaluate(&LockExpr::Member(lower), &facts, &NoLocks).admitted);
}

#[test]
fn scope_by_name_matches_all_seven_lowercase_scopes_and_rejects_others() {
    let expected = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, scope) in expected {
        assert_eq!(scope_by_name(name), Some(scope));
        assert!(validate_lock(&LockExpr::Scope(String::from(name))).is_ok());
    }

    for invalid in ["JOIN", "Chat", "admin", ""] {
        assert_eq!(scope_by_name(invalid), None);
        let res = validate_lock(&LockExpr::Scope(String::from(invalid)));
        assert_eq!(res, Err(LockError::UnknownScope(String::from(invalid))));
        if let Err(err) = res {
            assert_eq!(err.code(), "lock.unknown_scope");
        }
    }
}
