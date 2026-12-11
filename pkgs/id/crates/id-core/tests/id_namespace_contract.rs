#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::id_namespace::{
    Access, CoreType, Encoding, HandlerId, NamespaceDeclaration, NamespaceRegistry, NamespaceRules,
    ServerAuthority,
};

#[test]
fn namespace_declaration_lowercases_name_and_rejects_invalid_names() {
    let decl = NamespaceDeclaration::new(
        "Docs-V1",
        CoreType::Hierarchical,
        HandlerId("docs.handler".to_owned()),
        Encoding::Text,
        NamespaceRules::default(),
    )
    .expect("valid namespace declaration");

    assert_eq!(decl.name(), "docs-v1");
    assert_eq!(decl.core_type(), &CoreType::Hierarchical);
    assert_eq!(decl.handler(), &HandlerId("docs.handler".to_owned()));
    assert_eq!(decl.encoding(), &Encoding::Text);
    assert_eq!(decl.rules().resolve, Access::Anyone);

    assert!(
        NamespaceDeclaration::new(
            "1bad",
            CoreType::Hash,
            HandlerId("h".to_owned()),
            Encoding::B64,
            NamespaceRules::default(),
        )
        .is_err()
    );
}

#[test]
fn namespace_registry_declares_and_rejects_duplicate() {
    let authority = ServerAuthority::parse("example.test").expect("valid authority");
    let mut reg = NamespaceRegistry::new(authority.clone());
    assert_eq!(reg.server(), &authority);

    let decl = NamespaceDeclaration::new(
        "notes",
        CoreType::Hierarchical,
        HandlerId("notes.handler".to_owned()),
        Encoding::Text,
        NamespaceRules::default(),
    )
    .expect("valid decl");

    reg.declare(decl.clone()).expect("first declare");
    assert_eq!(reg.get("notes"), Some(&decl));
    assert!(reg.declare(decl).is_err());
}
