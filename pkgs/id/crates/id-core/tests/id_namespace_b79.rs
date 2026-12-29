#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_core::id_namespace::{
    Access, CoreType, DeclarationError, Encoding, HandlerId, NamespaceDeclaration, NamespacePath,
    NamespaceRegistry, NamespaceRules, ResolveError, ServerAuthority,
};
use id_core::id_uri::IdUri;

#[test]
fn namespace_registry_declares_and_selects_matching_uri() {
    let server = ServerAuthority::parse("example.test").unwrap();
    let mut reg = NamespaceRegistry::new(server.clone());
    assert_eq!(reg.server(), &server);

    let rules = NamespaceRules {
        resolve: Access::Anyone,
        write: Access::Policy("writers".to_owned()),
        case_sensitive_paths: true,
        query_params: BTreeSet::from(["v".to_owned()]),
        max_url_len: Some(256),
    };
    let decl = NamespaceDeclaration::new(
        "docs",
        CoreType::Hierarchical,
        HandlerId("docs-handler".to_owned()),
        Encoding::Text,
        rules,
    )
    .unwrap();
    assert_eq!(decl.name(), "docs");
    assert_eq!(decl.encoding(), &Encoding::Text);

    reg.declare(decl.clone()).unwrap();
    assert!(matches!(
        reg.declare(decl),
        Err(DeclarationError::Duplicate(_))
    ));
    assert!(reg.get("docs").is_some());

    let uri = IdUri::parse("id://example.test/docs/guide/intro?v=1").unwrap();
    let sel = reg.select(&uri).unwrap();
    assert_eq!(sel.handler.0, "docs-handler");
    assert_eq!(
        sel.path,
        NamespacePath::Text(vec!["guide".to_owned(), "intro".to_owned()])
    );
    assert_eq!(sel.query, vec![("v".to_owned(), "1".to_owned())]);

    let bad_query = IdUri::parse("id://example.test/docs/guide?undeclared=1").unwrap();
    assert!(matches!(
        reg.select(&bad_query),
        Err(ResolveError::UndeclaredQueryParameter { .. })
    ));

    let wrong_host = IdUri::parse("id://other.test/docs/guide").unwrap();
    assert!(matches!(
        reg.select(&wrong_host),
        Err(ResolveError::WrongServer { .. })
    ));
}
