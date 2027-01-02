//! Contract tests for `id_config::namespaces` (developing-today/code#9116, #10194).
//!
//! Verifies end-to-end `ConfigDocument` parsing, digest-preserving default
//! omission, `RegistryRef` parsing/display/introspection, ASCII-graphic and
//! length boundaries, and fail-closed unknown-field rejection.

use std::collections::BTreeSet;

use id_config::{
    BUILTIN_NAMESPACE_REGISTRY, ConfigDocument, ConfigError, MAX_NAMESPACE_REGISTRY_ID_LEN,
    Namespaces, RegistryRef, ResolvedNamespaces,
};

fn doc_with_namespaces(extra_field: &str) -> String {
    format!(
        r#"{{
            "schema_version": 1,
            "config_id": "lane-a-namespaces-contract",
            "revision": 1,
            "mode": "single-node",
            "protocol_versions": ["v1"],
            "ceilings": {{
                "max_hops": 2,
                "max_bytes": 4096,
                "max_time_ms": 5000,
                "max_fan_out": 4
            }}{extra_field}
        }}"#
    )
}

#[test]
fn absent_null_and_explicit_builtin_preserve_canonical_digest()
-> Result<(), Box<dyn std::error::Error>> {
    let absent = ConfigDocument::parse(&doc_with_namespaces(""))?.resolve()?;
    let empty_obj = ConfigDocument::parse(&doc_with_namespaces(r#", "namespaces": {}"#))?
        .resolve()?;
    let null_reg = ConfigDocument::parse(&doc_with_namespaces(
        r#", "namespaces": { "registry": null }"#,
    ))?
    .resolve()?;
    let explicit_builtin = ConfigDocument::parse(&doc_with_namespaces(
        r#", "namespaces": { "registry": "builtin" }"#,
    ))?
    .resolve()?;

    for resolved in [&absent, &empty_obj, &null_reg, &explicit_builtin] {
        assert!(resolved.namespaces.is_default());
        assert_eq!(resolved.namespaces, ResolvedNamespaces::default());
        assert_eq!(resolved.namespaces.registry, BUILTIN_NAMESPACE_REGISTRY);
        assert_eq!(resolved.namespaces.registry_ref()?, RegistryRef::Builtin);
    }

    let base_json = absent.canonical_json()?;
    assert!(!base_json.contains("\"namespaces\""));
    assert_eq!(base_json, empty_obj.canonical_json()?);
    assert_eq!(base_json, null_reg.canonical_json()?);
    assert_eq!(base_json, explicit_builtin.canonical_json()?);
    Ok(())
}

#[test]
fn server_and_handle_refs_roundtrip_and_appear_in_canonical_json()
-> Result<(), Box<dyn std::error::Error>> {
    let server_doc = ConfigDocument::parse(&doc_with_namespaces(
        r#", "namespaces": { "registry": "server:node-alpha-01" }"#,
    ))?
    .resolve()?;
    assert!(!server_doc.namespaces.is_default());
    let server_ref = server_doc.namespaces.registry_ref()?;
    assert_eq!(server_ref, RegistryRef::Server("node-alpha-01".to_owned()));
    assert_eq!(server_ref.kind(), "server");
    assert!(!server_ref.is_builtin());
    assert_eq!(server_ref.identifier(), Some("node-alpha-01"));
    assert_eq!(format!("{server_ref}"), "server:node-alpha-01");
    assert!(server_doc.canonical_json()?.contains("\"namespaces\""));

    let handle_doc = ConfigDocument::parse(&doc_with_namespaces(
        r#", "namespaces": { "registry": "handle:developing.today/core" }"#,
    ))?
    .resolve()?;
    assert!(!handle_doc.namespaces.is_default());
    let handle_ref = handle_doc.namespaces.registry_ref()?;
    assert_eq!(
        handle_ref,
        RegistryRef::Handle("developing.today/core".to_owned())
    );
    assert_eq!(handle_ref.kind(), "handle");
    assert!(!handle_ref.is_builtin());
    assert_eq!(handle_ref.identifier(), Some("developing.today/core"));
    assert_eq!(format!("{handle_ref}"), "handle:developing.today/core");
    assert!(handle_doc.canonical_json()?.contains("\"namespaces\""));
    Ok(())
}

#[test]
fn registry_id_length_and_ascii_graphic_boundaries() -> Result<(), Box<dyn std::error::Error>> {
    let min_id = "x";
    let max_id = "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN);
    let over_id = "a".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1);

    assert_eq!(
        RegistryRef::parse(&format!("server:{min_id}"))?,
        RegistryRef::Server(min_id.to_owned())
    );
    assert_eq!(
        RegistryRef::parse(&format!("handle:{max_id}"))?,
        RegistryRef::Handle(max_id)
    );

    let invalid_cases = [
        "".to_owned(),
        "builtin:extra".to_owned(),
        "server:".to_owned(),
        "handle:".to_owned(),
        "tenant:alpha".to_owned(),
        "server:white space".to_owned(),
        "handle:line\nbreak".to_owned(),
        "server:non-ascii-\u{00e9}".to_owned(),
        format!("server:{over_id}"),
    ];

    for bad in invalid_cases {
        let parsed = RegistryRef::parse(&bad);
        assert!(
            matches!(parsed, Err(ConfigError::InvalidNamespaceRegistry(ref s)) if s == &bad),
            "expected InvalidNamespaceRegistry for {bad:?}, got {parsed:?}"
        );
        let ns = Namespaces {
            registry: Some(bad.clone()),
        };
        assert!(matches!(
            ns.validate(),
            Err(ConfigError::InvalidNamespaceRegistry(ref s)) if s == &bad
        ));
    }
    Ok(())
}

#[test]
fn unknown_fields_in_namespaces_fail_closed() {
    let input = doc_with_namespaces(
        r#", "namespaces": { "registry": "builtin", "fallback": true }"#,
    );
    let err = ConfigDocument::parse(&input);
    assert!(
        matches!(err, Err(ConfigError::Parse(_))),
        "expected Parse error for unknown namespaces field, got {err:?}"
    );
}

#[test]
fn registry_ref_ordering_and_deduplication_are_deterministic()
-> Result<(), Box<dyn std::error::Error>> {
    let refs = [
        RegistryRef::parse("handle:z-handle")?,
        RegistryRef::parse("builtin")?,
        RegistryRef::parse("server:b-node")?,
        RegistryRef::parse("server:a-node")?,
        RegistryRef::parse("builtin")?,
    ];
    let set: BTreeSet<RegistryRef> = refs.into_iter().collect();
    let ordered: Vec<RegistryRef> = set.into_iter().collect();
    assert_eq!(
        ordered,
        vec![
            RegistryRef::Builtin,
            RegistryRef::Server("a-node".to_owned()),
            RegistryRef::Server("b-node".to_owned()),
            RegistryRef::Handle("z-handle".to_owned()),
        ]
    );
    Ok(())
}
