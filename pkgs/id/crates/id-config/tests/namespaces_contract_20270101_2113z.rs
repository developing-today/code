//! Integration contract tests for `id_config::namespaces`.
//!
//! Pins the namespace plane contract (Refs #9111, #9116):
//! constants, `RegistryRef` parsing/display/introspection/bounds,
//! `Namespaces` validation and default resolution, `ResolvedNamespaces`
//! helpers, and fail-closed serde (`deny_unknown_fields`).

use id_config::{
    BUILTIN_NAMESPACE_REGISTRY, MAX_NAMESPACE_REGISTRY_ID_LEN, Namespaces, RegistryRef,
    ResolvedNamespaces,
};
use serde_json::json;

#[test]
fn namespace_constants_are_pinned() {
    assert_eq!(BUILTIN_NAMESPACE_REGISTRY, "builtin");
    assert_eq!(MAX_NAMESPACE_REGISTRY_ID_LEN, 255);
}

#[test]
fn registry_ref_parses_displays_and_introspects_all_variants()
-> Result<(), Box<dyn std::error::Error>> {
    let builtin = RegistryRef::parse("builtin")?;
    assert_eq!(builtin, RegistryRef::Builtin);
    assert_eq!(builtin.kind(), "builtin");
    assert!(builtin.is_builtin());
    assert_eq!(builtin.identifier(), None);
    assert_eq!(builtin.to_string(), "builtin");

    let server = RegistryRef::parse("server:srv-alpha-1")?;
    assert_eq!(server, RegistryRef::Server("srv-alpha-1".to_owned()));
    assert_eq!(server.kind(), "server");
    assert!(!server.is_builtin());
    assert_eq!(server.identifier(), Some("srv-alpha-1"));
    assert_eq!(server.to_string(), "server:srv-alpha-1");

    let handle = RegistryRef::parse("handle:org.example.ns")?;
    assert_eq!(handle, RegistryRef::Handle("org.example.ns".to_owned()));
    assert_eq!(handle.kind(), "handle");
    assert!(!handle.is_builtin());
    assert_eq!(handle.identifier(), Some("org.example.ns"));
    assert_eq!(handle.to_string(), "handle:org.example.ns");
    Ok(())
}

#[test]
fn registry_ref_enforces_visible_ascii_and_length_bounds() -> Result<(), Box<dyn std::error::Error>>
{
    for invalid in [
        "",
        "builtin:extra",
        "unknown:id",
        "server:",
        "handle:",
        "server:has space",
        "handle:has\ttab",
        "server:has\nnewline",
        "server:non-ascii-é",
    ] {
        assert!(
            RegistryRef::parse(invalid).is_err(),
            "expected error for {invalid:?}"
        );
    }

    let min_ok = RegistryRef::parse("server:x")?;
    assert_eq!(min_ok.identifier(), Some("x"));

    let max_id = "z".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN);
    let max_ok = RegistryRef::parse(&format!("handle:{max_id}"))?;
    assert_eq!(max_ok.identifier(), Some(max_id.as_str()));

    let too_long = "z".repeat(MAX_NAMESPACE_REGISTRY_ID_LEN + 1);
    assert!(RegistryRef::parse(&format!("handle:{too_long}")).is_err());
    Ok(())
}

#[test]
fn namespaces_default_and_resolved_contract() -> Result<(), Box<dyn std::error::Error>> {
    let default_ns = Namespaces::default();
    assert_eq!(default_ns.registry, None);
    default_ns.validate()?;

    let resolved_default = default_ns.resolved();
    assert!(resolved_default.is_default());
    assert_eq!(resolved_default, ResolvedNamespaces::default());
    assert_eq!(resolved_default.registry, "builtin");
    assert_eq!(resolved_default.registry_ref()?, RegistryRef::Builtin);

    let custom = Namespaces {
        registry: Some("server:node-42".to_owned()),
    };
    custom.validate()?;
    let resolved_custom = custom.resolved();
    assert!(!resolved_custom.is_default());
    assert_eq!(
        resolved_custom.registry_ref()?,
        RegistryRef::Server("node-42".to_owned())
    );

    let invalid = Namespaces {
        registry: Some("bad:ref".to_owned()),
    };
    assert!(invalid.validate().is_err());
    Ok(())
}

#[test]
fn namespaces_serde_round_trips_and_rejects_unknown_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let empty: Namespaces = serde_json::from_value(json!({}))?;
    assert_eq!(empty, Namespaces::default());

    let null_reg: Namespaces = serde_json::from_value(json!({"registry": null}))?;
    assert_eq!(null_reg, Namespaces::default());

    let handle_ns: Namespaces = serde_json::from_value(json!({"registry": "handle:prod"}))?;
    let serialized = serde_json::to_value(&handle_ns)?;
    let round_tripped: Namespaces = serde_json::from_value(serialized)?;
    assert_eq!(round_tripped, handle_ns);

    assert!(serde_json::from_value::<Namespaces>(json!({"unexpected": true})).is_err());
    assert!(
        serde_json::from_value::<ResolvedNamespaces>(json!({
            "registry": "builtin",
            "unexpected": true
        }))
        .is_err()
    );
    Ok(())
}
