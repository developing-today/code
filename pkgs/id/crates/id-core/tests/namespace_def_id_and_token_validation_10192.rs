#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::namespace_definition::{MAX_TOKEN_LEN, NamespaceError, NamespaceId, Token};

#[test]
fn namespace_id_enforces_alpha_start_alnum_hyphen_and_max_len() {
    assert_eq!(MAX_TOKEN_LEN, 63);
    let max_name = format!("A{}", "b".repeat(MAX_TOKEN_LEN - 1));
    let id = NamespaceId::new(max_name.clone()).unwrap();
    assert_eq!(id.as_str(), max_name);
    assert_eq!(id.to_string(), max_name);
    assert!(NamespaceId::new("Docs-123").is_ok());

    for bad in [
        "",
        "1abc",
        "-abc",
        "a_b",
        "a.b",
        &"a".repeat(MAX_TOKEN_LEN + 1),
    ] {
        let err = NamespaceId::new(bad).unwrap_err();
        assert_eq!(
            err,
            NamespaceError::Invalid {
                field: "namespace",
                problem: "is not a letter followed by letters, digits or hyphens",
            },
            "expected rejection for {bad:?}"
        );
    }
}

#[test]
fn token_enforces_lowercase_or_digit_start_and_preserves_field_name() {
    let ok = Token::new("handler", "0core_v1.2-beta").unwrap();
    assert_eq!(ok.as_str(), "0core_v1.2-beta");
    assert_eq!(ok.to_string(), "0core_v1.2-beta");
    assert!(Token::new("encoding", "a".repeat(MAX_TOKEN_LEN)).is_ok());

    for bad in [
        "",
        "Upper",
        "_lead",
        "-lead",
        ".lead",
        "a/b",
        &"x".repeat(MAX_TOKEN_LEN + 1),
    ] {
        let err = Token::new("write", bad).unwrap_err();
        assert_eq!(
            err,
            NamespaceError::Invalid {
                field: "write",
                problem: "is not a lowercase token",
            },
            "expected rejection for {bad:?}"
        );
    }
}
