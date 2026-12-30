//! ABI drift audit (2026-12-28T20:11:12Z, base a1583d1e9f37): pure Rust
//! integration test suite exercising pkgs/id/crates/id-core/src/id_namespace.rs
//! with zero FFI symbols, host shims, or Roc platform bindings; no drift against
//! pkgs/id/examples/roc-world/ABI.md, pkgs/id/examples/roc-web-wasm/ABI.md, or
//! pkgs/id/examples/roc-stdio/platform.roc. (Refs #20792, Refs #20785)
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
