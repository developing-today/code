//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (lines 376-427):
//! all 5 `Verb` -> `WorldScopes` mappings, all 7 `scope_by_name` mappings,
//! `decode_key_hex` 64-hex case-insensitivity, and `validate_lock` vs
//! `validate_stored_lock` backward compatibility for previously persisted names.

use id_caps::admission_lock::{
    LockError, LockExpr, LockRef, MAX_NAME_BYTES, Verb, decode_key_hex, scope_by_name,
    validate_lock, validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;

#[test]
fn section5_verb_table_names_and_required_world_scopes() {
    assert_eq!(Verb::ALL.len(), 5);

    let expected = [
        (Verb::Enter, "enter", WorldScopes::JOIN),
        (Verb::Use, "use", WorldScopes::INPUT),
        (Verb::Speak, "speak", WorldScopes::CHAT),
        (Verb::Build, "build", WorldScopes::BUILDER),
        (Verb::Delegate, "delegate", WorldScopes::DELEGATE),
    ];

    for (verb, name, scope) in expected {
        assert_eq!(verb.name(), name);
        assert_eq!(verb.scope(), scope);
        assert_eq!(Verb::from_name(name), Some(verb));
    }
    assert_eq!(Verb::from_name("moderator"), None);
    assert_eq!(Verb::from_name("ENTER"), None);
}

#[test]
fn section5_all_seven_scope_by_name_mappings() {
    let cases = [
        ("join", WorldScopes::JOIN),
        ("chat", WorldScopes::CHAT),
        ("input", WorldScopes::INPUT),
        ("delegate", WorldScopes::DELEGATE),
        ("history", WorldScopes::HISTORY),
        ("builder", WorldScopes::BUILDER),
        ("moderator", WorldScopes::MODERATOR),
    ];
    for (name, scope) in cases {
        assert_eq!(scope_by_name(name), Some(scope));
    }
    assert_eq!(scope_by_name("JOIN"), None);
    assert_eq!(scope_by_name("admin"), None);
}

#[test]
fn section5_decode_key_hex_requires_64_case_insensitive_hex_chars() {
    let lower = "0123456789abcdef".repeat(4);
    let upper = "0123456789ABCDEF".repeat(4);
    let decoded_lower = decode_key_hex(&lower);
    let decoded_upper = decode_key_hex(&upper);
    assert!(decoded_lower.is_some());
    assert_eq!(decoded_lower, decoded_upper);

    // Wrong lengths or non-hex characters return None.
    assert_eq!(decode_key_hex(&lower[..63]), None);
    assert_eq!(decode_key_hex(&format!("{lower}0")), None);
    assert_eq!(decode_key_hex(&"g".repeat(64)), None);
}

#[test]
fn section5_validate_stored_lock_allows_legacy_whitespace_and_control_chars_within_length() {
    assert_eq!(MAX_NAME_BYTES, 64);

    // New names reject surrounding whitespace and control characters,
    // while stored locks allow them for journal reopen compatibility.
    for legacy_expr in [
        LockExpr::Role(" legacy-role ".to_owned()),
        LockExpr::Tag("tab	separated".to_owned()),
        LockExpr::Lock(LockRef {
            domain: " room:old ".to_owned(),
            verb: Verb::Enter,
        }),
    ] {
        assert_eq!(validate_lock(&legacy_expr), Err(LockError::BadName));
        assert_eq!(validate_stored_lock(&legacy_expr), Ok(()));
    }

    // Both new and stored validation reject empty and over-MAX_NAME_BYTES names.
    let too_long = "x".repeat(MAX_NAME_BYTES + 1);
    for bad_len in [
        LockExpr::Role(String::new()),
        LockExpr::Tag(too_long.clone()),
        LockExpr::Lock(LockRef {
            domain: too_long,
            verb: Verb::Speak,
        }),
    ] {
        assert_eq!(validate_lock(&bad_len), Err(LockError::BadName));
        assert_eq!(validate_stored_lock(&bad_len), Err(LockError::BadName));
    }

    // Exact MAX_NAME_BYTES succeeds for both.
    let exact_64 = "k".repeat(MAX_NAME_BYTES);
    let ok_expr = LockExpr::Role(exact_64);
    assert_eq!(validate_lock(&ok_expr), Ok(()));
    assert_eq!(validate_stored_lock(&ok_expr), Ok(()));
}
