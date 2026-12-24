#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::{
    CoreType, Encoding, HandlerId, NamespaceDeclaration, NamespaceRegistry, NamespaceRules,
    ResolveError, ServerAuthority,
};
use id_core::id_uri::IdUri;

#[test]
fn extension_encoding_returns_unsupported_encoding_without_affecting_siblings() {
    let mut reg = NamespaceRegistry::new(ServerAuthority::parse("h").unwrap());
    reg.declare(
        NamespaceDeclaration::new(
            "custom",
            CoreType::Extension("cid-v1".to_owned()),
            HandlerId("ext".to_owned()),
            Encoding::Extension("base32".to_owned()),
            NamespaceRules::default(),
        )
        .unwrap(),
    )
    .unwrap();
    reg.declare(
        NamespaceDeclaration::new(
            "docs",
            CoreType::Hierarchical,
            HandlerId("files".to_owned()),
            Encoding::Text,
            NamespaceRules::default(),
        )
        .unwrap(),
    )
    .unwrap();

    assert_eq!(
        reg.select(&IdUri::parse("id://h/custom/abc").unwrap()),
        Err(ResolveError::UnsupportedEncoding {
            namespace: "custom".to_owned(),
            encoding: Encoding::Extension("base32".to_owned()),
        })
    );
    assert!(
        reg.select(&IdUri::parse("id://h/docs/abc").unwrap())
            .is_ok()
    );
}
