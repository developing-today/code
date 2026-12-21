#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Integration tests for `id_config::namespaces` (Refs #10192).

use id_config::ConfigError;
use id_config::namespaces::{
    BUILTIN_NAMESPACE_REGISTRY, MAX_NAMESPACE_REGISTRY_ID_LEN, Namespaces, RegistryRef,
    ResolvedNamespaces,
};

#[test]
fn registry_ref_parses_builtin_server_and_handle_forms() {
    assert_eq!(
        RegistryRef::parse(BUILTIN_NAMESPACE_REGISTRY).expect("builtin"),
        RegistryRef::Builtin
    );
    let srv = RegistryRef::parse("server:home-01").expect("server ref");
    assert_eq!(srv, RegistryRef::Server("home-01".to_owned()));
    assert_eq!(srv.to_string(), "server:home-01");

    let handle = RegistryRef::parse("handle:atlas-ns").expect("handle ref");
    assert_eq!(handle, RegistryRef::Handle("atlas-ns".to_owned()));
    assert_eq!(handle.to_string(), "handle:atlas-ns");
}

#[test]
fn registry_ref_rejects_empty_oversized_and_unknown_prefixes() {
    assert!(matches!(
        RegistryRef::parse("server:"),
        Err(ConfigError::InvalidNamespaceRegistry(_))
    ));
    assert!(matches!(
        RegistryRef::parse("other:abc"),
        Err(ConfigError::InvalidNamespaceRegistry(_))
    ));
    let too_long = format!("handle:{}", "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1));
    assert!(matches!(
        RegistryRef::parse(&too_long),
        Err(ConfigError::InvalidNamespaceRegistry(_))
    ));
}

#[test]
fn namespaces_default_resolves_to_builtin_and_custom_roundtrips() {
    let default_ns = Namespaces::default();
    default_ns.validate().expect("default validates");
    let resolved = default_ns.resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedNamespaces::default());
    assert_eq!(
        resolved.registry_ref().expect("builtin"),
        RegistryRef::Builtin
    );

    let custom = Namespaces {
        registry: Some("server:eu-west-1".to_owned()),
    };
    custom.validate().expect("custom validates");
    let custom_res = custom.resolved();
    assert!(!custom_res.is_default());
    assert_eq!(
        custom_res.registry_ref().expect("server"),
        RegistryRef::Server("eu-west-1".to_owned())
    );
}
