#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RecordRead, Token, UnresolvedReason,
};

fn make_def(name: &str, schema_version: u64) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Array,
        handler: Token::new("handler", "h1").unwrap(),
        encoding_profile: Token::new("encoding", "e1").unwrap(),
        read_policy: Token::new("read", "r1").unwrap(),
        write_policy: Token::new("write", "w1").unwrap(),
        shorthand_policy: Token::new("shorthand", "s1").unwrap(),
        schema_version,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

#[test]
fn future_schema_version_is_unresolved_until_ceiling_rises() {
    let future = make_def("future-ns", 3);
    let bytes = future.encode().unwrap();

    let read_v1 = NamespaceDefinition::read(&bytes).unwrap();
    let RecordRead::Unresolved(held) = read_v1 else {
        panic!("expected unresolved schema version");
    };
    assert_eq!(held.namespace().map(NamespaceId::as_str), Some("future-ns"));
    assert_eq!(
        held.reason(),
        UnresolvedReason::SchemaVersion { version: 3 }
    );
    assert_eq!(held.raw_bytes(), bytes.as_slice());

    let read_v3 = NamespaceDefinition::read_with_schema_ceiling(&bytes, 3).unwrap();
    assert_eq!(read_v3, RecordRead::Resolved(future));
}

#[test]
fn unknown_record_version_binds_first_and_preserves_bytes() {
    let mut entries = vec![
        (Value::Text("v".to_owned()), Value::UInt(1)),
        (
            Value::Text("namespace".to_owned()),
            Value::Text("legacy-ns".to_owned()),
        ),
        (Value::Text("future_only_key".to_owned()), Value::UInt(7)),
    ];
    entries.sort_by_cached_key(|(k, _)| encode_canonical(k).unwrap());
    let bytes = encode_canonical(&Value::Map(entries)).unwrap();

    let read = NamespaceDefinition::read_with_schema_ceiling(&bytes, 100).unwrap();
    let RecordRead::Unresolved(held) = read else {
        panic!("expected unresolved record version");
    };
    assert_eq!(held.namespace().map(NamespaceId::as_str), Some("legacy-ns"));
    assert_eq!(
        held.reason(),
        UnresolvedReason::RecordVersion { version: 1 }
    );
    assert_eq!(held.raw_bytes(), bytes.as_slice());
}
