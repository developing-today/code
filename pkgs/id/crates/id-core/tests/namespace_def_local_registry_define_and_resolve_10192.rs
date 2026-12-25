#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::namespace_definition::{
    CoreKind, LocalRegistry, NamespaceDefinition, NamespaceError, NamespaceId, RegistryId, Token,
};

fn def(name: &str) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", "h1").unwrap(),
        encoding_profile: Token::new("encoding", "e1").unwrap(),
        read_policy: Token::new("read", "r1").unwrap(),
        write_policy: Token::new("write", "w1").unwrap(),
        shorthand_policy: Token::new("shorthand", "s1").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", "indexeddb").unwrap(),
    }
}

#[test]
fn define_resolve_duplicate_and_sorted_definitions() {
    let reg_id = RegistryId::server("srv-alpha").unwrap();
    let mut reg = LocalRegistry::new(reg_id.clone());
    assert_eq!(reg.id(), &reg_id);

    reg.define(def("zeta")).unwrap();
    reg.define(def("alpha")).unwrap();

    let names: Vec<&str> = reg.definitions().map(|d| d.namespace.as_str()).collect();
    assert_eq!(names, vec!["alpha", "zeta"]);

    let alpha_id = NamespaceId::new("alpha").unwrap();
    assert_eq!(reg.resolve(&alpha_id).unwrap().namespace, alpha_id);

    let dup_err = reg.define(def("alpha")).unwrap_err();
    assert_eq!(
        dup_err,
        NamespaceError::DuplicateNamespace {
            namespace: alpha_id,
        }
    );
    assert_eq!(dup_err.class(), "duplicate");

    let missing_id = NamespaceId::new("missing").unwrap();
    let miss_err = reg.resolve(&missing_id).unwrap_err();
    assert_eq!(
        miss_err,
        NamespaceError::UnknownNamespace {
            registry: reg_id,
            namespace: missing_id,
        }
    );
    assert_eq!(miss_err.class(), "unknown_namespace");
}
