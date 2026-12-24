#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateError, TemplateImportError, TemplateSource, export_template, import_template,
    retained_entries, stripped_entries,
};

#[test]
fn export_template_strips_secrets_and_import_tracks_unresolved_programs() {
    let source = TemplateSource {
        programs: vec![ProgramIdentity {
            author: "aa".repeat(32),
            name: "chess".to_owned(),
            version: 1,
            content_hash: "bb".repeat(32),
        }],
        roles: vec![SourcedRole {
            definition: RoleDefinition {
                name: "player".to_owned(),
                description: "Can move pieces".to_owned(),
            },
            members: vec!["alice".to_owned()],
        }],
        credentials: vec![SourcedCredential {
            id: "api-key".to_owned(),
            secret: "super-secret".to_owned(),
        }],
        per_user_data: vec![SourcedUserDatum {
            owner: "alice".to_owned(),
            key: "theme".to_owned(),
            value: "dark".to_owned(),
        }],
        grants: vec!["grant-1".to_owned()],
        state: BTreeMap::from([("board".to_owned(), "initial".to_owned())]),
    };

    assert!(!stripped_entries(&source).is_empty());
    assert!(!retained_entries(&source).is_empty());

    let bundle = export_template(&source).unwrap();
    assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
    assert_eq!(bundle.manifest.roles.len(), 1);
    assert_eq!(
        bundle.manifest.state.get("board").map(String::as_str),
        Some("initial")
    );

    let imported = import_template(&bundle, "new-world", &[]).unwrap();
    assert_eq!(imported.world_id, "new-world");
    assert_eq!(imported.roles.len(), 1);
    assert!(imported.installs.is_empty());
    assert_eq!(imported.gaps.len(), 1);

    assert!(matches!(
        import_template(&bundle, "", &[]),
        Err(TemplateImportError::EmptyWorldId)
    ));
}

#[test]
fn export_template_rejects_empty_role_name() {
    let bad = TemplateSource {
        programs: Vec::new(),
        roles: vec![SourcedRole {
            definition: RoleDefinition {
                name: String::new(),
                description: String::new(),
            },
            members: Vec::new(),
        }],
        credentials: Vec::new(),
        per_user_data: Vec::new(),
        grants: Vec::new(),
        state: BTreeMap::new(),
    };
    assert_eq!(export_template(&bad), Err(TemplateError::EmptyRoleName));
}
