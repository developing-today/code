#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_config::{ConfigDocument, Namespaces, RegistryRef, ResolvedNamespaces, resolved_digest};

#[test]
fn namespaces_default_and_explicit_builtin_share_canonical_digest() {
    let ns_def = Namespaces::default();
    assert!(ns_def.validate().is_ok());
    let resolved_def = ns_def.resolved();
    assert!(resolved_def.is_default());
    assert_eq!(resolved_def, ResolvedNamespaces::default());
    assert_eq!(resolved_def.registry_ref().unwrap(), RegistryRef::Builtin);

    let absent = r#"{
        "schema_version": 1,
        "config_id": "cfg-ns",
        "revision": 1,
        "mode": "single-node",
        "protocol_versions": ["id/2"],
        "ceilings": {"max_hops": 2, "max_bytes": 512, "max_time_ms": 1000, "max_fan_out": 2}
    }"#;
    let explicit_builtin = absent.replace(
        "\"revision\": 1,",
        r#""revision": 1, "namespaces": {"registry": "builtin"},"#,
    );
    let custom = absent.replace(
        "\"revision\": 1,",
        r#""revision": 1, "namespaces": {"registry": "server:edge-1"},"#,
    );

    let res_absent = ConfigDocument::parse(absent).unwrap().resolve().unwrap();
    let res_builtin = ConfigDocument::parse(&explicit_builtin)
        .unwrap()
        .resolve()
        .unwrap();
    let res_custom = ConfigDocument::parse(&custom).unwrap().resolve().unwrap();

    assert_eq!(
        resolved_digest(&res_absent).unwrap(),
        resolved_digest(&res_builtin).unwrap()
    );
    assert!(
        !res_absent
            .canonical_json()
            .unwrap()
            .contains("\"namespaces\"")
    );

    assert!(!res_custom.namespaces.is_default());
    assert_eq!(
        res_custom.namespaces.registry_ref().unwrap(),
        RegistryRef::Server("edge-1".to_owned())
    );
    assert_ne!(
        resolved_digest(&res_absent).unwrap(),
        resolved_digest(&res_custom).unwrap()
    );
}
