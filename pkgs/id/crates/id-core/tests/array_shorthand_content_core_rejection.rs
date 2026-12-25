#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::array_shorthand::{ShorthandConfig, ShorthandError, ShorthandPolicy};
use id_core::namespace_definition::{
    CoreKind, NamespaceDefinition, NamespaceId, RegistryId, SUPPORTED_SCHEMA_VERSION, Token,
};

fn content_def(name: &str) -> NamespaceDefinition {
    NamespaceDefinition {
        namespace: NamespaceId::new(name).unwrap(),
        core: CoreKind::Content,
        handler: Token::new("handler", "blobs").unwrap(),
        encoding_profile: Token::new("encoding_profile", "raw").unwrap(),
        read_policy: Token::new("read_policy", "pub").unwrap(),
        write_policy: Token::new("write_policy", "own").unwrap(),
        shorthand_policy: Token::new("shorthand_policy", "none").unwrap(),
        schema_version: SUPPORTED_SCHEMA_VERSION,
        store_profile: Token::new("store_profile", "redb").unwrap(),
    }
}

#[test]
fn content_core_namespace_is_refused_with_or_without_configured_policy() {
    let mut cfg = ShorthandConfig::new();
    let srv = RegistryId::server("srv-1").unwrap();
    let def = content_def("blobs");

    // Without any policy configured, core check still rejects as ShorthandRequiresArrayCore.
    assert_eq!(
        cfg.expand(&srv, &def, "anything"),
        Err(ShorthandError::ShorthandRequiresArrayCore {
            namespace: def.namespace.clone(),
        })
    );

    // Even with a default and server override configured, content core is refused.
    cfg.set_namespace_default(def.namespace.clone(), ShorthandPolicy::new(0));
    cfg.set_server_override(srv.clone(), def.namespace.clone(), ShorthandPolicy::new(2));
    assert_eq!(
        cfg.expand(&srv, &def, "anything"),
        Err(ShorthandError::ShorthandRequiresArrayCore {
            namespace: def.namespace,
        })
    );
}
