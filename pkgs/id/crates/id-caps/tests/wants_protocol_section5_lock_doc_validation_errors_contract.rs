//! Contract tests for `WANTS_PROTOCOL.md` §5.1 (`Admission locks` — `parse_lock_doc` authoring
//! validation error variants):
//! - Unknown top-level TOML tables fail with `LockError::Parse` (`#[serde(deny_unknown_fields)]`)
//! - Unknown `[lock.<verb>]` tables fail with `LockError::UnknownVerb`
//! - `key` and `member` accept 64-character case-insensitive hex and fail with `LockError::BadKey`
//!   on wrong length or non-hex digits
//! - Empty or leading/trailing whitespace `role` / `tag` names fail with `LockError::BadName`
//!
//! Refs #2341, #31813.

use id_caps::admission_lock::{LockError, parse_lock_doc};

#[test]
fn parse_lock_doc_rejects_unknown_top_level_table_and_unknown_verb() {
    let unknown_top = "[lock.enter]\nrole = \"member\"\n\n[extra]\nfoo = 1\n";
    assert!(matches!(
        parse_lock_doc(unknown_top),
        Err(LockError::Parse(_))
    ));

    let unknown_verb = "[lock.fly]\nrole = \"member\"\n";
    assert!(matches!(
        parse_lock_doc(unknown_verb),
        Err(LockError::UnknownVerb(ref v)) if v == "fly"
    ));
}

#[test]
fn parse_lock_doc_enforces_64_hex_key_and_member_and_name_hygiene() {
    let mixed_hex = "0123456789abcdefABCDEF01234567890123456789abcdefABCDEF0123456789";
    assert_eq!(mixed_hex.len(), 64);

    let ok_doc = format!(
        "[lock.enter]\nany-of = [{{ key = \"{mixed_hex}\" }}, {{ member = \"{mixed_hex}\" }}]\n"
    );
    assert!(parse_lock_doc(&ok_doc).is_ok());

    for bad_hex in [
        "012345",
        "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
    ] {
        let bad_key = format!("[lock.enter]\nkey = \"{bad_hex}\"\n");
        assert!(matches!(
            parse_lock_doc(&bad_key),
            Err(LockError::BadKey(_))
        ));

        let bad_member = format!("[lock.enter]\nmember = \"{bad_hex}\"\n");
        assert!(matches!(
            parse_lock_doc(&bad_member),
            Err(LockError::BadKey(_))
        ));
    }

    for bad_name in ["", " member", "member "] {
        let bad_role = format!("[lock.speak]\nrole = \"{bad_name}\"\n");
        assert!(matches!(parse_lock_doc(&bad_role), Err(LockError::BadName)));
    }
}
