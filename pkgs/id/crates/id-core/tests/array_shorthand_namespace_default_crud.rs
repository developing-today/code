#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_shorthand::{ShorthandConfig, ShorthandError, ShorthandPolicy};
use id_core::namespace_definition::{NamespaceId, RegistryId};

#[test]
fn unset_config_returns_missing_shorthand_policy() {
    let cfg = ShorthandConfig::new();
    let srv = RegistryId::server("srv-1").unwrap();
    let ns = NamespaceId::new("notes").unwrap();

    assert_eq!(
        cfg.policy_for(&srv, &ns),
        Err(ShorthandError::MissingShorthandPolicy {
            namespace: ns.clone()
        })
    );
}

#[test]
fn set_replace_and_clear_namespace_default_return_previous_values() {
    let mut cfg = ShorthandConfig::new();
    let srv = RegistryId::server("srv-1").unwrap();
    let ns = NamespaceId::new("notes").unwrap();

    assert_eq!(
        cfg.set_namespace_default(ns.clone(), ShorthandPolicy::new(1)),
        None
    );
    assert_eq!(cfg.policy_for(&srv, &ns), Ok(ShorthandPolicy::new(1)));

    assert_eq!(
        cfg.set_namespace_default(ns.clone(), ShorthandPolicy::new(3)),
        Some(ShorthandPolicy::new(1))
    );
    assert_eq!(cfg.policy_for(&srv, &ns), Ok(ShorthandPolicy::new(3)));

    assert_eq!(
        cfg.clear_namespace_default(&ns),
        Some(ShorthandPolicy::new(3))
    );
    assert_eq!(cfg.clear_namespace_default(&ns), None);
    assert_eq!(
        cfg.policy_for(&srv, &ns),
        Err(ShorthandError::MissingShorthandPolicy { namespace: ns })
    );
}
