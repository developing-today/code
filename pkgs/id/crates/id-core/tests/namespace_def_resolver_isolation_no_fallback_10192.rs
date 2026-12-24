#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::namespace_definition::{
    CoreKind, LocalRegistry, NamespaceDefinition, NamespaceError, NamespaceId, RegistryId,
    Resolver, Token,
};

fn def(name: &str, core: CoreKind) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core,
        handler: Token::new("handler", "h1").unwrap(),
        encoding_profile: Token::new("encoding", "e1").unwrap(),
        read_policy: Token::new("read", "r1").unwrap(),
        write_policy: Token::new("write", "w1").unwrap(),
        shorthand_policy: Token::new("shorthand", "s1").unwrap(),
        schema_version: 1,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

#[test]
fn resolver_isolates_registries_and_never_falls_back() {
    let reg_a_id = RegistryId::server("srv-a").unwrap();
    let reg_b_id = RegistryId::server("srv-b").unwrap();
    let reg_c_id = RegistryId::server("srv-c").unwrap();

    let mut reg_a = LocalRegistry::new(reg_a_id.clone());
    reg_a.define(def("shared", CoreKind::Content)).unwrap();
    reg_a.define(def("only-a", CoreKind::Content)).unwrap();

    let mut reg_b = LocalRegistry::new(reg_b_id.clone());
    reg_b.define(def("shared", CoreKind::Array)).unwrap();

    let mut resolver = Resolver::new();
    resolver.add(reg_a).unwrap();
    resolver.add(reg_b).unwrap();

    let dup = resolver
        .add(LocalRegistry::new(reg_a_id.clone()))
        .unwrap_err();
    assert_eq!(
        dup,
        NamespaceError::DuplicateRegistry {
            registry: reg_a_id.clone(),
        }
    );

    let shared = NamespaceId::new("shared").unwrap();
    assert_eq!(
        resolver.resolve(&reg_a_id, &shared).unwrap().core,
        CoreKind::Content
    );
    assert_eq!(
        resolver.resolve(&reg_b_id, &shared).unwrap().core,
        CoreKind::Array
    );

    let only_a = NamespaceId::new("only-a").unwrap();
    assert_eq!(
        resolver.resolve(&reg_b_id, &only_a).unwrap_err(),
        NamespaceError::UnknownNamespace {
            registry: reg_b_id,
            namespace: only_a,
        }
    );

    let unknown_reg = resolver.resolve(&reg_c_id, &shared).unwrap_err();
    assert_eq!(
        unknown_reg,
        NamespaceError::UnknownRegistry { registry: reg_c_id }
    );
    assert_eq!(unknown_reg.class(), "unknown_registry");
}
