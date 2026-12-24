#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::id_namespace::{
    CoreType, Encoding, HandlerId, NamespaceDeclaration, NamespaceRegistry, NamespaceRules,
    ResolveError, ServerAuthority,
};
use id_core::id_uri::IdUri;

#[test]
fn wrong_server_checked_before_unknown_namespace() {
    let server = ServerAuthority::parse("alpha.example:443").unwrap();
    let mut reg = NamespaceRegistry::new(server.clone());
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

    let wrong_host = IdUri::parse("id://beta.example:443/missing/x").unwrap();
    assert_eq!(
        reg.select(&wrong_host),
        Err(ResolveError::WrongServer {
            url: ServerAuthority::parse("beta.example:443").unwrap(),
            this: server.clone(),
        })
    );

    let wrong_port = IdUri::parse("id://alpha.example/docs/x").unwrap();
    assert!(matches!(
        reg.select(&wrong_port),
        Err(ResolveError::WrongServer { .. })
    ));

    let missing_ns = IdUri::parse("id://alpha.example:443/missing/x").unwrap();
    assert_eq!(
        reg.select(&missing_ns),
        Err(ResolveError::UnknownNamespace {
            namespace: "missing".to_owned(),
            server,
        })
    );
}
