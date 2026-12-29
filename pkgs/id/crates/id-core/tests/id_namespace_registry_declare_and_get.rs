#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::{
    CoreType, DeclarationError, Encoding, HandlerId, NamespaceDeclaration, NamespaceRegistry,
    NamespaceRules, ServerAuthority,
};

fn decl(name: &str, handler: &str) -> NamespaceDeclaration {
    NamespaceDeclaration::new(
        name,
        CoreType::Hierarchical,
        HandlerId(handler.to_owned()),
        Encoding::Text,
        NamespaceRules::default(),
    )
    .unwrap()
}

#[test]
fn declare_and_case_insensitive_get_and_duplicate_rejection() {
    let auth = ServerAuthority::parse("server.example").unwrap();
    let mut reg = NamespaceRegistry::new(auth.clone());
    assert_eq!(reg.server(), &auth);
    assert!(reg.get("docs").is_none());

    reg.declare(decl("Docs", "files")).unwrap();
    assert_eq!(
        reg.get("docs").unwrap().handler(),
        &HandlerId("files".to_owned())
    );
    assert_eq!(reg.get("DOCS").unwrap().name(), "docs");

    let err = reg.declare(decl("docs", "wiki")).unwrap_err();
    assert_eq!(err, DeclarationError::Duplicate("docs".to_owned()));
    assert_eq!(
        reg.get("docs").unwrap().handler(),
        &HandlerId("files".to_owned())
    );
}
