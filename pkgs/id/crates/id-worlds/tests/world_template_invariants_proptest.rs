//! Property-based invariants for `id_worlds::world_template`.
//!
//! Additive integration suite covering D5 identity-stripping invariants,
//! `export_template` / `import_template` round-trips, accounting checks, and
//! refusal error codes without modifying production code.
//!
//! Refs #20785

use std::collections::BTreeMap;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateBundle, TemplateError, TemplateImportError, TemplateSource, export_template,
    import_template, retained_entries, stripped_entries,
};
use proptest::prelude::*;

fn arb_source() -> impl Strategy<Value = TemplateSource> {
    (
        prop::collection::vec("[a-z0-9]{1,8}", 0..4),
        prop::collection::vec(
            ("[a-z]{2,8}", prop::collection::vec("[a-z0-9]{2,8}", 0..4)),
            0..4,
        ),
        prop::collection::vec(("[a-z0-9]{2,8}", "[a-z0-9]{4,12}"), 0..4),
        prop::collection::vec(("[a-z0-9]{2,8}", "[a-z0-9]{2,8}", "[a-z0-9]{2,8}"), 0..4),
        prop::collection::vec("[a-z0-9]{3,10}", 0..4),
        prop::collection::btree_map("[a-z_]{1,8}", "[a-z0-9]{1,12}", 0..6),
    )
        .prop_map(
            |(prog_names, role_pairs, creds, user_data, grants, state)| {
                let programs = prog_names
                    .into_iter()
                    .enumerate()
                    .map(|(i, name)| ProgramIdentity {
                        author: "author-hex".to_owned(),
                        name: format!("{name}-{i}"),
                        version: u64::try_from(i).unwrap_or(0).saturating_add(1),
                        content_hash: format!("hash-{i}"),
                    })
                    .collect();
                let roles = role_pairs
                    .into_iter()
                    .enumerate()
                    .map(|(i, (name, members))| SourcedRole {
                        definition: RoleDefinition {
                            name: format!("{name}-{i}"),
                            description: "role".to_owned(),
                        },
                        members,
                    })
                    .collect();
                let credentials = creds
                    .into_iter()
                    .map(|(id, secret)| SourcedCredential { id, secret })
                    .collect();
                let per_user_data = user_data
                    .into_iter()
                    .map(|(owner, key, value)| SourcedUserDatum { owner, key, value })
                    .collect();
                TemplateSource {
                    programs,
                    roles,
                    credentials,
                    per_user_data,
                    grants,
                    state,
                }
            },
        )
}

proptest! {
    #[test]
    fn export_strips_identity_material_and_round_trips_json(source in arb_source()) {
        let bundle = match export_template(&source) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "export failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(bundle.manifest.roles.len(), source.roles.len());
        prop_assert_eq!(bundle.manifest.programs.len(), source.programs.len());
        prop_assert_eq!(&bundle.manifest.state, &source.state);
        prop_assert_eq!(&bundle.manifest.stripped, &stripped_entries(&source));
        prop_assert_eq!(&bundle.manifest.retained, &retained_entries(&source));

        let encoded = match serde_json::to_string(&bundle) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "serialize failed: {err}");
                return Ok(());
            }
        };
        let decoded: TemplateBundle = match serde_json::from_str(&encoded) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "deserialize failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded, bundle);
    }

    #[test]
    fn import_creates_world_with_gaps_when_no_bundles_held(
        source in arb_source(),
        world_id in "[a-z0-9_-]{1,16}",
    ) {
        let bundle = match export_template(&source) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "export failed: {err}");
                return Ok(());
            }
        };
        let imported = match import_template(&bundle, &world_id, &[]) {
            Ok(imp) => imp,
            Err(err) => {
                prop_assert!(false, "import failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(imported.world_id, world_id);
        prop_assert!(imported.installs.is_empty());
        prop_assert_eq!(imported.gaps.len(), source.programs.len());
        prop_assert_eq!(imported.roles.len(), source.roles.len());
        prop_assert_eq!(imported.state, source.state);
    }

    #[test]
    fn export_rejects_empty_role_name_and_empty_program_hash(
        author in "[a-z0-9]{1,8}",
        name in "[a-z0-9]{1,8}",
    ) {
        let bad_role = TemplateSource {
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
        prop_assert_eq!(export_template(&bad_role), Err(TemplateError::EmptyRoleName));

        let bad_prog = TemplateSource {
            programs: vec![ProgramIdentity {
                author,
                name,
                version: 1,
                content_hash: String::new(),
            }],
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        prop_assert!(
            matches!(export_template(&bad_prog), Err(TemplateError::EmptyProgramHash { .. })),
            "expected EmptyProgramHash"
        );
    }

    #[test]
    fn import_rejects_unsupported_format_and_empty_world_id(
        extra in 1_u32..50,
    ) {
        let source = TemplateSource {
            programs: Vec::new(),
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let mut bundle = match export_template(&source) {
            Ok(b) => b,
            Err(err) => {
                prop_assert!(false, "export failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(matches!(import_template(&bundle, "", &[]), Err(TemplateImportError::EmptyWorldId)));

        bundle.manifest.format = TEMPLATE_FORMAT_VERSION.saturating_add(extra);
        let err = import_template(&bundle, "fresh-world", &[]);
        prop_assert!(
            matches!(err, Err(TemplateImportError::UnsupportedFormat { .. })),
            "expected UnsupportedFormat"
        );
        if let Err(e) = err {
            prop_assert_eq!(e.check(), "format");
        }
    }
}
