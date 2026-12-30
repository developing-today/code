//! Property-based tests for `id_worlds::world_template` export stripping,
//! manifest accounting validation, import refusal taxonomy, and gap tracking (#20785).

use std::collections::BTreeMap;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateBundle, TemplateError, TemplateImportError, TemplateSource, UNRESOLVED_REFERENCE,
    export_template, import_template, retained_entries, stripped_entries,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{2,14}"
}

fn hex_hash_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{16,32}"
}

fn program_identity_strategy(idx: u64) -> impl Strategy<Value = ProgramIdentity> {
    (hex_hash_strategy(), ident_strategy(), hex_hash_strategy()).prop_map(
        move |(author, name, content_hash)| ProgramIdentity {
            author,
            name: format!("{name}-{idx}"),
            version: idx + 1,
            content_hash,
        },
    )
}

proptest! {
    #[test]
    fn export_strips_identity_material_and_matches_accounting_roundtrip(
        role_count in 1_usize..=4,
        members_per_role in 1_usize..=3,
        cred_count in 1_usize..=3,
        datum_count in 1_usize..=3,
        grant_count in 1_usize..=3,
        state_val in ident_strategy(),
        prog0 in program_identity_strategy(0),
        prog1 in program_identity_strategy(1),
    ) {
        let mut roles = Vec::new();
        let mut secret_markers = Vec::new();
        for r_idx in 0..role_count {
            let mut members = Vec::new();
            for m_idx in 0..members_per_role {
                let marker = format!("MEMBER_SENTINEL_{r_idx}_{m_idx}");
                secret_markers.push(marker.clone());
                members.push(marker);
            }
            roles.push(SourcedRole {
                definition: RoleDefinition {
                    name: format!("role-{r_idx}"),
                    description: format!("purpose-{r_idx}"),
                },
                members,
            });
        }

        let mut credentials = Vec::new();
        for c_idx in 0..cred_count {
            let id = format!("CRED_ID_SENTINEL_{c_idx}");
            let secret = format!("CRED_SECRET_SENTINEL_{c_idx}");
            secret_markers.push(id.clone());
            secret_markers.push(secret.clone());
            credentials.push(SourcedCredential { id, secret });
        }

        let mut per_user_data = Vec::new();
        for d_idx in 0..datum_count {
            let owner = format!("OWNER_SENTINEL_{d_idx}");
            let key = format!("UKEY_SENTINEL_{d_idx}");
            let value = format!("UVAL_SENTINEL_{d_idx}");
            secret_markers.push(owner.clone());
            secret_markers.push(key.clone());
            secret_markers.push(value.clone());
            per_user_data.push(SourcedUserDatum { owner, key, value });
        }

        let mut grants = Vec::new();
        for g_idx in 0..grant_count {
            let grant = format!("GRANT_SENTINEL_{g_idx}");
            secret_markers.push(grant.clone());
            grants.push(grant);
        }

        let mut state = BTreeMap::new();
        state.insert("theme".to_owned(), state_val);

        let source = TemplateSource {
            programs: vec![prog0, prog1],
            roles,
            credentials,
            per_user_data,
            grants,
            state,
        };

        let bundle = export_template(&source)
            .map_err(|err| TestCaseError::fail(format!("export_template failed: {err}")))?;
        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(&bundle.manifest.stripped, &stripped_entries(&source));
        prop_assert_eq!(&bundle.manifest.retained, &retained_entries(&source));

        let serialized = serde_json::to_string(&bundle)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        for marker in &secret_markers {
            prop_assert!(!serialized.contains(marker));
        }

        let decoded: TemplateBundle = serde_json::from_str(&serialized)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, bundle);
    }

    #[test]
    fn export_rejects_empty_role_name_and_empty_program_hash(
        author in hex_hash_strategy(),
        prog_name in ident_strategy(),
    ) {
        let empty_role_src = TemplateSource {
            programs: Vec::new(),
            roles: vec![SourcedRole {
                definition: RoleDefinition {
                    name: String::new(),
                    description: "invalid".to_owned(),
                },
                members: Vec::new(),
            }],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        prop_assert_eq!(
            export_template(&empty_role_src),
            Err(TemplateError::EmptyRoleName)
        );

        let empty_hash_src = TemplateSource {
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
            export_template(&empty_hash_src),
            Err(TemplateError::EmptyProgramHash {
                program: format!("{author}/{prog_name}"),
            })
        );
    }

    #[test]
    fn import_rejects_bad_format_empty_world_id_duplicates_and_bad_accounting(
        bad_format in (TEMPLATE_FORMAT_VERSION + 1)..1000,
        world_id in ident_strategy(),
        role_name in ident_strategy(),
        prog in program_identity_strategy(0),
        state_val in ident_strategy(),
    ) {
        let mut state = BTreeMap::new();
        state.insert("greeting".to_owned(), state_val);
        let source = TemplateSource {
            programs: vec![prog.clone()],
            roles: vec![SourcedRole {
                definition: RoleDefinition {
                    name: role_name.clone(),
                    description: String::new(),
                },
                members: vec!["alice".to_owned()],
            }],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: vec!["grant-1".to_owned()],
            state,
        };
        let valid = export_template(&source)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;

        // Unsupported format
        let mut bad_fmt = valid.clone();
        bad_fmt.manifest.format = bad_format;
        let err = import_template(&bad_fmt, &world_id, &[])
            .err()
            .ok_or_else(|| TestCaseError::fail("expected UnsupportedFormat"))?;
        prop_assert_eq!(err.check(), "format");
        prop_assert!(matches!(
            err,
            TemplateImportError::UnsupportedFormat {
                found,
                supported: TEMPLATE_FORMAT_VERSION,
            } if found == bad_format
        ), "expected TemplateImportError::UnsupportedFormat");

        // Empty world_id
        let err = import_template(&valid, "", &[])
            .err()
            .ok_or_else(|| TestCaseError::fail("expected EmptyWorldId"))?;
        prop_assert_eq!(err.check(), "world_id");
        prop_assert_eq!(err, TemplateImportError::EmptyWorldId);

        // Duplicate role
        let mut dup_role = valid.clone();
        dup_role.manifest.roles.push(RoleDefinition {
            name: role_name.clone(),
            description: "dup".to_owned(),
        });
        let err = import_template(&dup_role, &world_id, &[])
            .err()
            .ok_or_else(|| TestCaseError::fail("expected DuplicateRole"))?;
        prop_assert_eq!(err.check(), "roles");
        prop_assert_eq!(err, TemplateImportError::DuplicateRole { name: role_name });

        // Duplicate program
        let mut dup_prog = valid.clone();
        dup_prog.manifest.programs.push(prog);
        let err = import_template(&dup_prog, &world_id, &[])
            .err()
            .ok_or_else(|| TestCaseError::fail("expected DuplicateProgram"))?;
        prop_assert_eq!(err.check(), "programs");
        prop_assert!(matches!(err, TemplateImportError::DuplicateProgram { .. }), "expected TemplateImportError::DuplicateProgram");

        // Mismatched retained accounting
        let mut bad_retained = valid.clone();
        bad_retained.manifest.retained.clear();
        let err = import_template(&bad_retained, &world_id, &[])
            .err()
            .ok_or_else(|| TestCaseError::fail("expected Accounting error for retained"))?;
        prop_assert_eq!(err.check(), "accounting");

        // Malformed stripped accounting shapes: zero, leading-zero, out-of-order, duplicate, unknown
        let bad_stripped_cases = [
            vec!["members:0".to_owned()],
            vec!["members:01".to_owned()],
            vec!["grants:1".to_owned(), "members:1".to_owned()],
            vec!["grants:1".to_owned(), "grants:2".to_owned()],
            vec!["unknown:1".to_owned()],
        ];
        for bad_stripped in bad_stripped_cases {
            let mut tampered = valid.clone();
            tampered.manifest.stripped = bad_stripped;
            let err = import_template(&tampered, &world_id, &[])
                .err()
                .ok_or_else(|| TestCaseError::fail("expected Accounting error for stripped"))?;
            prop_assert_eq!(err.check(), "accounting");
        }
    }

    #[test]
    fn import_records_unheld_programs_as_ordered_gaps_and_empty_resolve_is_noop(
        world_id in ident_strategy(),
        prog0 in program_identity_strategy(0),
        prog1 in program_identity_strategy(1),
        state_val in ident_strategy(),
    ) {
        let mut state = BTreeMap::new();
        state.insert("mode".to_owned(), state_val);
        let source = TemplateSource {
            programs: vec![prog0.clone(), prog1.clone()],
            roles: vec![SourcedRole {
                definition: RoleDefinition {
                    name: "editor".to_owned(),
                    description: "edits".to_owned(),
                },
                members: vec!["bob".to_owned()],
            }],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: state.clone(),
        };
        let bundle = export_template(&source)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;

        let mut imported = import_template(&bundle, &world_id, &[])
            .map_err(|err| TestCaseError::fail(format!("import failed: {err}")))?;
        prop_assert_eq!(UNRESOLVED_REFERENCE, "template_reference_unresolved");
        prop_assert_eq!(&imported.world_id, &world_id);
        prop_assert_eq!(&imported.state, &state);
        prop_assert!(imported.installs.is_empty());
        prop_assert_eq!(&imported.gaps, &vec![prog0, prog1]);

        let resolved = imported
            .resolve_gaps(&[])
            .map_err(|err| TestCaseError::fail(format!("resolve_gaps failed: {err}")))?;
        prop_assert_eq!(resolved, 0);
        prop_assert_eq!(imported.gaps.len(), 2);
    }
}
