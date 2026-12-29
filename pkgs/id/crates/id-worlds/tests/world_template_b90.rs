//! Integration tests for `id_worlds::world_template` export and secret
//! stripping (`Refs #20792`, `Refs #20785`).
//!
//! ABI drift audit note: this suite exercises host-side template export in
//! `pkgs/id/crates/id-worlds/src/world_template.rs`
//! (`TEMPLATE_FORMAT_VERSION = 1`, `UNRESOLVED_REFERENCE`, `export_template`,
//! `retained_entries`, `stripped_entries`). It operates strictly on the Rust
//! host layer above the Wasm32 guest ABI defined in
//! `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, and
//! `pkgs/id/crates/id-worlds/src/sandbox.rs`, with no guest FFI or Roc
//! platform binding drift.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateError, TemplateSource, UNRESOLVED_REFERENCE, export_template, retained_entries,
    stripped_entries,
};

fn sample_source() -> TemplateSource {
    let mut state = BTreeMap::new();
    state.insert("theme".to_owned(), "dark".to_owned());

    TemplateSource {
        programs: Vec::new(),
        roles: vec![SourcedRole {
            definition: RoleDefinition {
                name: "editor".to_owned(),
                description: "Can edit shared docs".to_owned(),
            },
            members: vec!["alice".to_owned()],
        }],
        credentials: vec![SourcedCredential {
            id: "tok-1".to_owned(),
            secret: "super-secret".to_owned(),
        }],
        per_user_data: vec![SourcedUserDatum {
            owner: "alice".to_owned(),
            key: "draft".to_owned(),
            value: "private".to_owned(),
        }],
        grants: vec!["grant-1".to_owned()],
        state,
    }
}

#[test]
fn template_constants_and_strip_retain_reports() {
    assert_eq!(TEMPLATE_FORMAT_VERSION, 1);
    assert_eq!(UNRESOLVED_REFERENCE, "template_reference_unresolved");

    let src = sample_source();
    let stripped = stripped_entries(&src);
    let retained = retained_entries(&src);
    assert!(!stripped.is_empty());
    assert!(!retained.is_empty());
}

#[test]
fn export_template_keeps_roles_and_state_while_stripping_secrets() {
    let src = sample_source();
    let bundle = export_template(&src).unwrap();
    assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
    assert_eq!(bundle.manifest.roles.len(), 1);
    assert_eq!(bundle.manifest.roles[0].name, "editor");
    assert_eq!(
        bundle.manifest.state.get("theme").map(String::as_str),
        Some("dark")
    );
    assert!(!bundle.manifest.stripped.is_empty());
}

#[test]
fn export_template_rejects_empty_role_name() {
    let mut src = sample_source();
    src.roles[0].definition.name = String::new();
    let err = export_template(&src).unwrap_err();
    assert!(matches!(err, TemplateError::EmptyRoleName));
}
