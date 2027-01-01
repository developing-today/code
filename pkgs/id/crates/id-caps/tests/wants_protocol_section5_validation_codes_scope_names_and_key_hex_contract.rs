//! Contract tests for `WANTS_PROTOCOL.md` §5.1 & §5.2 (`scope_by_name`, `decode_key_hex`, and
//! `validate_lock` refusal codes):
//! - `scope_by_name` recognizes all 7 canonical scopes (`join`, `chat`, `input`, `delegate`,
//!   `history`, `builder`, `moderator`) and rejects unknown or differently cased names
//! - `decode_key_hex` accepts lowercase/uppercase/mixed 64-hex keys and rejects wrong lengths or
//!   non-hex characters
//! - `validate_lock` returns exact stable refusal codes: `lock.bad_name`, `lock.bad_key`,
//!   `lock.unknown_scope`, and `lock.negated_presented_fact` (for `not(scope)` and `not(lock)`)
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{
    LockExpr, LockRef, Verb, decode_key_hex, scope_by_name, validate_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn scope_by_name_and_decode_key_hex_match_section5_vocabulary() {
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
    }
    for unknown in ["", "JOIN", "admin", "guest", "all"] {
        assert_eq!(scope_by_name(unknown), None);
    }

    assert_eq!(decode_key_hex(&"0a".repeat(32)), Some([0x0A; 32]));
    assert_eq!(decode_key_hex(&"Fa".repeat(32)), Some([0xFA; 32]));
    assert_eq!(decode_key_hex(&"a".repeat(63)), None);
    assert_eq!(decode_key_hex(&"a".repeat(65)), None);
    assert_eq!(decode_key_hex(&format!("{}z", "a".repeat(63))), None);
}

#[test]
fn validate_lock_emits_canonical_codes_for_bad_atoms_and_negated_presented_facts() {
    let cases = [
        (LockExpr::Role(String::new()), "lock.bad_name"),
        (LockExpr::Tag(" lead".to_owned()), "lock.bad_name"),
        (LockExpr::Tag("ctrl\nchar".to_owned()), "lock.bad_name"),
        (LockExpr::Key("deadbeef".to_owned()), "lock.bad_key"),
        (LockExpr::Member("g".repeat(64)), "lock.bad_key"),
        (LockExpr::Scope("admin".to_owned()), "lock.unknown_scope"),
        (
            LockExpr::Not(Box::new(LockExpr::Scope("chat".to_owned()))),
            "lock.negated_presented_fact",
        ),
        (
            LockExpr::Not(Box::new(LockExpr::Lock(LockRef {
                domain: "lobby".to_owned(),
                verb: Verb::Enter,
            }))),
            "lock.negated_presented_fact",
        ),
    ];

    for (expr, expected_code) in cases {
        let res = validate_lock(&expr);
        assert!(res.is_err(), "expected {expected_code} for {expr:?}");
        if let Err(err) = res {
            assert_eq!(err.code(), expected_code);
        }
    }
}
