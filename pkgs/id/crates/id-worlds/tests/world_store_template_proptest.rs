//! Property-based tests for `world_template` stripping/import validation and
//! `world_store` journal I/O invariants (`id-worlds`, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world::JournalEntry;
use id_worlds::world_store::{{FileJournal, world_bound_to_partition}};
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateError, TemplateImportError, TemplateSource, export_template, import_template,
    retained_entries, stripped_entries,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}".prop_map(String::from)
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{16}".prop_map(String::from)
}

fn arb_program_identity() -> impl Strategy<Value = ProgramIdentity> {
    (arb_hex_hash(), arb_slug(), 1_u64..=100, arb_hex_hash()).prop_map(
        |(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        },
    )
}

proptest! {
    #[test]
    fn export_template_strips_all_identity_material_and_accounts_counts(
        role_names in prop::collection::btree_set(arb_slug(), 0..=5),
        programs in prop::collection::vec(arb_program_identity(), 0..=4),
        member_count in 0_usize..=4,
        cred_count in 0_usize..=4,
        datum_count in 0_usize..=4,
        grant_count in 0_usize..=4,
        state in prop::collection::btree_map(arb_slug(), arb_slug(), 0..=4),
    ) {
        let mut forbidden_tokens = Vec::new();
        let mut roles = Vec::new();
        for (idx, name) in role_names.into_iter().enumerate() {
            let mut members = Vec::new();
            for m in 0..member_count {
                let tok = format!("SECRET_MEMBER_{idx}_{m}");
                forbidden_tokens.push(tok.clone());
                members.push(tok);
            }
            roles.push(SourcedRole {
                definition: RoleDefinition {
                    name,
                    description: format!("role-{idx}"),
                },
                members,
            });
        }

        let mut credentials = Vec::new();
        for c in 0..cred_count {
            let id = format!("SECRET_CRED_ID_{c}");
            let secret = format!("SECRET_CRED_VAL_{c}");
            forbidden_tokens.push(id.clone());
            forbidden_tokens.push(secret.clone());
            credentials.push(SourcedCredential { id, secret });
        }

        let mut per_user_data = Vec::new();
        for d in 0..datum_count {
            let owner = format!("SECRET_OWNER_{d}");
            let key = format!("SECRET_UKEY_{d}");
            let value = format!("SECRET_UVAL_{d}");
            forbidden_tokens.push(owner.clone());
            forbidden_tokens.push(key.clone());
            forbidden_tokens.push(value.clone());
            per_user_data.push(SourcedUserDatum { owner, key, value });
        }

        let mut grants = Vec::new();
        for g in 0..grant_count {
            let grant = format!("SECRET_GRANT_{g}");
            forbidden_tokens.push(grant.clone());
            grants.push(grant);
        }

        let source = TemplateSource {
            programs: programs.clone(),
            roles,
            credentials,
            per_user_data,
            grants,
            state: state.clone(),
        };

        let bundle = match export_template(&source) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("export failed: {err}"))),
        };

        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(&bundle.manifest.programs, &programs);
        prop_assert_eq!(&bundle.manifest.state, &state);
        prop_assert_eq!(&bundle.manifest.stripped, &stripped_entries(&source));
        prop_assert_eq!(&bundle.manifest.retained, &retained_entries(&source));

        // Serialized bundle must never contain any stripped identity token.
        let serialized = match serde_json::to_string(&bundle) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("bundle serialize failed: {err}"))),
        };
        for tok in &forbidden_tokens {
            prop_assert!(!serialized.contains(tok), "leaked stripped token {tok}");
        }
    }

    #[test]
    fn export_template_rejects_empty_role_name_and_empty_program_hash(
        author in arb_hex_hash(),
        prog_name in arb_slug(),
    ) {
        let bad_role = TemplateSource {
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
        prop_assert_eq!(export_template(&bad_role), Err(TemplateError::EmptyRoleName));

        let bad_prog = TemplateSource {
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
            export_template(&bad_prog),
            Err(TemplateError::EmptyProgramHash {
                program: format!("{author}/{prog_name}"),
            })
        );
    }

    #[test]
    fn import_template_roundtrip_and_validation_refusals(
        world_id in arb_slug(),
        role_names in prop::collection::btree_set(arb_slug(), 1..=4),
        raw_programs in prop::collection::vec(arb_program_identity(), 1..=4),
        state in prop::collection::btree_map(arb_slug(), arb_slug(), 0..=4),
        bad_format_offset in 1_u32..=100,
    ) {
        // Deduplicate programs for the valid baseline.
        let mut seen = BTreeSet::new();
        let mut unique_programs = Vec::new();
        for p in raw_programs {
            let key = (p.author.clone(), p.name.clone(), p.version, p.content_hash.clone());
            if seen.insert(key) {
                unique_programs.push(p);
            }
        }

        let roles: Vec<SourcedRole> = role_names
            .iter()
            .map(|name| SourcedRole {
                definition: RoleDefinition {
                    name: name.clone(),
                    description: "desc".to_owned(),
                },
                members: vec!["alice".to_owned()],
            })
            .collect();

        let source = TemplateSource {
            programs: unique_programs.clone(),
            roles,
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: state.clone(),
        };
        let bundle = match export_template(&source) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("export failed: {err}"))),
        };

        // Valid import with no held bundles records every program as a gap.
        let imported = match import_template(&bundle, &world_id, &[]) {
            Ok(imp) => imp,
            Err(err) => return Err(TestCaseError::fail(format!("import failed: {err}"))),
        };
        prop_assert_eq!(imported.world_id.as_str(), world_id.as_str());
        prop_assert!(imported.installs.is_empty());
        prop_assert_eq!(imported.gaps, unique_programs);
        prop_assert_eq!(imported.state, state);

        // Empty world_id is refused.
        prop_assert_eq!(
            import_template(&bundle, "", &[]).err(),
            Some(TemplateImportError::EmptyWorldId)
        );

        // Unsupported format is refused.
        let mut bad_fmt = bundle.clone();
        bad_fmt.manifest.format = TEMPLATE_FORMAT_VERSION.saturating_add(bad_format_offset);
        prop_assert!(matches!(
            import_template(&bad_fmt, &world_id, &[]),
            Err(TemplateImportError::UnsupportedFormat { .. })
        ), "expected Err");

        // Duplicate role is refused.
        let mut dup_role = bundle.clone();
        if let Some(first) = dup_role.manifest.roles.first().cloned() {
            dup_role.manifest.roles.push(first);
            prop_assert!(matches!(
                import_template(&dup_role, &world_id, &[]),
                Err(TemplateImportError::DuplicateRole { .. })
            ), "expected Err");
        }

        // Duplicate program is refused.
        let mut dup_prog = bundle.clone();
        if let Some(first) = dup_prog.manifest.programs.first().cloned() {
            dup_prog.manifest.programs.push(first);
            prop_assert!(matches!(
                import_template(&dup_prog, &world_id, &[]),
                Err(TemplateImportError::DuplicateProgram { .. })
            ), "expected Err");
        }

        // Tampered retained accounting is refused.
        let mut bad_retained = bundle.clone();
        bad_retained.manifest.retained.push("tampered: 99".to_owned());
        prop_assert!(matches!(
            import_template(&bad_retained, &world_id, &[]),
            Err(TemplateImportError::Accounting(_))
        ));
    }

    #[test]
    fn file_journal_open_creates_header_and_reopens_idempotently(
        world_id in arb_slug(),
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        let path = dir.path().join("journal.jsonl");

        let (journal1, entries1) = match FileJournal::open(&path, &world_id) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("first open failed: {err}"))),
        };
        prop_assert_eq!(journal1.unsynced_appends(), 0);
        prop_assert_eq!(entries1.len(), 1);
        prop_assert!(matches!(
            entries1.first(),
            Some(JournalEntry::Created { world_id: wid, .. }) if wid == &world_id
        ), "expected Some");
        drop(journal1);

        let (journal2, entries2) = match FileJournal::open(&path, &world_id) {
            Ok(pair) => pair,
            Err(err) => return Err(TestCaseError::fail(format!("reopen failed: {err}"))),
        };
        prop_assert_eq!(journal2.unsynced_appends(), 0);
        prop_assert_eq!(entries2.len(), 1);
        prop_assert!(matches!(
            entries2.first(),
            Some(JournalEntry::Created { world_id: wid, .. }) if wid == &world_id
        ), "expected Some");
    }

    #[test]
    fn world_bound_to_partition_false_on_empty_dir(
        world_id in arb_slug(),
        jurisdiction in arb_slug(),
    ) {
        let dir = match tempdir() {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("tempdir failed: {err}"))),
        };
        prop_assert!(!world_bound_to_partition(dir.path(), &world_id, &jurisdiction));
    }
}
