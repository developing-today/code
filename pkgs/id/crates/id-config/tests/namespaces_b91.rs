#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::{
    BUILTIN_NAMESPACE_REGISTRY, MAX_NAMESPACE_REGISTRY_ID_LEN, Namespaces, RegistryRef,
    ResolvedNamespaces,
};

#[test]
fn registry_ref_parses_and_formats_all_valid_forms() {
    let builtin = RegistryRef::parse(BUILTIN_NAMESPACE_REGISTRY).expect("builtin");
    assert_eq!(builtin, RegistryRef::Builtin);
    assert_eq!(builtin.to_string(), "builtin");

    let server = RegistryRef::parse("server:atlas-east-1").expect("server ref");
    assert_eq!(server, RegistryRef::Server("atlas-east-1".to_owned()));
    assert_eq!(server.to_string(), "server:atlas-east-1");

    let handle = RegistryRef::parse("handle:org.example.ns").expect("handle ref");
    assert_eq!(handle, RegistryRef::Handle("org.example.ns".to_owned()));
    assert_eq!(handle.to_string(), "handle:org.example.ns");
}

#[test]
fn registry_ref_rejects_invalid_prefixes_empty_and_overlong_ids() {
    for bad in [
        "",
        "unknown:abc",
        "server:",
        "handle:",
        "server:has space",
        "builtin:extra",
    ] {
        assert!(
            RegistryRef::parse(bad).is_err(),
            "expected error for {bad:?}"
        );
    }
    let overlong = format!("server:{}", "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1));
    assert!(RegistryRef::parse(&overlong).is_err());
}

#[test]
fn namespaces_default_and_explicit_resolution() {
    let default_ns = Namespaces::default();
    assert!(default_ns.validate().is_ok());
    let resolved = default_ns.resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedNamespaces::default());
    assert_eq!(
        resolved.registry_ref().expect("valid"),
        RegistryRef::Builtin
    );

    let custom = Namespaces {
        registry: Some("handle:custom-reg".to_owned()),
    };
    assert!(custom.validate().is_ok());
    let resolved_custom = custom.resolved();
    assert!(!resolved_custom.is_default());
    assert_eq!(
        resolved_custom.registry_ref().expect("valid"),
        RegistryRef::Handle("custom-reg".to_owned())
    );
}
