#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::{
    CoreType, DeclarationError, Encoding, HandlerId, NamespaceDeclaration, NamespaceRules,
};

#[test]
fn valid_namespace_names_are_lowercased() {
    let decl = NamespaceDeclaration::new(
        "My-Docs-2",
        CoreType::Hierarchical,
        HandlerId("files".to_owned()),
        Encoding::Text,
        NamespaceRules::default(),
    )
    .unwrap();
    assert_eq!(decl.name(), "my-docs-2");
    assert_eq!(decl.core_type(), &CoreType::Hierarchical);
    assert_eq!(decl.handler(), &HandlerId("files".to_owned()));
    assert_eq!(decl.encoding(), &Encoding::Text);
}

#[test]
fn invalid_namespace_names_are_rejected_with_bad_name() {
    for bad in [
        "", "1docs", "-docs", "my_docs", "docs.v1", "docs/sub", "café",
    ] {
        let err = NamespaceDeclaration::new(
            bad,
            CoreType::Hash,
            HandlerId("h".to_owned()),
            Encoding::B64,
            NamespaceRules::default(),
        )
        .unwrap_err();
        assert_eq!(err, DeclarationError::BadName(bad.to_owned()));
    }
}
