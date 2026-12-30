#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::{
    CoreType, Encoding, HandlerId, NamespaceDeclaration, NamespaceRegistry, NamespaceRules,
    ResolveError, ServerAuthority,
};
use id_core::id_uri::IdUri;

#[test]
fn max_url_len_excludes_fragment_and_rejects_excess_bytes() {
    let base = IdUri::parse("id://h/docs/abc").unwrap();
    let exact_len = base.without_fragment().to_string().len();

    let mut reg = NamespaceRegistry::new(ServerAuthority::parse("h").unwrap());
    reg.declare(
        NamespaceDeclaration::new(
            "docs",
            CoreType::Hierarchical,
            HandlerId("files".to_owned()),
            Encoding::Text,
            NamespaceRules {
                max_url_len: Some(exact_len),
                ..NamespaceRules::default()
            },
        )
        .unwrap(),
    )
    .unwrap();

    let with_long_fragment = IdUri::parse("id://h/docs/abc#very-long-client-fragment").unwrap();
    assert!(reg.select(&with_long_fragment).is_ok());

    let one_over = IdUri::parse("id://h/docs/abcd").unwrap();
    assert_eq!(
        reg.select(&one_over),
        Err(ResolveError::TooLong {
            namespace: "docs".to_owned(),
            len: exact_len + 1,
            max: exact_len,
        })
    );
}
