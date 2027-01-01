//! Edge-case property-based tests for `id_worlds::world_template` (Refs #20785).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramIdentity, ProgramSpec, export};
use id_worlds::world::JournalEntry;
use id_worlds::world_template::{
    RoleDefinition, SourcedRole, TemplateError, TemplateImportError, TemplateProjectionError,
    TemplateSource, export_template, import_template, template_source_from_journal,
};
use proptest::prelude::*;

fn signed_bundle(
    key_byte: u8,
    name: &str,
    version: u64,
    payload: &[u8],
) -> Result<ProgramBundle, String> {
    let key = SigningKey::from_bytes(&[key_byte; 32]);
    let spec = ProgramSpec {
        name,
        version,
        licence: None,
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    };
    export(payload.to_vec(), spec, &key).map_err(|err| format!("{err}"))
}

fn token_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `export_template` only rejects empty role names and empty program hashes,
    /// whereas `import_template` additionally refuses duplicate role names and
    /// duplicate program references with stable check labels.
    #[test]
    fn prop_export_allows_duplicates_that_import_refuses_with_stable_check_names(
        role_name in token_strategy(),
        desc_a in "[a-z ]{0,16}",
        desc_b in "[a-z ]{0,16}",
        prog_name in token_strategy(),
        version in 1_u64..1000,
        world_id in token_strategy(),
    ) {
        // Empty role name is rejected at export time.
        let empty_role_src = TemplateSource {
            programs: Vec::new(),
            roles: vec![SourcedRole {
                definition: RoleDefinition {
                    name: String::new(),
                    description: desc_a.clone(),
                },
                members: Vec::new(),
            }],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        prop_assert_eq!(export_template(&empty_role_src), Err(TemplateError::EmptyRoleName));

        // Empty program hash is rejected at export time.
        let empty_hash_src = TemplateSource {
            programs: vec![ProgramIdentity {
                author: "author-a".to_owned(),
                name: prog_name.clone(),
                version,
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
                program: format!("author-a/{prog_name}"),
            })
        );

        // Duplicate role names export cleanly, then import refuses with DuplicateRole.
        let dup_role_src = TemplateSource {
            programs: Vec::new(),
            roles: vec![
                SourcedRole {
                    definition: RoleDefinition {
                        name: role_name.clone(),
                        description: desc_a,
                    },
                    members: vec!["alice".to_owned()],
                },
                SourcedRole {
                    definition: RoleDefinition {
                        name: role_name.clone(),
                        description: desc_b,
                    },
                    members: vec!["bob".to_owned()],
                },
            ],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let dup_role_bundle =
            export_template(&dup_role_src).map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let dup_role_err = import_template(&dup_role_bundle, &world_id, &[]);
        // matches! hoisted out of prop_assert!: struct-variant patterns contain
        // braces that prop_assert!'s format-string capture misparses.
        let dup_role_matches = matches!(
            &dup_role_err,
            Err(TemplateImportError::DuplicateRole { name }) if name == &role_name
        );
        prop_assert!(dup_role_matches);
        if let Err(err) = dup_role_err {
            prop_assert_eq!(err.check(), "roles");
        }

        // Duplicate program references export cleanly, then import refuses with DuplicateProgram.
        let payload = format!("\0asm\x01\0\0\0{prog_name}-{version}");
        let bundle = signed_bundle(23, &prog_name, version, payload.as_bytes())
            .map_err(TestCaseError::fail)?;
        let id = bundle.identity();
        let dup_prog_src = TemplateSource {
            programs: vec![id.clone(), id],
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let dup_prog_bundle =
            export_template(&dup_prog_src).map_err(|err| TestCaseError::fail(format!("{err}")))?;
        let dup_prog_err = import_template(&dup_prog_bundle, &world_id, &[bundle]);
        let dup_prog_matches = matches!(
            &dup_prog_err,
            Err(TemplateImportError::DuplicateProgram { .. })
        );
        prop_assert!(dup_prog_matches);
        if let Err(err) = dup_prog_err {
            prop_assert_eq!(err.check(), "programs");
        }
    }

    /// `import_template` rejects non-canonical `manifest.stripped` entries:
    /// zero counts, leading zeros, leading `+`, swapped order, duplicates,
    /// unknown categories, missing colon, and `u64` overflow.
    #[test]
    fn prop_check_stripped_rejects_non_canonical_counts_order_and_duplicates(
        world_id in token_strategy(),
        count in 1_u64..1000,
        variant in 0_u8..8,
    ) {
        let base_src = TemplateSource {
            programs: Vec::new(),
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let mut template =
            export_template(&base_src).map_err(|err| TestCaseError::fail(format!("{err}")))?;

        template.manifest.stripped = match variant {
            0 => vec!["members:0".to_owned()],
            1 => vec![format!("members:0{count}")],
            2 => vec![format!("credentials:+{count}")],
            3 => vec![format!("grants:{count}"), format!("members:{count}")],
            4 => vec![format!("grants:{count}"), format!("grants:{count}")],
            5 => vec![format!("unknown-cat:{count}")],
            6 => vec![format!("members-{count}")],
            _ => vec!["per-user-data:18446744073709551616".to_owned()],
        };

        let result = import_template(&template, &world_id, &[]);
        prop_assert!(matches!(result, Err(TemplateImportError::Accounting(_))));
        if let Err(err) = result {
            prop_assert_eq!(err.check(), "accounting");
        }
    }

    /// `TemplateImport::resolve_gaps` is atomic on `ProvenanceViolation`: if a
    /// later gap conflicts with a same-channel/same-version held bundle carrying
    /// a different content hash, neither `gaps` nor `installs` is mutated.
    /// Supplying unrelated bundles returns `Ok(0)` without changing state.
    #[test]
    fn prop_resolve_gaps_is_atomic_on_provenance_violation_and_idempotent_when_unrelated(
        name_a in token_strategy(),
        name_b in token_strategy(),
        version in 1_u64..500,
        world_id in token_strategy(),
    ) {
        prop_assume!(name_a != name_b);
        let payload_a = format!("\0asm\x01\0\0\0a-{name_a}-{version}");
        let payload_b1 = format!("\0asm\x01\0\0\0b1-{name_b}-{version}");
        let payload_b2 = format!("\0asm\x01\0\0\0b2-{name_b}-{version}-tampered");
        let payload_unrelated = format!("\0asm\x01\0\0\0unrelated-{version}");

        let bundle_a = signed_bundle(31, &name_a, version, payload_a.as_bytes())
            .map_err(TestCaseError::fail)?;
        let bundle_b_expected = signed_bundle(31, &name_b, version, payload_b1.as_bytes())
            .map_err(TestCaseError::fail)?;
        let bundle_b_conflict = signed_bundle(31, &name_b, version, payload_b2.as_bytes())
            .map_err(TestCaseError::fail)?;
        let bundle_unrelated = signed_bundle(41, "other-app", version, payload_unrelated.as_bytes())
            .map_err(TestCaseError::fail)?;

        let src = TemplateSource {
            programs: vec![bundle_a.identity(), bundle_b_expected.identity()],
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let template =
            export_template(&src).map_err(|err| TestCaseError::fail(format!("{err}")))?;

        let mut imported = import_template(&template, &world_id, &[])
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert_eq!(imported.gaps.len(), 2);
        prop_assert!(imported.installs.is_empty());

        // Unrelated held bundle resolves 0 gaps and mutates nothing.
        let resolved_none = imported
            .resolve_gaps(&[bundle_unrelated])
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert_eq!(resolved_none, 0);
        prop_assert_eq!(imported.gaps.len(), 2);
        prop_assert!(imported.installs.is_empty());

        // Bundle A matches gap 0, but bundle B conflicts on gap 1 -> atomic error.
        let gaps_before = imported.gaps.clone();
        let conflict = imported.resolve_gaps(&[bundle_a.clone(), bundle_b_conflict]);
        let conflict_matches = matches!(
            &conflict,
            Err(TemplateImportError::ProvenanceViolation { template_hash, held_hash, .. })
            if template_hash != held_hash
        );
        prop_assert!(conflict_matches);
        if let Err(err) = conflict {
            prop_assert_eq!(err.check(), "provenance_violation");
        }
        prop_assert_eq!(&imported.gaps, &gaps_before);
        prop_assert!(imported.installs.is_empty());

        // Providing the genuine pair resolves both gaps cleanly.
        let resolved_both = imported
            .resolve_gaps(&[bundle_a, bundle_b_expected])
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert_eq!(resolved_both, 2);
        prop_assert!(imported.gaps.is_empty());
        prop_assert_eq!(imported.installs.len(), 2);
    }

    /// `template_source_from_journal` rejects missing `Created` headers, drops
    /// deleted `kv` keys and revoked portal/schedule grants, and applies
    /// last-write-wins semantics to `TemplateRolesSet`.
    #[test]
    fn prop_journal_projection_handles_kv_delete_grant_revocation_and_template_roles_override(
        world_id in token_strategy(),
        kept_key in token_strategy(),
        kept_val in "[a-z0-9_]{1,16}",
        deleted_key in token_strategy(),
        peer_live in token_strategy(),
        peer_revoked in token_strategy(),
        role_first in token_strategy(),
        role_final in token_strategy(),
    ) {
        prop_assume!(kept_key != deleted_key);
        prop_assume!(peer_live != peer_revoked);

        // Missing Created header is refused.
        let no_header = vec![JournalEntry::KvSet {
            key: kept_key.clone(),
            value: kept_val.clone(),
        }];
        prop_assert_eq!(
            template_source_from_journal(&no_header, &[]),
            Err(TemplateProjectionError::MissingHeader)
        );

        let entries = vec![
            JournalEntry::Created {
                world_id,
                version: 1,
            },
            JournalEntry::KvSet {
                key: kept_key.clone(),
                value: kept_val.clone(),
            },
            JournalEntry::KvSet {
                key: deleted_key.clone(),
                value: "ephemeral".to_owned(),
            },
            JournalEntry::KvDeleted {
                key: deleted_key.clone(),
            },
            JournalEntry::PortalGrantSet {
                peer: peer_live.clone(),
                granted: true,
            },
            JournalEntry::PortalGrantSet {
                peer: peer_revoked.clone(),
                granted: true,
            },
            JournalEntry::PortalGrantSet {
                peer: peer_revoked.clone(),
                granted: false,
            },
            JournalEntry::ScheduleGrantSet {
                peer: peer_live.clone(),
                send: false,
                receive: true,
            },
            JournalEntry::ScheduleGrantSet {
                peer: peer_revoked.clone(),
                send: true,
                receive: false,
            },
            JournalEntry::ScheduleGrantSet {
                peer: peer_revoked,
                send: false,
                receive: false,
            },
            JournalEntry::TemplateRolesSet {
                roles: vec![RoleDefinition {
                    name: role_first,
                    description: "old".to_owned(),
                }],
            },
            JournalEntry::TemplateRolesSet {
                roles: vec![RoleDefinition {
                    name: role_final.clone(),
                    description: "final".to_owned(),
                }],
            },
        ];

        // Requesting the deleted kv key fails with UnknownStateKey.
        prop_assert_eq!(
            template_source_from_journal(&entries, std::slice::from_ref(&deleted_key)),
            Err(TemplateProjectionError::UnknownStateKey { key: deleted_key })
        );

        // Requesting the surviving key projects exact state, live grants only, and final roles.
        let source = template_source_from_journal(&entries, std::slice::from_ref(&kept_key))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert_eq!(source.state.get(&kept_key), Some(&kept_val));
        prop_assert_eq!(source.state.len(), 1);
        prop_assert_eq!(
            source.grants,
            vec![
                format!("portal:{peer_live}"),
                format!("schedule:{peer_live}"),
            ]
        );
        prop_assert_eq!(source.roles.len(), 1);
        prop_assert_eq!(&source.roles[0].definition.name, &role_final);
        prop_assert!(source.roles[0].members.is_empty());
    }
}
