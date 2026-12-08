#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::namespace_definition::{
    CoreKind, KNOWN_STORE_PROFILES, LocalRegistry, NamespaceDefinition, NamespaceError,
    NamespaceId, RegistryId, Token,
};

fn def_with_profile(name: &str, profile: &str) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", "blobs").unwrap(),
        encoding_profile: Token::new("encoding", "raw").unwrap(),
        read_policy: Token::new("read", "public").unwrap(),
        write_policy: Token::new("write", "owner").unwrap(),
        shorthand_policy: Token::new("shorthand", "none").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", profile).unwrap(),
    }
}

#[test]
fn all_known_store_profiles_are_accepted() {
    assert_eq!(
        KNOWN_STORE_PROFILES,
        &["indexeddb", "redb", "turso-libsql-http"]
    );
    let mut reg = LocalRegistry::new(RegistryId::server("srv-1").unwrap());
    for (idx, profile) in KNOWN_STORE_PROFILES.iter().enumerate() {
        let def = def_with_profile(&format!("ns-{idx}"), profile);
        def.check_store_profile().unwrap();
        let bytes = def.encode().unwrap();
        assert_eq!(NamespaceDefinition::decode(&bytes).unwrap(), def);
        reg.define(def).unwrap();
    }
}

#[test]
fn unknown_store_profile_is_rejected_everywhere() {
    let bad = def_with_profile("bad-ns", "sqlite-memory");
    let err = bad.check_store_profile().unwrap_err();
    assert_eq!(
        err,
        NamespaceError::UnknownStoreProfile {
            profile: "sqlite-memory".to_owned(),
        }
    );
    assert_eq!(err.class(), "unknown_store_profile");

    let bytes = bad.encode().unwrap();
    assert_eq!(NamespaceDefinition::decode(&bytes).unwrap_err(), err);

    let mut reg = LocalRegistry::new(RegistryId::server("srv-2").unwrap());
    assert_eq!(reg.define(bad).unwrap_err(), err);
}
