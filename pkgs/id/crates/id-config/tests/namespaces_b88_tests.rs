#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::namespaces::{
    BUILTIN_NAMESPACE_REGISTRY, MAX_NAMESPACE_REGISTRY_ID_LEN, Namespaces, RegistryRef,
    ResolvedNamespaces,
};

#[test]
fn default_namespaces_resolves_to_builtin_registry() {
    let ns = Namespaces::default();
    assert!(ns.validate().is_ok());
    let resolved = ns.resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedNamespaces::default());
    assert_eq!(resolved.registry, BUILTIN_NAMESPACE_REGISTRY);
    assert_eq!(resolved.registry_ref().unwrap(), RegistryRef::Builtin);
}

#[test]
fn registry_ref_parse_and_display_round_trip_variants() {
    let builtin = RegistryRef::parse("builtin").unwrap();
    assert_eq!(builtin, RegistryRef::Builtin);
    assert_eq!(builtin.to_string(), "builtin");

    let server = RegistryRef::parse("server:alpha-01").unwrap();
    assert_eq!(server, RegistryRef::Server("alpha-01".to_owned()));
    assert_eq!(server.to_string(), "server:alpha-01");

    let handle = RegistryRef::parse("handle:org/core").unwrap();
    assert_eq!(handle, RegistryRef::Handle("org/core".to_owned()));
    assert_eq!(handle.to_string(), "handle:org/core");
}

#[test]
fn namespaces_validate_rejects_empty_and_overlong_ids() {
    let empty = Namespaces {
        registry: Some(String::new()),
    };
    assert!(empty.validate().is_err());

    let overlong = Namespaces {
        registry: Some(format!(
            "server:{}",
            "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1)
        )),
    };
    assert!(overlong.validate().is_err());
}

#[test]
fn registry_ref_parse_rejects_unknown_prefix_or_empty_target() {
    assert!(RegistryRef::parse("").is_err());
    assert!(RegistryRef::parse("server:").is_err());
    assert!(RegistryRef::parse("handle:").is_err());
}
