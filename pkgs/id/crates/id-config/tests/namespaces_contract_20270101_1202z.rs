//! Integration contract tests for `id_config::namespaces` (#9111, #9116, #10178).
//!
//! Strictly additive verification covering `RegistryRef` parsing, formatting,
//! introspection, `MAX_NAMESPACE_REGISTRY_ID_LEN` boundary enforcement,
//! `Namespaces` validation/resolution, and fail-closed JSON deserialization.

use id_config::{
    BUILTIN_NAMESPACE_REGISTRY, ConfigError, MAX_NAMESPACE_REGISTRY_ID_LEN, Namespaces,
    RegistryRef, ResolvedNamespaces,
};

#[test]
fn registry_ref_round_trips_all_variants_and_introspection() {
    let cases = [
        ("builtin", "builtin", true, None),
        ("server:node-01", "server", false, Some("node-01")),
        (
            "handle:org.example/team",
            "handle",
            false,
            Some("org.example/team"),
        ),
        ("server:a:b:c", "server", false, Some("a:b:c")),
    ];

    for (raw, expected_kind, expected_builtin, expected_id) in cases {
        let parsed = RegistryRef::parse(raw);
        assert!(
            parsed.is_ok(),
            "expected valid ref for {raw:?}, got {parsed:?}"
        );
        if let Ok(r) = parsed {
            assert_eq!(r.kind(), expected_kind);
            assert_eq!(r.is_builtin(), expected_builtin);
            assert_eq!(r.identifier(), expected_id);
            assert_eq!(r.to_string(), raw);
        }
    }
}

#[test]
fn registry_ref_enforces_visible_ascii_and_length_bounds() {
    let exact = format!("server:{}", "x".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN));
    assert!(RegistryRef::parse(&exact).is_ok());

    let overlong = format!("server:{}", "x".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1));
    assert!(matches!(
        RegistryRef::parse(&overlong),
        Err(ConfigError::InvalidNamespaceRegistry(ref s)) if s == &overlong
    ));

    for bad in [
        "",
        "builtin:extra",
        "BUILTIN",
        "server:",
        "handle:",
        "unknown:abc",
        "server:has space",
        "handle:has\ntab",
        "server:lead\x7fdel",
        "handle:non-ascii-\u{00e9}",
    ] {
        assert!(
            matches!(
                RegistryRef::parse(bad),
                Err(ConfigError::InvalidNamespaceRegistry(_))
            ),
            "expected InvalidNamespaceRegistry for {bad:?}"
        );
    }
}

#[test]
fn namespaces_default_and_null_registry_resolve_equivalently() {
    let default_ns = Namespaces::default();
    assert!(default_ns.validate().is_ok());
    let resolved = default_ns.resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved.registry, BUILTIN_NAMESPACE_REGISTRY);
    assert_eq!(resolved, ResolvedNamespaces::default());
    assert!(matches!(resolved.registry_ref(), Ok(RegistryRef::Builtin)));

    let from_empty = serde_json::from_str::<Namespaces>("{}");
    let from_null = serde_json::from_str::<Namespaces>(r#"{"registry": null}"#);
    assert_eq!(from_empty.ok(), Some(Namespaces::default()));
    assert_eq!(from_null.ok(), Some(Namespaces::default()));
}

#[test]
fn namespaces_serde_fails_closed_on_unknown_fields() {
    let bad_written = serde_json::from_str::<Namespaces>(r#"{"registry":"builtin","extra":true}"#);
    assert!(bad_written.is_err());

    let bad_resolved =
        serde_json::from_str::<ResolvedNamespaces>(r#"{"registry":"builtin","extra":1}"#);
    assert!(bad_resolved.is_err());
}

#[test]
fn namespaces_validation_rejects_bad_registry_and_round_trips_custom() {
    let bad = Namespaces {
        registry: Some("server:".to_owned()),
    };
    assert!(matches!(
        bad.validate(),
        Err(ConfigError::InvalidNamespaceRegistry(_))
    ));

    let valid = Namespaces {
        registry: Some("handle:prod-eu".to_owned()),
    };
    assert!(valid.validate().is_ok());
    let resolved = valid.resolved();
    assert!(!resolved.is_default());
    assert!(matches!(
        resolved.registry_ref(),
        Ok(RegistryRef::Handle(ref h)) if h == "prod-eu"
    ));

    let json = serde_json::to_string(&resolved).ok();
    assert!(json.is_some());
    if let Some(text) = json {
        assert_eq!(
            serde_json::from_str::<ResolvedNamespaces>(&text).ok(),
            Some(resolved)
        );
    }
}
