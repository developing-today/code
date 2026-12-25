use fleet_secrets::{Scope, SecretError, SecretValue, validate_name};

#[test]
fn secret_value_redacts_debug_and_exposes_exact_payload() {
    let secret = SecretValue::from_resolved("super-secret-token-value".to_string());
    assert_eq!(secret.expose(), "super-secret-token-value");
    let dbg = format!("{secret:?}");
    assert_eq!(dbg, "SecretValue(***)");
    assert!(!dbg.contains("super-secret"));
}

#[test]
fn validate_name_rejects_path_separators_dots_and_controls() {
    assert!(validate_name("cloudflare.api-token").is_ok());
    assert!(validate_name("atlas_ro").is_ok());
    for bad in ["", ".", "..", "a/b", "a?b", "a#b", "a%2fb", "a b", "a\nb"] {
        let err = validate_name(bad).expect_err("invalid secret name must be rejected");
        assert!(matches!(err, SecretError::InvalidName(_)));
    }
}

#[test]
fn scope_prefix_rules_and_constants() {
    assert_eq!(Scope::SEPARATOR, '.');
    assert_eq!(Scope::PREFIX_ENV, "FLEET_SECRETS_PREFIX");
    let _none = Scope::none();
    assert!(Scope::prefixed("prod").is_ok());
    assert!(Scope::prefixed("prod.").is_err());
    assert!(Scope::prefixed("").is_err());
    assert!(Scope::prefixed("bad/prefix").is_err());
}
