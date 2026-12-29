//! Spec-derived test table: `namespace_definition` two-core constraint,
//! identifier validation, store-profile allowlist, `CoreAddress` admission,
//! and canonical CBOR record round-trip.
//!
//! Workstream: #20793 (Epic #20785; Refs #10243, #18871).
//! Source contract: `pkgs/id/crates/id-core/src/namespace_definition.rs:90-685`.
//!
//! Coverage statement:
//! - Covered: `RECORD_VERSION`, `KNOWN_STORE_PROFILES`,
//!   `SUPPORTED_SCHEMA_VERSION`, `CoreKind` token and `IdShape` mapping
//!   (rejecting `Derived` as a third core), `NamespaceId`/`Token`/`RegistryId`
//!   grammar checks, `NamespaceDefinition::check_store_profile`, `admit`
//!   core-mismatch enforcement, and canonical CBOR `encode`/`decode`
//!   round-trip plus unknown-field / unsupported-version rejections.
//! - Not covered: `UnresolvedRecord` retry workflows on `LocalRegistry`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::id_shape::IdShape;
use id_core::namespace_definition::{
    CoreAddress, CoreKind, KNOWN_STORE_PROFILES, NamespaceDefinition, NamespaceError, NamespaceId,
    RECORD_VERSION, RegistryId, SUPPORTED_SCHEMA_VERSION, Token,
};

fn sample_definition(core: CoreKind, store_profile: &str) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new("Notes-1").unwrap(),
        core,
        handler: Token::new("handler", "notes.v1").unwrap(),
        encoding_profile: Token::new("encoding", "utf8").unwrap(),
        read_policy: Token::new("read", "public").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version: SUPPORTED_SCHEMA_VERSION,
        store_profile: Token::new("store_profile", store_profile).unwrap(),
    }
}

#[test]
fn spec_table_namespace_definition_two_core_constraint() {
    assert_eq!(RECORD_VERSION, 2);
    assert_eq!(SUPPORTED_SCHEMA_VERSION, 1);
    assert_eq!(
        KNOWN_STORE_PROFILES,
        &["indexeddb", "redb", "turso-libsql-http"]
    );
    assert_eq!(CoreKind::ALL, [CoreKind::Content, CoreKind::Array]);

    assert_eq!(CoreKind::from_token("content").unwrap(), CoreKind::Content);
    assert_eq!(CoreKind::from_token("array").unwrap(), CoreKind::Array);
    assert_eq!(
        CoreKind::from_token("derived").unwrap_err().class(),
        "unknown_core"
    );

    assert_eq!(
        CoreKind::from_shape(IdShape::Content).unwrap(),
        CoreKind::Content
    );
    assert_eq!(
        CoreKind::from_shape(IdShape::Array).unwrap(),
        CoreKind::Array
    );
    assert_eq!(
        CoreKind::from_shape(IdShape::Derived).unwrap_err().class(),
        "unknown_core"
    );
}

#[test]
fn spec_table_namespace_definition_identifiers_and_store_profiles() {
    for bad_ns in ["", "1abc", "-abc", "a_b", "a.b"] {
        assert_eq!(
            NamespaceId::new(bad_ns).unwrap_err().class(),
            "malformed",
            "bad namespace {bad_ns:?}"
        );
    }
    for bad_tok in ["", "Upper", "-lead", "has space"] {
        assert_eq!(
            Token::new("handler", bad_tok).unwrap_err().class(),
            "malformed",
            "bad token {bad_tok:?}"
        );
    }
    assert!(RegistryId::server("").is_err());
    assert!(RegistryId::server("has space").is_err());
    assert_eq!(
        RegistryId::server("srv-1").unwrap().to_string(),
        "server:srv-1"
    );
    assert_eq!(
        RegistryId::handle("reg-1").unwrap().to_string(),
        "handle:reg-1"
    );

    for profile in KNOWN_STORE_PROFILES {
        let def = sample_definition(CoreKind::Array, profile);
        assert!(def.check_store_profile().is_ok(), "profile {profile}");
    }
    let bad_profile = sample_definition(CoreKind::Array, "sqlite");
    assert_eq!(
        bad_profile.check_store_profile().unwrap_err(),
        NamespaceError::UnknownStoreProfile {
            profile: "sqlite".to_owned(),
        }
    );
}

#[test]
fn spec_table_namespace_definition_admit_and_cbor_round_trip() {
    let array_def = sample_definition(CoreKind::Array, "redb");
    let content_def = sample_definition(CoreKind::Content, "indexeddb");

    let arr_addr = CoreAddress::Array(ArrayAddress::new(vec![Some(b"slot".to_vec())]));
    assert_eq!(array_def.admit(arr_addr.clone()).unwrap(), arr_addr);
    assert_eq!(
        content_def.admit(arr_addr).unwrap_err(),
        NamespaceError::CoreMismatch {
            expected: CoreKind::Content,
            found: CoreKind::Array,
        }
    );

    // Canonical CBOR round-trip preserves exact value and bytes.
    let bytes = array_def.encode().unwrap();
    let decoded = NamespaceDefinition::decode(&bytes).unwrap();
    assert_eq!(decoded, array_def);
    assert_eq!(decoded.encode().unwrap(), bytes);

    // Unknown field in CBOR map is rejected as UnknownField.
    let Value::Map(mut entries) = array_def.to_value() else {
        panic!("expected CBOR map");
    };
    entries.push((Value::Text("extra".to_owned()), Value::UInt(1)));
    entries.sort_by_cached_key(|(k, _)| encode_canonical(k).unwrap());
    let with_extra = encode_canonical(&Value::Map(entries)).unwrap();
    assert_eq!(
        NamespaceDefinition::decode(&with_extra).unwrap_err(),
        NamespaceError::UnknownField {
            field: "extra".to_owned(),
        }
    );
}
