//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (Admission locks, lines 376–451):
//! verifies all 5 Section 5.1 limit constants, the 5 `Verb` → `WorldScopes` mappings,
//! all 7 `scope_by_name` names, 64-hex case-insensitive `decode_key_hex`, the canonical
//! `[lock.speak]` TOML-to-JSON expression shape, `parse_lock_doc` schema/size refusals,
//! and `validate_lock` vs `validate_stored_lock` legacy name compatibility.
//!
//! Refs #31813

use id_caps::admission_lock::{
    LockError, LockExpr, MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES,
    MAX_NAME_BYTES, Verb, decode_key_hex, parse_lock_doc, scope_by_name, validate_lock,
    validate_stored_lock,
};
use id_caps::world_scopes::WorldScopes;
use serde_json::{Value, json};

#[test]
fn section_5_1_constants_and_verb_scope_table_match_spec() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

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
        assert_eq!(Verb::from_name(name), Some(verb));
        assert_eq!(verb.scope(), scope);
    }
    assert_eq!(Verb::from_name("moderate"), None);
}

#[test]
fn scope_by_name_and_decode_key_hex_match_section_5_1() {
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
    assert_eq!(scope_by_name("admin"), None);

    let lower = "ab".repeat(32);
    let upper = "AB".repeat(32);
    assert_eq!(decode_key_hex(&lower), Some([0xab; 32]));
    assert_eq!(decode_key_hex(&upper), Some([0xab; 32]));
    assert_eq!(decode_key_hex(&"ab".repeat(31)), None);
    assert_eq!(decode_key_hex(&format!("{lower}0")), None);
    assert_eq!(decode_key_hex(&"zz".repeat(32)), None);
}

#[test]
fn canonical_toml_example_serializes_to_documented_json_and_enforces_parse_refusals()
-> Result<(), Box<dyn std::error::Error>> {
    let toml_doc =
        "[lock.speak]\nall-of = [{ role = \"member\" }, { not = { tag = \"muted\" } }]\n";
    let locks = parse_lock_doc(toml_doc)?;
    let speak = locks.get(&Verb::Speak);
    assert!(speak.is_some());

    if let Some(expr) = speak {
        let encoded: Value = serde_json::to_value(expr)?;
        assert_eq!(
            encoded,
            json!({"all-of": [{"role": "member"}, {"not": {"tag": "muted"}}]})
        );
    }

    // Unknown top-level table rejected with lock.parse
    let unknown_top = "[other]\nfoo = 1\n";
    match parse_lock_doc(unknown_top) {
        Err(err) => assert_eq!(err.code(), "lock.parse"),
        Ok(_) => assert_eq!("ok", "lock.parse"),
    }

    // Unknown verb rejected with lock.unknown_verb
    let unknown_verb = "[lock.fly]\nconst = true\n";
    match parse_lock_doc(unknown_verb) {
        Err(err) => assert_eq!(err.code(), "lock.unknown_verb"),
        Ok(_) => assert_eq!("ok", "lock.unknown_verb"),
    }

    // Input exceeding MAX_LOCK_DOC_BYTES rejected with lock.too_large
    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    assert_eq!(parse_lock_doc(&oversized), Err(LockError::TooLarge));
    assert_eq!(LockError::TooLarge.code(), "lock.too_large");

    Ok(())
}

#[test]
fn validate_lock_rejects_whitespace_or_control_chars_while_validate_stored_lock_allows_legacy() {
    let padded_role = LockExpr::Role(String::from(" member "));
    assert_eq!(validate_lock(&padded_role), Err(LockError::BadName));
    assert_eq!(LockError::BadName.code(), "lock.bad_name");
    assert_eq!(validate_stored_lock(&padded_role), Ok(()));

    let ctrl_tag = LockExpr::Tag(String::from("muted\x07"));
    assert_eq!(validate_lock(&ctrl_tag), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&ctrl_tag), Ok(()));

    let too_long = LockExpr::Role("r".repeat(MAX_NAME_BYTES + 1));
    assert_eq!(validate_lock(&too_long), Err(LockError::BadName));
    assert_eq!(validate_stored_lock(&too_long), Err(LockError::BadName));
}
