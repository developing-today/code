#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::id_namespace::{
    CoreType, Encoding, HandlerId, NamespaceDeclaration, NamespaceRegistry, NamespaceRules,
    ServerAuthority,
};
use id_core::id_uri::IdUri;

#[test]
fn query_values_decode_utf8_and_preserve_non_utf8_escapes() {
    let mut reg = NamespaceRegistry::new(ServerAuthority::parse("h").unwrap());
    reg.declare(
        NamespaceDeclaration::new(
            "docs",
            CoreType::Hierarchical,
            HandlerId("files".to_owned()),
            Encoding::Text,
            NamespaceRules {
                query_params: BTreeSet::from(["q".to_owned(), "bin".to_owned()]),
                ..NamespaceRules::default()
            },
        )
        .unwrap(),
    )
    .unwrap();

    let sel = reg
        .select(&IdUri::parse("id://h/docs/x?q=hello%20world&bin=%FF%FE").unwrap())
        .unwrap();
    assert_eq!(
        sel.query,
        vec![
            ("q".to_owned(), "hello world".to_owned()),
            ("bin".to_owned(), "%FF%FE".to_owned()),
        ]
    );
}
