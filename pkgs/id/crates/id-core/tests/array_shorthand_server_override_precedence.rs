#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_address::ArrayAddress;
use id_core::array_shorthand::{ShorthandConfig, ShorthandPolicy};
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, SUPPORTED_SCHEMA_VERSION, Token,
};

fn array_def(name: &str) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Array,
        handler: Token::new("handler", "h").unwrap(),
        encoding_profile: Token::new("encoding_profile", "enc").unwrap(),
        read_policy: Token::new("read_policy", "pub").unwrap(),
        write_policy: Token::new("write_policy", "own").unwrap(),
        shorthand_policy: Token::new("shorthand_policy", "cfg").unwrap(),
        schema_version: SUPPORTED_SCHEMA_VERSION,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

#[test]
fn server_override_applies_only_to_matching_server_and_falls_back_when_cleared() {
    let mut cfg = ShorthandConfig::new();
    let srv_a = RegistryId::server("srv-a").unwrap();
    let srv_b = RegistryId::server("srv-b").unwrap();
    let def = array_def("files");

    cfg.set_namespace_default(def.namespace.clone(), ShorthandPolicy::new(1));
    assert_eq!(
        cfg.set_server_override(
            srv_a.clone(),
            def.namespace.clone(),
            ShorthandPolicy::new(3)
        ),
        None
    );

    assert_eq!(
        cfg.expand(&srv_a, &def, "doc").unwrap(),
        ArrayAddress::new(vec![None, None, None, Some(b"doc".to_vec())])
    );
    assert_eq!(
        cfg.expand(&srv_b, &def, "doc").unwrap(),
        ArrayAddress::new(vec![None, Some(b"doc".to_vec())])
    );

    assert_eq!(
        cfg.clear_server_override(&srv_a, &def.namespace),
        Some(ShorthandPolicy::new(3))
    );
    assert_eq!(
        cfg.expand(&srv_a, &def, "doc").unwrap(),
        ArrayAddress::new(vec![None, Some(b"doc".to_vec())])
    );
}
