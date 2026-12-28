//! Spec-derived test table: `array_shorthand` slot expansion, overflow
//! refusal, per-server override precedence, and content-core rejection.
//!
//! Workstream: #20793 (Epic #20785; Refs #10261).
//! Source contract: `pkgs/id/crates/id-core/src/array_shorthand.rs:1-231`.
//!
//! Coverage statement:
//! - Covered: `ShorthandPolicy::expand` slot count and null prefix fill,
//!   empty-string vs null slot distinction, `usize::MAX` overflow refusal
//!   (`expansion_too_large`), `ShorthandConfig` precedence (server override >
//!   namespace default > `missing_shorthand_policy`), cross-server override
//!   isolation, clear operations, and `shorthand_requires_array_core`.
//! - Not covered: persisted registry record CBOR encoding (covered in
//!   `namespace_definition` tests).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::array_shorthand::{
    PrefixFill, ShorthandConfig, ShorthandError, ShorthandPolicy, TextEncoding,
};
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, Token,
};

fn make_definition(name: &str, core: CoreKind) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core,
        handler: Token::new("handler", "default-handler").unwrap(),
        encoding_profile: Token::new("encoding", "utf8").unwrap(),
        read_policy: Token::new("read", "public").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "configured").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

#[test]
fn spec_table_shorthand_policy_slot_expansion() {
    let table: Vec<(&str, usize, &str, Vec<Option<Vec<u8>>>)> = vec![
        ("slot_0_ascii", 0, "alpha", vec![Some(b"alpha".to_vec())]),
        (
            "slot_0_empty_string_is_bytes_not_null",
            0,
            "",
            vec![Some(Vec::new())],
        ),
        (
            "slot_2_doc_example",
            2,
            "name",
            vec![None, None, Some(b"name".to_vec())],
        ),
        (
            "slot_3_prefix_nulls",
            3,
            "item-42",
            vec![None, None, None, Some(b"item-42".to_vec())],
        ),
    ];

    for (label, slot, text, expected_slots) in table {
        let policy = ShorthandPolicy::new(slot);
        assert_eq!(policy.default_slot(), slot, "{label}: default_slot");
        assert_eq!(policy.prefix_fill(), PrefixFill::Null, "{label}: fill");
        assert_eq!(
            policy.text_encoding(),
            TextEncoding::Utf8,
            "{label}: encoding"
        );
        let addr = policy.expand(text).unwrap();
        assert_eq!(addr.len(), slot + 1, "{label}: slot count");
        assert_eq!(addr.slots(), expected_slots.as_slice(), "{label}: slots");
        assert_eq!(addr, ArrayAddress::new(expected_slots), "{label}: eq");
    }
}

#[test]
fn spec_table_shorthand_expansion_overflow_refused() {
    let err = ShorthandPolicy::new(usize::MAX)
        .expand("overflow")
        .unwrap_err();
    assert_eq!(err, ShorthandError::ExpansionTooLarge);
    assert_eq!(err.class(), "expansion_too_large");
}

#[test]
fn spec_table_shorthand_precedence_and_server_isolation() {
    let server_a = RegistryId::server("srv-a").unwrap();
    let server_b = RegistryId::server("srv-b").unwrap();
    let ns = NamespaceId::new("items").unwrap();
    let def = make_definition("items", CoreKind::Array);

    let mut cfg = ShorthandConfig::new();

    // Unset namespace never falls back to a constant slot index.
    let missing = cfg.policy_for(&server_a, &ns).unwrap_err();
    assert_eq!(
        missing,
        ShorthandError::MissingShorthandPolicy {
            namespace: ns.clone(),
        }
    );
    assert_eq!(missing.class(), "missing_shorthand_policy");

    // Namespace default applies on every server without an override.
    assert_eq!(
        cfg.set_namespace_default(ns.clone(), ShorthandPolicy::new(2)),
        None
    );
    assert_eq!(cfg.policy_for(&server_a, &ns).unwrap().default_slot(), 2);
    assert_eq!(cfg.policy_for(&server_b, &ns).unwrap().default_slot(), 2);

    // Server override wins only on that server; other servers keep default.
    assert_eq!(
        cfg.set_server_override(server_a.clone(), ns.clone(), ShorthandPolicy::new(0)),
        None
    );
    assert_eq!(
        cfg.expand(&server_a, &def, "k").unwrap(),
        ArrayAddress::new(vec![Some(b"k".to_vec())])
    );
    assert_eq!(
        cfg.expand(&server_b, &def, "k").unwrap(),
        ArrayAddress::new(vec![None, None, Some(b"k".to_vec())])
    );

    // Clearing server override restores namespace default; clearing default restores error.
    assert_eq!(
        cfg.clear_server_override(&server_a, &ns),
        Some(ShorthandPolicy::new(0))
    );
    assert_eq!(cfg.policy_for(&server_a, &ns).unwrap().default_slot(), 2);
    assert_eq!(
        cfg.clear_namespace_default(&ns),
        Some(ShorthandPolicy::new(2))
    );
    assert_eq!(
        cfg.policy_for(&server_a, &ns).unwrap_err().class(),
        "missing_shorthand_policy"
    );
}

#[test]
fn spec_table_shorthand_rejects_content_core() {
    let server = RegistryId::server("srv-a").unwrap();
    let content_def = make_definition("blobs", CoreKind::Content);
    let mut cfg = ShorthandConfig::new();
    cfg.set_namespace_default(content_def.namespace.clone(), ShorthandPolicy::new(1));

    let err = cfg.expand(&server, &content_def, "hello").unwrap_err();
    assert_eq!(
        err,
        ShorthandError::ShorthandRequiresArrayCore {
            namespace: content_def.namespace,
        }
    );
    assert_eq!(err.class(), "shorthand_requires_array_core");
}
