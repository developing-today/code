//! Contract tests for `WANTS_PROTOCOL.md` Section 5 (Admission locks),
//! pinning `admission_lock` vs `cap_expr` limits, `scope_by_name` lookup,
//! `decode_key_hex` case-insensitivity and length enforcement, and
//! `parse_lock_doc` refusal behavior including unknown top-level tables.

use id_caps::admission_lock::{
    MAX_INDIRECT_HOPS, MAX_LOCK_DEPTH, MAX_LOCK_DOC_BYTES, MAX_LOCK_NODES, MAX_NAME_BYTES,
    decode_key_hex, parse_lock_doc, scope_by_name,
};
use id_caps::cap_expr::{
    CAP_EXPR_SCHEMA_VERSION, MAX_EXPR_DEPTH, MAX_EXPR_NODES, MAX_OPTIONAL_CLAUSES,
};

#[test]
fn admission_lock_and_cap_expr_limits_match_section5_independently() {
    assert_eq!(MAX_LOCK_DEPTH, 12);
    assert_eq!(MAX_LOCK_NODES, 128);
    assert_eq!(MAX_INDIRECT_HOPS, 4);
    assert_eq!(MAX_NAME_BYTES, 64);
    assert_eq!(MAX_LOCK_DOC_BYTES, 16_384);

    assert_eq!(CAP_EXPR_SCHEMA_VERSION, 1);
    assert_eq!(MAX_EXPR_DEPTH, 16);
    assert_eq!(MAX_EXPR_NODES, 256);
    assert_eq!(MAX_OPTIONAL_CLAUSES, 64);

    assert!(MAX_EXPR_DEPTH > MAX_LOCK_DEPTH);
    assert!(MAX_EXPR_NODES > MAX_LOCK_NODES);
}

#[test]
fn scope_by_name_accepts_all_seven_section5_scopes_and_rejects_unknowns() {
    for scope in [
        "join",
        "chat",
        "input",
        "delegate",
        "history",
        "builder",
        "moderator",
    ] {
        assert!(scope_by_name(scope).is_some(), "missing scope: {scope}");
    }
    for unknown in ["", "JOIN", "admin", "read", "write"] {
        assert!(
            scope_by_name(unknown).is_none(),
            "unexpected scope match: {unknown}"
        );
    }
}

#[test]
fn decode_key_hex_is_case_insensitive_and_requires_64_hex_chars() {
    let lower = "ab".repeat(32);
    let upper = "AB".repeat(32);
    let mixed = "aB".repeat(32);

    let d_lower = decode_key_hex(&lower);
    let d_upper = decode_key_hex(&upper);
    let d_mixed = decode_key_hex(&mixed);

    assert!(d_lower.is_some());
    assert_eq!(d_lower, d_upper);
    assert_eq!(d_lower, d_mixed);
    assert_eq!(d_lower, Some([0xab_u8; 32]));

    assert!(decode_key_hex(&"ab".repeat(31)).is_none());
    assert!(decode_key_hex(&"ab".repeat(33)).is_none());
    assert!(decode_key_hex(&format!("{}zz", "ab".repeat(31))).is_none());
}

#[test]
fn parse_lock_doc_accepts_example_and_rejects_unknown_top_level_and_oversize() {
    let sample = r#"
[lock.speak]
all-of = [{ role = "member" }, { not = { tag = "muted" } }]
"#;
    assert!(parse_lock_doc(sample).is_ok());

    let unknown_top = r#"
[extra]
flag = true

[lock.speak]
const = true
"#;
    let err_unknown = parse_lock_doc(unknown_top);
    assert!(err_unknown.is_err());
    if let Err(err) = err_unknown {
        assert_eq!(err.code(), "lock.parse");
    }

    let unknown_verb = r#"
[lock.fly]
const = true
"#;
    let err_verb = parse_lock_doc(unknown_verb);
    assert!(err_verb.is_err());
    if let Err(err) = err_verb {
        assert_eq!(err.code(), "lock.unknown_verb");
    }

    let oversized = " ".repeat(MAX_LOCK_DOC_BYTES + 1);
    let err_size = parse_lock_doc(&oversized);
    assert!(err_size.is_err());
    if let Err(err) = err_size {
        assert_eq!(err.code(), "lock.too_large");
    }
}
