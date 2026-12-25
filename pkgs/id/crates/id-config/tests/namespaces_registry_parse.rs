#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{
    BUILTIN_NAMESPACE_REGISTRY, ConfigError, MAX_NAMESPACE_REGISTRY_ID_LEN, RegistryRef,
};

#[test]
fn registry_ref_parses_and_displays_valid_variants() {
    assert_eq!(BUILTIN_NAMESPACE_REGISTRY, "builtin");
    assert_eq!(MAX_NAMESPACE_REGISTRY_ID_LEN, 255);

    let builtin = RegistryRef::parse("builtin").unwrap();
    assert_eq!(builtin, RegistryRef::Builtin);
    assert_eq!(builtin.to_string(), "builtin");

    let max_id = "x".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN);
    let srv_raw = format!("server:{max_id}");
    let srv = RegistryRef::parse(&srv_raw).unwrap();
    assert_eq!(srv, RegistryRef::Server(max_id.clone()));
    assert_eq!(srv.to_string(), srv_raw);

    let hdl = RegistryRef::parse("handle:org/prod-v1").unwrap();
    assert_eq!(hdl, RegistryRef::Handle("org/prod-v1".to_owned()));
    assert_eq!(hdl.to_string(), "handle:org/prod-v1");
}

#[test]
fn invalid_registry_refs_are_rejected() {
    let too_long = format!("server:{}", "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1));
    for bad in [
        "",
        "BUILTIN",
        "server:",
        "handle:",
        "other:abc",
        "server:has space",
        "handle:tab\there",
        "no_colon",
        &too_long,
    ] {
        assert!(
            matches!(
                RegistryRef::parse(bad),
                Err(ConfigError::InvalidNamespaceRegistry(ref s)) if s == bad
            ),
            "expected InvalidNamespaceRegistry for {bad:?}"
        );
    }
}
