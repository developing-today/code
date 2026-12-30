#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::{
    CoreType, Encoding, HandlerId, NamespaceDeclaration, NamespacePath, NamespaceRegistry,
    NamespaceRules, ResolveError, ServerAuthority,
};
use id_core::id_uri::IdUri;

#[test]
fn text_case_sensitivity_and_invalid_utf8_segment_handling() {
    let mut reg = NamespaceRegistry::new(ServerAuthority::parse("h").unwrap());
    reg.declare(
        NamespaceDeclaration::new(
            "exact",
            CoreType::Hierarchical,
            HandlerId("a".to_owned()),
            Encoding::Text,
            NamespaceRules::default(),
        )
        .unwrap(),
    )
    .unwrap();
    reg.declare(
        NamespaceDeclaration::new(
            "fold",
            CoreType::Hierarchical,
            HandlerId("b".to_owned()),
            Encoding::Text,
            NamespaceRules {
                case_sensitive_paths: false,
                ..NamespaceRules::default()
            },
        )
        .unwrap(),
    )
    .unwrap();

    let exact = reg
        .select(&IdUri::parse("id://h/exact/ReadMe/V2").unwrap())
        .unwrap();
    assert_eq!(
        exact.path,
        NamespacePath::Text(vec!["ReadMe".to_owned(), "V2".to_owned()])
    );

    let folded = reg
        .select(&IdUri::parse("id://h/fold/ReadMe/V2").unwrap())
        .unwrap();
    assert_eq!(
        folded.path,
        NamespacePath::Text(vec!["readme".to_owned(), "v2".to_owned()])
    );

    let bad_utf8 = IdUri::parse("id://h/exact/ok/%FF").unwrap();
    assert_eq!(
        reg.select(&bad_utf8),
        Err(ResolveError::BadSegment {
            index: 1,
            encoding: Encoding::Text,
        })
    );
}
