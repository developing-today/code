#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceError, NamespaceId, Token,
};

fn base_entries() -> Vec<(Value, Value)> {
    let def = NamespaceDefinition {
        namespace: NamespaceId::new("valid-ns").unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", "h1").unwrap(),
        encoding_profile: Token::new("encoding", "e1").unwrap(),
        read_policy: Token::new("read", "r1").unwrap(),
        write_policy: Token::new("write", "w1").unwrap(),
        shorthand_policy: Token::new("shorthand", "s1").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    };
    let Value::Map(entries) = def.to_value() else {
        panic!("expected CBOR map");
    };
    entries
}

#[test]
fn rejects_non_map_non_text_key_and_unknown_field() {
    assert_eq!(
        NamespaceDefinition::from_value(&Value::UInt(1)).unwrap_err(),
        NamespaceError::Invalid {
            field: "record",
            problem: "is not a map",
        }
    );

    let non_text = Value::Map(vec![(Value::UInt(0), Value::UInt(1))]);
    assert_eq!(
        NamespaceDefinition::from_value(&non_text).unwrap_err(),
        NamespaceError::Invalid {
            field: "record",
            problem: "has a key that is not text",
        }
    );

    let mut extra = base_entries();
    extra.push((Value::Text("bogus".to_owned()), Value::UInt(1)));
    let err = NamespaceDefinition::from_value(&Value::Map(extra)).unwrap_err();
    assert_eq!(
        err,
        NamespaceError::UnknownField {
            field: "bogus".to_owned()
        }
    );
    assert_eq!(err.class(), "unknown_field");
}

#[test]
fn rejects_missing_field_and_unsupported_version_on_decode() {
    let without_handler: Vec<(Value, Value)> = base_entries()
        .into_iter()
        .filter(|(k, _)| k != &Value::Text("handler".to_owned()))
        .collect();
    assert_eq!(
        NamespaceDefinition::from_value(&Value::Map(without_handler)).unwrap_err(),
        NamespaceError::Invalid {
            field: "handler",
            problem: "is missing",
        }
    );

    let mut wrong_v = base_entries();
    for (k, v) in &mut wrong_v {
        if k == &Value::Text("v".to_owned()) {
            *v = Value::UInt(99);
        }
    }
    wrong_v.sort_by_cached_key(|(k, _)| encode_canonical(k).unwrap());
    let bytes = encode_canonical(&Value::Map(wrong_v)).unwrap();
    let err = NamespaceDefinition::decode(&bytes).unwrap_err();
    assert_eq!(err, NamespaceError::UnsupportedVersion { version: 99 });
    assert_eq!(err.class(), "unsupported_version");
}
