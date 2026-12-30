//! Audit and property-based tests for `id_worlds::world_template` (Refs #20785).
//!
//! Focuses on validation precedence, stripped-accounting edge cases,
//! multi-round `TemplateImport::resolve_gaps` atomicity, unreferenced-bundle
//! isolation, `template_source_from_journal` projection semantics, and
//! strict `serde(deny_unknown_fields)` decoding.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    AbiDescriptor, ProgramBundle, ProgramIdentity, ProgramSpec, export,
};
use id_worlds::world::{
    BundleProvenance, InstallPolicy, JournalEntry, ModuleProvenance, Participant, WorldEvent,
    WorldEventKind,
};
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateBundle, TemplateImportError, TemplateManifest, TemplateProjectionError, TemplateSource,
    UNRESOLVED_REFERENCE, export_template, import_template, template_source_from_journal,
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

fn created_entry(world_id: &str) -> JournalEntry {
    JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: 1,
    }
}

fn issued_entry(id: u64) -> JournalEntry {
    JournalEntry::Issued {
        participant: Participant {
            id,
            display_name: format!("member-{id}"),
        },
        digest: format!("{id:064x}"),
        scopes: 1,
        parent: None,
        expires_at: None,
        uses: None,
        used: 0,
        subject: Some(format!("acct-{id}")),
        issued_at: None,
    }
}

fn bundle_provenance(program: ProgramIdentity) -> ModuleProvenance {
    ModuleProvenance::Bundle(BundleProvenance {
        schema_version: 1,
        program,
        abi: AbiDescriptor::plaza_v1(),
        lineage: Vec::new(),
        licence: None,
        bundle_signature: "cd".repeat(64),
        release_manifest: None,
        release_proof_signature: None,
        module_signature: None,
        publisher_trust: None,
        capability_audit: None,
        policy: InstallPolicy::Pinned,
    })
}

fn installed_entry(module_hash: &str, provenance: Option<ModuleProvenance>) -> JournalEntry {
    JournalEntry::Committed {
        event: WorldEvent {
            sequence: 1,
            participant_id: 1,
            kind: WorldEventKind::ProgramInstalled {
                module_hash: module_hash.to_owned(),
                seed: 7,
                provenance,
                trust: None,
            },
        },
    }
}

fn checkpoint_entry(module_hash: &str, provenance: Option<ModuleProvenance>) -> JournalEntry {
    JournalEntry::Checkpoint {
        sequence: 2,
        module_hash: module_hash.to_owned(),
        seed: 7,
        provenance,
        execution_profile: None,
        caps_ceiling: None,
        schedules: None,
        kv: None,
        blobs: None,
        transfers: None,
        lease: None,
        snapshot: String::new(),
        events: Vec::new(),
        admin_history: None,
        open_presence: None,
    }
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

fn hex_hash_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{16,32}"
}

proptest! {
    #[test]
    fn prop_stripped_accounting_rejects_malformed_order_zero_leading_zero_and_unknown(
        world_id in ident_strategy(),
        positive in 1_u64..500_u64,
        bogus_cat in "[a-z]{3,8}",
    ) {
        prop_assume!(
            bogus_cat != "members"
                && bogus_cat != "credentials"
                && bogus_cat != "per-user-data"
                && bogus_cat != "grants"
        );

        let invalid_cases: Vec<Vec<String>> = vec![
            vec![format!("{bogus_cat}:{positive}")],
            vec!["members:0".to_owned()],
            vec!["grants:0".to_owned()],
            vec![format!("members:0{positive}")],
            vec![format!("credentials:+{positive}")],
            vec!["grants:1".to_owned(), "members:1".to_owned()],
            vec!["per-user-data:1".to_owned(), "credentials:1".to_owned()],
            vec!["members:1".to_owned(), "members:2".to_owned()],
            vec!["members".to_owned()],
            vec!["members:abc".to_owned()],
        ];

        for stripped in invalid_cases {
            let bundle = TemplateBundle {
                manifest: TemplateManifest {
                    format: TEMPLATE_FORMAT_VERSION,
                    programs: Vec::new(),
                    roles: Vec::new(),
                    state: BTreeMap::new(),
                    stripped,
                    retained: Vec::new(),
                },
            };
            let err = import_template(&bundle, &world_id, &[]);
            match err {
                Err(TemplateImportError::Accounting(_)) => {
                    if let Err(e) = import_template(&bundle, &world_id, &[]) {
                        prop_assert_eq!(e.check(), "accounting");
                    }
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected Accounting error, got {other:?}"
                    )));
                }
            }
        }
    }

    #[test]
    fn prop_import_validation_precedence_and_export_duplicate_asymmetry(
        role_name in ident_strategy(),
        bad_format in (0_u32..100_u32).prop_filter("non-current format", |f| *f != TEMPLATE_FORMAT_VERSION),
        prog_hash in hex_hash_strategy(),
        world_id in ident_strategy(),
    ) {
        // 1. Format check precedes EmptyWorldId and role/program checks.
        let bad_format_bundle = TemplateBundle {
            manifest: TemplateManifest {
                format: bad_format,
                programs: vec![ProgramIdentity {
                    author: "a".to_owned(),
                    name: "p".to_owned(),
                    version: 1,
                    content_hash: String::new(),
                }],
                roles: vec![RoleDefinition {
                    name: String::new(),
                    description: String::new(),
                }],
                state: BTreeMap::new(),
                stripped: Vec::new(),
                retained: Vec::new(),
            },
        };
        let format_err = import_template(&bad_format_bundle, "", &[]);
        prop_assert_eq!(
            format_err.as_ref().err().map(TemplateImportError::check),
            Some("format")
        );

        // 2. EmptyWorldId precedes EmptyRoleName.
        let mut empty_world_bundle = bad_format_bundle;
        empty_world_bundle.manifest.format = TEMPLATE_FORMAT_VERSION;
        let world_err = import_template(&empty_world_bundle, "", &[]);
        prop_assert_eq!(
            world_err.as_ref().err().map(TemplateImportError::check),
            Some("world_id")
        );

        // 3. Export currently permits duplicate roles, while import rejects them.
        let dup_role_source = TemplateSource {
            programs: Vec::new(),
            roles: vec![
                SourcedRole {
                    definition: RoleDefinition {
                        name: role_name.clone(),
                        description: "first".to_owned(),
                    },
                    members: Vec::new(),
                },
                SourcedRole {
                    definition: RoleDefinition {
                        name: role_name.clone(),
                        description: "second".to_owned(),
                    },
                    members: Vec::new(),
                },
            ],
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let exported_dup_role = export_template(&dup_role_source)
            .map_err(|err| TestCaseError::fail(format!("unexpected export failure: {err}")))?;
        let import_dup_role = import_template(&exported_dup_role, &world_id, &[]);
        prop_assert!(matches!(
            import_dup_role,
            Err(TemplateImportError::DuplicateRole { ref name }) if name == &role_name
        ), "expected DuplicateRole");

        // 4. Export currently permits duplicate program identities, while import rejects them.
        let dup_prog = ProgramIdentity {
            author: "author-a".to_owned(),
            name: "widget".to_owned(),
            version: 1,
            content_hash: prog_hash,
        };
        let dup_prog_source = TemplateSource {
            programs: vec![dup_prog.clone(), dup_prog],
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let exported_dup_prog = export_template(&dup_prog_source)
            .map_err(|err| TestCaseError::fail(format!("unexpected export failure: {err}")))?;
        let import_dup_prog = import_template(&exported_dup_prog, &world_id, &[]);
        prop_assert!(matches!(
            import_dup_prog,
            Err(TemplateImportError::DuplicateProgram { .. })
        ), "expected DuplicateProgram");
    }

    #[test]
    fn prop_resolve_gaps_transactional_atomicity_and_unreferenced_isolation(
        key_a in 1_u8..120_u8,
        key_b in 121_u8..240_u8,
        world_id in ident_strategy(),
        payload_a in prop::collection::vec(any::<u8>(), 4..24),
        payload_b in prop::collection::vec(any::<u8>(), 4..24),
        payload_extra in prop::collection::vec(any::<u8>(), 4..24),
    ) {
        let bundle_a = signed_bundle(key_a, "alpha", 1, &payload_a)
            .map_err(TestCaseError::fail)?;
        let bundle_b = signed_bundle(key_b, "beta", 2, &payload_b)
            .map_err(TestCaseError::fail)?;
        let extra = signed_bundle(250, "unreferenced", 9, &payload_extra)
            .map_err(TestCaseError::fail)?;

        let mut forged_payload = payload_b.clone();
        forged_payload.push(0xFF);
        let forged_b = signed_bundle(key_b, "beta", 2, &forged_payload)
            .map_err(TestCaseError::fail)?;

        let source = TemplateSource {
            programs: vec![bundle_a.identity(), bundle_b.identity()],
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let template = export_template(&source)
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;

        // Import with only an unreferenced bundle: must not leak into installs.
        let mut imported = import_template(&template, &world_id, std::slice::from_ref(&extra))
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert!(imported.installs.is_empty());
        prop_assert_eq!(imported.gaps.len(), 2);
        prop_assert_eq!(UNRESOLVED_REFERENCE, "template_reference_unresolved");

        // Passing valid bundle_a alongside forged_b must fail atomically without mutating state.
        let atomic_err = imported.resolve_gaps(&[bundle_a.clone(), forged_b]);
        prop_assert!(matches!(
            atomic_err,
            Err(TemplateImportError::ProvenanceViolation { .. })
        ), "expected ProvenanceViolation");
        prop_assert!(imported.installs.is_empty());
        prop_assert_eq!(imported.gaps.len(), 2);

        // Resolving with valid bundles plus unreferenced extra resolves exactly the 2 gaps.
        let resolved = imported
            .resolve_gaps(&[extra, bundle_a.clone(), bundle_b.clone()])
            .map_err(|err| TestCaseError::fail(format!("{err}")))?;
        prop_assert_eq!(resolved, 2);
        prop_assert!(imported.gaps.is_empty());
        prop_assert_eq!(imported.installs.len(), 2);

        let installed_ids: BTreeSet<String> = imported
            .installs
            .iter()
            .map(|b| b.identity().content_hash)
            .collect();
        prop_assert!(installed_ids.contains(&bundle_a.identity().content_hash));
        prop_assert!(installed_ids.contains(&bundle_b.identity().content_hash));
    }

    #[test]
    fn prop_journal_projection_role_overwrite_author_key_first_wins_and_kv_delete(
        world_id in ident_strategy(),
        first_author in hex_hash_strategy(),
        second_author in hex_hash_strategy(),
        kept_key in ident_strategy(),
        deleted_key in ident_strategy(),
        kept_val in ident_strategy(),
        deleted_val in ident_strategy(),
    ) {
        prop_assume!(kept_key != deleted_key);

        let entries = vec![
            created_entry(&world_id),
            issued_entry(1),
            JournalEntry::AuthorKeyBound {
                participant_id: 1,
                author: first_author.clone(),
            },
            JournalEntry::AuthorKeyBound {
                participant_id: 1,
                author: second_author,
            },
            JournalEntry::TemplateRolesSet {
                roles: vec![RoleDefinition {
                    name: "old-role".to_owned(),
                    description: "superseded".to_owned(),
                }],
            },
            JournalEntry::TemplateRolesSet {
                roles: vec![RoleDefinition {
                    name: "final-role".to_owned(),
                    description: "active".to_owned(),
                }],
            },
            JournalEntry::KvSet {
                key: kept_key.clone(),
                value: kept_val.clone(),
            },
            JournalEntry::KvSet {
                key: deleted_key.clone(),
                value: deleted_val,
            },
            JournalEntry::KvDeleted {
                key: deleted_key.clone(),
            },
        ];

        // Requesting the deleted key fails with UnknownStateKey.
        let err = template_source_from_journal(&entries, std::slice::from_ref(&deleted_key));
        prop_assert_eq!(
            err,
            Err(TemplateProjectionError::UnknownStateKey { key: deleted_key })
        );

        // Duplicate keep_state keys deduplicate cleanly; roles are last-wins; author_key is first-wins.
        let source = template_source_from_journal(&entries, &[kept_key.clone(), kept_key.clone()])
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(source.state.len(), 1);
        prop_assert_eq!(source.state.get(&kept_key), Some(&kept_val));
        prop_assert_eq!(source.roles.len(), 1);
        prop_assert_eq!(source.roles[0].definition.name.as_str(), "final-role");
        prop_assert!(source.roles[0].members.is_empty());
        prop_assert_eq!(source.per_user_data.len(), 1);
        prop_assert_eq!(source.per_user_data[0].value.as_str(), first_author.as_str());

        // Export strips credentials and per_user_data while retaining final-role and kept_key.
        let exported = export_template(&source)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(exported.manifest.roles.len(), 1);
        prop_assert!(exported.manifest.stripped.contains(&"credentials:1".to_owned()));
        prop_assert!(exported.manifest.stripped.contains(&"per-user-data:1".to_owned()));
    }

    #[test]
    fn prop_journal_projection_provenance_and_empty_checkpoint_clearing(
        world_id in ident_strategy(),
        mod_hash in hex_hash_strategy(),
        other_hash in hex_hash_strategy(),
    ) {
        prop_assume!(mod_hash != other_hash);

        // Missing Created header.
        let no_header = template_source_from_journal(&[], &[]);
        prop_assert_eq!(no_header, Err(TemplateProjectionError::MissingHeader));

        // Non-bundle provenance (Artifact) refused.
        let artifact_entries = vec![
            created_entry(&world_id),
            installed_entry(&mod_hash, Some(ModuleProvenance::Artifact)),
        ];
        prop_assert_eq!(
            template_source_from_journal(&artifact_entries, &[]),
            Err(TemplateProjectionError::ProgramNotFromBundle {
                module_hash: mod_hash.clone(),
            })
        );

        // Mismatched bundle content_hash refused.
        let mismatched_id = ProgramIdentity {
            author: "ab".repeat(32),
            name: "board".to_owned(),
            version: 1,
            content_hash: other_hash.clone(),
        };
        let mismatch_entries = vec![
            created_entry(&world_id),
            installed_entry(&mod_hash, Some(bundle_provenance(mismatched_id))),
        ];
        prop_assert_eq!(
            template_source_from_journal(&mismatch_entries, &[]),
            Err(TemplateProjectionError::ProvenanceMismatch {
                module_hash: mod_hash.clone(),
                bundle_hash: other_hash,
            })
        );

        // Empty-hash Checkpoint clears a previously installed program.
        let matching_id = ProgramIdentity {
            author: "ab".repeat(32),
            name: "board".to_owned(),
            version: 1,
            content_hash: mod_hash.clone(),
        };
        let cleared_entries = vec![
            created_entry(&world_id),
            installed_entry(&mod_hash, Some(bundle_provenance(matching_id.clone()))),
            checkpoint_entry("", None),
        ];
        let cleared = template_source_from_journal(&cleared_entries, &[])
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert!(cleared.programs.is_empty());

        // Matching bundle provenance projects cleanly and roundtrips through export + import.
        let valid_entries = vec![
            created_entry(&world_id),
            installed_entry(&mod_hash, Some(bundle_provenance(matching_id.clone()))),
        ];
        let projected = template_source_from_journal(&valid_entries, &[])
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&projected.programs, &vec![matching_id]);
        let exported = export_template(&projected)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let imported = import_template(&exported, &world_id, &[])
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(imported.gaps.len(), 1);
    }
}

#[test]
fn serde_deny_unknown_fields_rejects_extra_keys() -> Result<(), String> {
    let manifest_bad = serde_json::json!({
        "format": TEMPLATE_FORMAT_VERSION,
        "programs": [],
        "roles": [],
        "state": {},
        "stripped": [],
        "retained": [],
        "unexpected": true
    });
    if serde_json::from_value::<TemplateManifest>(manifest_bad).is_ok() {
        return Err("TemplateManifest accepted unknown field".to_owned());
    }

    let role_bad = serde_json::json!({
        "name": "editor",
        "description": "edits",
        "extra": 1
    });
    if serde_json::from_value::<RoleDefinition>(role_bad).is_ok() {
        return Err("RoleDefinition accepted unknown field".to_owned());
    }

    let cred_bad = serde_json::json!({
        "id": "k1",
        "secret": "s1",
        "extra": 1
    });
    if serde_json::from_value::<SourcedCredential>(cred_bad).is_ok() {
        return Err("SourcedCredential accepted unknown field".to_owned());
    }

    let datum_bad = serde_json::json!({
        "owner": "u1",
        "key": "k",
        "value": "v",
        "extra": 1
    });
    if serde_json::from_value::<SourcedUserDatum>(datum_bad).is_ok() {
        return Err("SourcedUserDatum accepted unknown field".to_owned());
    }

    Ok(())
}
