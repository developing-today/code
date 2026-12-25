#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::namespace_definition::{
    CoreKind, Listing, LocalRegistry, NamespaceDefinition, NamespaceId, RecordRead, RegistryId,
    Token,
};

fn def(name: &str, schema_version: u64) -> NamespaceDefinition {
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
fn admit_deduplicates_unresolved_and_retry_promotes_only_curable_records() {
    let mut reg = LocalRegistry::new(RegistryId::handle("reg-upgrade").unwrap());
    let v1_bytes = def("cur-ns", 1).encode().unwrap();
    let v2_bytes = def("later-ns", 2).encode().unwrap();

    let mut rec_v3 = vec![
        (Value::Text("v".to_owned()), Value::UInt(3)),
        (
            Value::Text("namespace".to_owned()),
            Value::Text("v3-ns".to_owned()),
        ),
    ];
    rec_v3.sort_by_cached_key(|(k, _)| encode_canonical(k).unwrap());
    let rec_v3_bytes = encode_canonical(&Value::Map(rec_v3)).unwrap();

    assert!(matches!(
        reg.admit_record(&v1_bytes).unwrap(),
        RecordRead::Resolved(_)
    ));
    assert!(matches!(
        reg.admit_record(&v2_bytes).unwrap(),
        RecordRead::Unresolved(_)
    ));
    // Duplicate unresolved bytes are held only once.
    assert!(matches!(
        reg.admit_record(&v2_bytes).unwrap(),
        RecordRead::Unresolved(_)
    ));
    assert!(matches!(
        reg.admit_record(&rec_v3_bytes).unwrap(),
        RecordRead::Unresolved(_)
    ));

    assert_eq!(reg.unresolved_records().len(), 2);
    let rows = reg.listings();
    assert_eq!(rows.len(), 3);
    assert!(matches!(rows[0], Listing::Resolved(_)));
    assert!(matches!(rows[1], Listing::Unresolved(_)));
    assert!(matches!(rows[2], Listing::Unresolved(_)));

    let promoted = reg.retry_unresolved(2);
    assert_eq!(promoted, vec![NamespaceId::new("later-ns").unwrap()]);
    assert!(reg.resolve(&NamespaceId::new("later-ns").unwrap()).is_ok());
    // Record-version hold remains unresolved.
    assert_eq!(reg.unresolved_records().len(), 1);
    assert_eq!(
        reg.unresolved_records()[0].raw_bytes(),
        rec_v3_bytes.as_slice()
    );
}
