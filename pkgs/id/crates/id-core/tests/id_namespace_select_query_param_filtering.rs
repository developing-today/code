#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_core::id_namespace::{
    CoreType, Encoding, HandlerId, NamespaceDeclaration, NamespaceRegistry, NamespaceRules,
    ResolveError, ServerAuthority,
};
use id_core::id_uri::IdUri;

#[test]
fn declared_query_params_preserve_order_and_undeclared_fail() {
    let mut reg = NamespaceRegistry::new(ServerAuthority::parse("h").unwrap());
    reg.declare(
        NamespaceDeclaration::new(
            "docs",
            CoreType::Hierarchical,
            HandlerId("files".to_owned()),
            Encoding::Text,
            NamespaceRules {
                query_params: BTreeSet::from(["rev".to_owned(), "raw".to_owned()]),
                ..NamespaceRules::default()
            },
        )
        .unwrap(),
    )
    .unwrap();

    let ok = reg
        .select(&IdUri::parse("id://h/docs/a?raw&rev=2&rev=3").unwrap())
        .unwrap();
    assert_eq!(
        ok.query,
        vec![
            ("raw".to_owned(), String::new()),
            ("rev".to_owned(), "2".to_owned()),
            ("rev".to_owned(), "3".to_owned()),
        ]
    );

    let err = reg
        .select(&IdUri::parse("id://h/docs/a?rev=2&typo=1").unwrap())
        .unwrap_err();
    assert_eq!(
        err,
        ResolveError::UndeclaredQueryParameter {
            namespace: "docs".to_owned(),
            param: "typo".to_owned(),
        }
    );
}
