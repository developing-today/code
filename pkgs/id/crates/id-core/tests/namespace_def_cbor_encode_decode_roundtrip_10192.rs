#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RECORD_VERSION, SUPPORTED_SCHEMA_VERSION, Token,
};

#[test]
fn canonical_cbor_encode_decode_and_value_roundtrip_match() {
    assert_eq!(RECORD_VERSION, 2);
    assert_eq!(SUPPORTED_SCHEMA_VERSION, 1);

    for (ns, core, profile, schema) in [
        ("content-ns", CoreKind::Content, "redb", 1),
        ("array-ns", CoreKind::Array, "indexeddb", 1),
        ("remote-ns", CoreKind::Array, "turso-libsql-http", 0),
    ] {
        let def = NamespaceDefinition {
            namespace: NamespaceId::new(ns).unwrap(),
            core,
            handler: Token::new("handler", "h.v1").unwrap(),
            encoding_profile: Token::new("encoding", "cbor.v1").unwrap(),
            read_policy: Token::new("read", "scope").unwrap(),
            write_policy: Token::new("write", "signer").unwrap(),
            shorthand_policy: Token::new("shorthand", "prefix").unwrap(),
            schema_version: schema,
            store_profile: Token::new("store_profile", profile).unwrap(),
        };

        let val = def.to_value();
        assert_eq!(NamespaceDefinition::from_value(&val).unwrap(), def);

        let b1 = def.encode().unwrap();
        let b2 = def.encode().unwrap();
        assert_eq!(b1, b2);
        assert_eq!(NamespaceDefinition::decode(&b1).unwrap(), def);
    }
}
