//! Property-based tests for `id_worlds::world_template` export/import
//! stripping, accounting validation, and JSON round-trip invariants.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateBundle, TemplateError, TemplateImportError, TemplateSource, export_template,
    import_template, retained_entries, stripped_entries,
};
use proptest::prelude::*;

fn ident_str() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn hex64_str() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn build_valid_source(
    role_names: Vec<String>,
    members_per_role: Vec<Vec<String>>,
    cred_count: usize,
    user_datum_count: usize,
    grant_count: usize,
    program_hashes: Vec<String>,
    state: BTreeMap<String, String>,
) -> TemplateSource {
    let mut seen_roles = std::collections::BTreeSet::new();
    let mut roles = Vec::new();
    for (idx, name) in role_names.into_iter().enumerate() {
        if seen_roles.insert(name.clone()) {
            let members = members_per_role
                .get(idx)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(|m| format!("SECRET_MEMBER_{m}"))
                .collect();
            roles.push(SourcedRole {
                definition: RoleDefinition {
                    name,
                    description: format!("role-{idx}"),
                },
                members,
            });
        }
    }

    let credentials = (0..cred_count)
        .map(|i| SourcedCredential {
            id: format!("SECRET_CRED_ID_{i}"),
            secret: format!("SECRET_CRED_VAL_{i}"),
        })
        .collect();

    let per_user_data = (0..user_datum_count)
        .map(|i| SourcedUserDatum {
            owner: format!("SECRET_OWNER_{i}"),
            key: format!("SECRET_UKEY_{i}"),
            value: format!("SECRET_UVAL_{i}"),
        })
        .collect();

    let grants = (0..grant_count)
        .map(|i| format!("SECRET_GRANT_{i}"))
        .collect();

    let mut seen_hashes = std::collections::BTreeSet::new();
    let mut programs = Vec::new();
    for (idx, content_hash) in program_hashes.into_iter().enumerate() {
        if seen_hashes.insert(content_hash.clone()) {
            let ver = u64::try_from(idx).unwrap_or(0).saturating_add(1);
            programs.push(ProgramIdentity {
                author: format!("author{idx}"),
                name: format!("prog{idx}"),
                version: ver,
                content_hash,
            });
        }
    }

    TemplateSource {
        programs,
        roles,
        credentials,
        per_user_data,
        grants,
        state,
    }
}

proptest! {
    #[test]
    fn export_strips_all_identity_material_and_imports_cleanly(
        role_names in prop::collection::vec(ident_str(), 0..6),
        members_per_role in prop::collection::vec(prop::collection::vec(ident_str(), 0..4), 0..6),
        cred_count in 0usize..5,
        user_datum_count in 0usize..5,
        grant_count in 0usize..5,
        program_hashes in prop::collection::vec(hex64_str(), 0..5),
        state in prop::collection::btree_map(ident_str(), ident_str(), 0..6),
        world_id in ident_str(),
    ) {
        let source = build_valid_source(
            role_names,
            members_per_role,
            cred_count,
            user_datum_count,
            grant_count,
            program_hashes,
            state,
        );

        let Ok(bundle) = export_template(&source) else {
            return Err(TestCaseError::fail("export_template failed on valid source"));
        };

        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(&bundle.manifest.stripped, &stripped_entries(&source));
        prop_assert_eq!(&bundle.manifest.retained, &retained_entries(&source));
        prop_assert_eq!(bundle.manifest.roles.len(), source.roles.len());
        prop_assert_eq!(&bundle.manifest.programs, &source.programs);
        prop_assert_eq!(&bundle.manifest.state, &source.state);

        let Ok(json) = serde_json::to_string(&bundle) else {
            return Err(TestCaseError::fail("serialize TemplateBundle failed"));
        };
        for forbidden in [
            "SECRET_MEMBER_",
            "SECRET_CRED_ID_",
            "SECRET_CRED_VAL_",
            "SECRET_OWNER_",
            "SECRET_UKEY_",
            "SECRET_UVAL_",
            "SECRET_GRANT_",
        ] {
            prop_assert!(!json.contains(forbidden), "leaked marker: {forbidden}");
        }

        let Ok(decoded) = serde_json::from_str::<TemplateBundle>(&json) else {
            return Err(TestCaseError::fail("deserialize TemplateBundle failed"));
        };
        prop_assert_eq!(&decoded, &bundle);

        let Ok(imported) = import_template(&decoded, &world_id, &[]) else {
            return Err(TestCaseError::fail("import_template failed on exported bundle"));
        };
        prop_assert_eq!(imported.world_id, world_id);
        prop_assert_eq!(imported.roles, bundle.manifest.roles);
        prop_assert_eq!(imported.state, bundle.manifest.state);
        prop_assert!(imported.installs.is_empty());
        prop_assert_eq!(imported.gaps, bundle.manifest.programs);
    }

    #[test]
    fn export_refuses_empty_role_name_and_empty_program_hash(
        author in ident_str(),
        prog_name in ident_str(),
    ) {
        let bad_role_source = TemplateSource {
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
        prop_assert_eq!(
            export_template(&bad_role_source),
            Err(TemplateError::EmptyRoleName)
        );

        let bad_prog_source = TemplateSource {
            programs: vec![ProgramIdentity {
                author: author.clone(),
                name: prog_name.clone(),
                version: 1,
                content_hash: String::new(),
            }],
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        prop_assert_eq!(
            export_template(&bad_prog_source),
            Err(TemplateError::EmptyProgramHash {
                program: format!("{author}/{prog_name}"),
            })
        );
    }

    #[test]
    fn import_refuses_bad_format_empty_world_id_and_duplicate_roles(
        bad_format in (TEMPLATE_FORMAT_VERSION + 1)..100u32,
        role_name in ident_str(),
        world_id in ident_str(),
    ) {
        let base_source = TemplateSource {
            programs: Vec::new(),
            roles: vec![SourcedRole {
                definition: RoleDefinition {
                    name: role_name.clone(),
                    description: String::new(),
                },
                members: Vec::new(),
            }],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let Ok(mut bundle) = export_template(&base_source) else {
            return Err(TestCaseError::fail("base export failed"));
        };

        // Empty world_id check
        match import_template(&bundle, "", &[]) {
            Err(err @ TemplateImportError::EmptyWorldId) => {
                prop_assert_eq!(err.check(), "world_id");
            }
            other => return Err(TestCaseError::fail(format!("expected EmptyWorldId, got {other:?}"))),
        }

        // Unsupported format check
        bundle.manifest.format = bad_format;
        match import_template(&bundle, &world_id, &[]) {
            Err(err @ TemplateImportError::UnsupportedFormat { .. }) => {
                prop_assert_eq!(err.check(), "format");
            }
            other => return Err(TestCaseError::fail(format!("expected UnsupportedFormat, got {other:?}"))),
        }

        // Duplicate role check (export_template allows duplicates; import_template refuses)
        let dup_source = TemplateSource {
            programs: Vec::new(),
            roles: vec![
                SourcedRole {
                    definition: RoleDefinition {
                        name: role_name.clone(),
                        description: String::new(),
                    },
                    members: Vec::new(),
                },
                SourcedRole {
                    definition: RoleDefinition {
                        name: role_name.clone(),
                        description: String::new(),
                    },
                    members: Vec::new(),
                },
            ],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let Ok(dup_bundle) = export_template(&dup_source) else {
            return Err(TestCaseError::fail("dup role export failed"));
        };
        match import_template(&dup_bundle, &world_id, &[]) {
            Err(err @ TemplateImportError::DuplicateRole { .. }) => {
                prop_assert_eq!(err.check(), "roles");
            }
            other => return Err(TestCaseError::fail(format!("expected DuplicateRole, got {other:?}"))),
        }
    }

    #[test]
    fn import_refuses_tampered_retained_and_stripped_accounting(
        world_id in ident_str(),
        bogus_tag in "[a-z]{3,10}",
        count in 1u64..100,
    ) {
        let source = TemplateSource {
            programs: Vec::new(),
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: vec!["g1".to_owned()],
            state: BTreeMap::new(),
        };
        let Ok(base) = export_template(&source) else {
            return Err(TestCaseError::fail("base export failed"));
        };

        // Tampered retained list
        let mut bad_retained = base.clone();
        bad_retained.manifest.retained.push(format!("roles:{count}"));
        match import_template(&bad_retained, &world_id, &[]) {
            Err(err @ TemplateImportError::Accounting(_)) => {
                prop_assert_eq!(err.check(), "accounting");
            }
            other => return Err(TestCaseError::fail(format!("expected Accounting, got {other:?}"))),
        }

        // Zero-count stripped entry
        let mut zero_stripped = base.clone();
        zero_stripped.manifest.stripped = vec!["grants:0".to_owned()];
        match import_template(&zero_stripped, &world_id, &[]) {
            Err(err @ TemplateImportError::Accounting(_)) => {
                prop_assert_eq!(err.check(), "accounting");
            }
            other => return Err(TestCaseError::fail(format!("expected Accounting for zero count, got {other:?}"))),
        }

        // Out-of-order stripped categories
        let mut ooo_stripped = base.clone();
        ooo_stripped.manifest.stripped = vec![format!("grants:{count}"), format!("members:{count}")];
        match import_template(&ooo_stripped, &world_id, &[]) {
            Err(err @ TemplateImportError::Accounting(_)) => {
                prop_assert_eq!(err.check(), "accounting");
            }
            other => return Err(TestCaseError::fail(format!("expected Accounting for out-of-order, got {other:?}"))),
        }

        // Unknown category
        let mut unknown_stripped = base;
        unknown_stripped.manifest.stripped = vec![format!("unknown_{bogus_tag}:{count}")];
        match import_template(&unknown_stripped, &world_id, &[]) {
            Err(err @ TemplateImportError::Accounting(_)) => {
                prop_assert_eq!(err.check(), "accounting");
            }
            other => return Err(TestCaseError::fail(format!("expected Accounting for unknown, got {other:?}"))),
        }
    }
}
