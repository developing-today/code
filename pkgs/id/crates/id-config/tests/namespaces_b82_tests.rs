#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_config::namespaces::{
    BUILTIN_NAMESPACE_REGISTRY, MAX_NAMESPACE_REGISTRY_ID_LEN, Namespaces, RegistryRef,
    ResolvedNamespaces,
};

#[test]
fn default_namespaces_resolve_to_builtin() {
    assert_eq!(BUILTIN_NAMESPACE_REGISTRY, "builtin");
    assert_eq!(MAX_NAMESPACE_REGISTRY_ID_LEN, 255);

    let ns = Namespaces::default();
    ns.validate().unwrap();
    let resolved = ns.resolved();
    assert!(resolved.is_default());
    assert_eq!(resolved, ResolvedNamespaces::default());
    assert_eq!(resolved.registry_ref().unwrap(), RegistryRef::Builtin);
}

#[test]
fn registry_ref_parses_builtin_and_displays() {
    let builtin = RegistryRef::parse(BUILTIN_NAMESPACE_REGISTRY).unwrap();
    assert_eq!(builtin, RegistryRef::Builtin);
    assert_eq!(builtin.to_string(), BUILTIN_NAMESPACE_REGISTRY);
}

#[test]
fn registry_ref_rejects_empty_and_overlong_values() {
    assert!(RegistryRef::parse("").is_err());
    let overlong = "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1);
    assert!(RegistryRef::parse(&overlong).is_err());
}
