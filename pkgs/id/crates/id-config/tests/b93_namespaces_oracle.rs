#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::namespaces::{
    BUILTIN_NAMESPACE_REGISTRY, MAX_NAMESPACE_REGISTRY_ID_LEN, Namespaces, RegistryRef,
    ResolvedNamespaces,
};

#[test]
fn registry_ref_parses_builtin_server_and_handle_and_round_trips() {
    assert_eq!(
        RegistryRef::parse(BUILTIN_NAMESPACE_REGISTRY).unwrap(),
        RegistryRef::Builtin
    );
    assert_eq!(RegistryRef::Builtin.to_string(), "builtin");

    let srv = RegistryRef::parse("server:home-01").unwrap();
    assert_eq!(srv, RegistryRef::Server("home-01".to_owned()));
    assert_eq!(srv.to_string(), "server:home-01");

    let hdl = RegistryRef::parse("handle:reg.alpha").unwrap();
    assert_eq!(hdl, RegistryRef::Handle("reg.alpha".to_owned()));
    assert_eq!(hdl.to_string(), "handle:reg.alpha");
}

#[test]
fn registry_ref_rejects_unknown_prefix_empty_whitespace_and_oversized_ids() {
    assert!(RegistryRef::parse("").is_err());
    assert!(RegistryRef::parse("server:").is_err());
    assert!(RegistryRef::parse("unknown:abc").is_err());
    assert!(RegistryRef::parse("server:has space").is_err());

    let too_long = format!("handle:{}", "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1));
    assert!(RegistryRef::parse(&too_long).is_err());

    let exact_max = format!("handle:{}", "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN));
    assert!(RegistryRef::parse(&exact_max).is_ok());
}

#[test]
fn namespaces_default_and_explicit_resolution() {
    let default_ns = Namespaces::default();
    assert!(default_ns.validate().is_ok());
    let resolved = default_ns.resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedNamespaces::default());
    assert_eq!(resolved.registry_ref().unwrap(), RegistryRef::Builtin);

    let custom = Namespaces {
        registry: Some("server:node-9".to_owned()),
    };
    assert!(custom.validate().is_ok());
    assert!(!custom.resolved().is_default());
    assert_eq!(
        custom.resolved().registry_ref().unwrap(),
        RegistryRef::Server("node-9".to_owned())
    );
}
