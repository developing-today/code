//! Defensive offline-replay verification suite for `id_core::array_shorthand` (Refs #10261).
//!
//! Validates per-namespace bare-string shorthand policy enforcement:
//! fail-closed missing-policy refusal (never defaulting to slot 0),
//! content-core refusal even when a server override exists, cross-server
//! override isolation and fallback on clear, allocation/overflow denial-of-service
//! resistance (`ExpansionTooLarge`), exact UTF-8 and empty-string slot
//! expansion, and deterministic offline-replay wire roundtrips.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::array_address::ArrayAddress;
use id_core::array_shorthand::{
    PrefixFill, ShorthandConfig, ShorthandError, ShorthandPolicy, TextEncoding,
};
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};

fn ns(name: &str) -> NamespaceId {
    NamespaceId::new(name).unwrap()
}

fn srv(name: &str) -> RegistryId {
    RegistryId::server(name).unwrap()
}

fn definition(name: &str, core: CoreKind) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: ns(name),
        core,
        handler: Token::new("handler", "default").unwrap(),
        encoding_profile: Token::new("encoding_profile", "v2").unwrap(),
        read_policy: Token::new("read_policy", "open").unwrap(),
        write_policy: Token::new("write_policy", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand_policy", "configured").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

#[test]
fn unconfigured_namespace_fails_closed_without_implicit_slot_zero() {
    let config = ShorthandConfig::new();
    let server = srv("srv-alpha");
    let array_def = definition("notes", CoreKind::Array);

    let policy_err = config
        .policy_for(&server, &array_def.namespace)
        .unwrap_err();
    assert_eq!(
        policy_err,
        ShorthandError::MissingShorthandPolicy {
            namespace: ns("notes"),
        }
    );
    assert_eq!(policy_err.class(), "missing_shorthand_policy");
    assert!(policy_err.to_string().contains("missing_shorthand_policy"));

    let expand_err = config.expand(&server, &array_def, "readme").unwrap_err();
    assert_eq!(expand_err, policy_err);
}

#[test]
fn content_core_namespace_refuses_shorthand_even_with_server_override() {
    let mut config = ShorthandConfig::new();
    let server = srv("srv-alpha");
    let content_def = definition("blobs", CoreKind::Content);

    config.set_namespace_default(content_def.namespace.clone(), ShorthandPolicy::new(1));
    config.set_server_override(
        server.clone(),
        content_def.namespace.clone(),
        ShorthandPolicy::new(0),
    );

    let err = config.expand(&server, &content_def, "digest").unwrap_err();
    assert_eq!(
        err,
        ShorthandError::ShorthandRequiresArrayCore {
            namespace: ns("blobs"),
        }
    );
    assert_eq!(err.class(), "shorthand_requires_array_core");
    assert!(err.to_string().contains("blobs"));
}

#[test]
fn server_override_precedence_isolation_and_clear_fallback() {
    let mut config = ShorthandConfig::new();
    let srv_a = srv("srv-alpha");
    let srv_b = srv("srv-beta");
    let def = definition("records", CoreKind::Array);

    assert_eq!(
        config.set_namespace_default(def.namespace.clone(), ShorthandPolicy::new(2)),
        None
    );
    assert_eq!(
        config.set_server_override(
            srv_a.clone(),
            def.namespace.clone(),
            ShorthandPolicy::new(4)
        ),
        None
    );

    // Server A gets its override; Server B stays on the namespace default.
    let expanded_a = config.expand(&srv_a, &def, "item").unwrap();
    let expanded_b = config.expand(&srv_b, &def, "item").unwrap();
    assert_eq!(expanded_a.len(), 5);
    assert_eq!(expanded_a.slot(4), Some(Some(b"item".as_slice())));
    assert_eq!(expanded_b.len(), 3);
    assert_eq!(expanded_b.slot(2), Some(Some(b"item".as_slice())));

    // Clearing Server A's override falls back to the namespace default.
    assert_eq!(
        config.clear_server_override(&srv_a, &def.namespace),
        Some(ShorthandPolicy::new(4))
    );
    assert_eq!(
        config.policy_for(&srv_a, &def.namespace).unwrap(),
        ShorthandPolicy::new(2)
    );

    // Clearing the namespace default restores fail-closed refusal.
    assert_eq!(
        config.clear_namespace_default(&def.namespace),
        Some(ShorthandPolicy::new(2))
    );
    assert_eq!(
        config.policy_for(&srv_a, &def.namespace).unwrap_err(),
        ShorthandError::MissingShorthandPolicy {
            namespace: ns("records"),
        }
    );
}

#[test]
fn overflow_and_unallocatable_slot_indices_fail_closed() {
    let max_err = ShorthandPolicy::new(usize::MAX).expand("boom").unwrap_err();
    assert_eq!(max_err, ShorthandError::ExpansionTooLarge);
    assert_eq!(max_err.class(), "expansion_too_large");
    assert_eq!(max_err.to_string(), "expansion_too_large");

    // Near-max slot count fails try_reserve_exact cleanly without aborting.
    let huge_err = ShorthandPolicy::new(usize::MAX / 2)
        .expand("boom")
        .unwrap_err();
    assert_eq!(huge_err, ShorthandError::ExpansionTooLarge);
}

#[test]
fn utf8_and_empty_string_expansion_preserves_null_prefix_and_exact_bytes() {
    let policy_zero = ShorthandPolicy::new(0);
    assert_eq!(policy_zero.default_slot(), 0);
    assert_eq!(policy_zero.prefix_fill(), PrefixFill::Null);
    assert_eq!(policy_zero.text_encoding(), TextEncoding::Utf8);

    let empty = policy_zero.expand("").unwrap();
    assert_eq!(empty.len(), 1);
    assert_eq!(empty.slot(0), Some(Some(b"".as_slice())));

    let policy_three = ShorthandPolicy::new(3);
    let label = "caf\u{00e9}/\u{1f9ea}";
    let expanded = policy_three.expand(label).unwrap();
    assert_eq!(expanded.len(), 4);
    assert_eq!(expanded.slot(0), Some(None));
    assert_eq!(expanded.slot(1), Some(None));
    assert_eq!(expanded.slot(2), Some(None));
    assert_eq!(expanded.slot(3), Some(Some(label.as_bytes())));
}

#[test]
fn repeated_offline_replay_expansion_and_wire_roundtrip_are_deterministic() {
    let mut config = ShorthandConfig::new();
    let server = srv("srv-replay");
    let def = definition("ledger", CoreKind::Array);
    config.set_namespace_default(def.namespace.clone(), ShorthandPolicy::new(2));

    let first = config.expand(&server, &def, "epoch-88").unwrap();
    let second = config.expand(&server, &def, "epoch-88").unwrap();
    assert_eq!(first, second);

    let encoded_first = first.encode();
    let encoded_second = second.encode();
    assert_eq!(encoded_first, encoded_second);

    let decoded = ArrayAddress::decode(&encoded_first).unwrap();
    assert_eq!(decoded, first);
    assert_eq!(decoded.slots(), first.slots());
}
