//! Property-based tests for `id_worlds::world_template` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramIdentity, ProgramSpec, export};
use id_worlds::world::JournalEntry;
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateBundle, TemplateError, TemplateImportError, TemplateProjectionError, TemplateSource,
    export_template, import_template, retained_entries, stripped_entries,
    template_source_from_journal,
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
    export(payload.to_vec(), spec, &key).map_err(|e| format!("{e}"))
}

fn non_empty_token() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn secret_token() -> impl Strategy<Value = String> {
    "sec_[a-z0-9]{6,14}"
}

fn unique_roles_strategy() -> impl Strategy<Value = Vec<SourcedRole>> {
    prop::collection::btree_map(
        non_empty_token(),
        ("[a-z ]{0,16}", prop::collection::vec(secret_token(), 0..4)),
        0..5,
    )
    .prop_map(|map| {
        map.into_iter()
            .map(|(name, (description, members))| SourcedRole {
                definition: RoleDefinition { name, description },
                members,
            })
            .collect()
    })
}

fn credentials_strategy() -> impl Strategy<Value = Vec<SourcedCredential>> {
    prop::collection::vec((secret_token(), secret_token()), 0..5).prop_map(|items| {
        items
            .into_iter()
            .map(|(id, secret)| SourcedCredential { id, secret })
            .collect()
    })
}

fn user_data_strategy() -> impl Strategy<Value = Vec<SourcedUserDatum>> {
    prop::collection::vec((secret_token(), secret_token(), secret_token()), 0..5).prop_map(
        |items| {
            items
                .into_iter()
                .map(|(owner, key, value)| SourcedUserDatum { owner, key, value })
                .collect()
        },
    )
}

fn state_strategy() -> impl Strategy<Value = BTreeMap<String, String>> {
    prop::collection::btree_map("[a-z][a-z0-9_]{1,10}", "[a-z0-9_]{1,12}", 0..5)
}

proptest! {
    #[test]
    fn prop_export_strips_all_identity_material_and_accounts_accurately(
        roles in unique_roles_strategy(),
        credentials in credentials_strategy(),
        per_user_data in user_data_strategy(),
        grants in prop::collection::vec(secret_token(), 0..5),
        state in state_strategy(),
        prog_count in 0usize..4,
    ) {
        let mut programs = Vec::new();
        for idx in 0..prog_count {
            let payload = format!("\0asm\x01\0\0\0prog-{idx}");
            let b = signed_bundle(11, &format!("prog-{idx}"), (idx as u64) + 1, payload.as_bytes())
                .map_err(TestCaseError::fail)?;
            programs.push(b.identity());
        }

        let source = TemplateSource {
            programs: programs.clone(),
            roles: roles.clone(),
            credentials: credentials.clone(),
            per_user_data: per_user_data.clone(),
            grants: grants.clone(),
            state: state.clone(),
        };

        let bundle = export_template(&source).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(&bundle.manifest.programs, &programs);
        prop_assert_eq!(&bundle.manifest.state, &state);
        prop_assert_eq!(bundle.manifest.roles.len(), roles.len());
        prop_assert_eq!(&bundle.manifest.stripped, &stripped_entries(&source));
        prop_assert_eq!(&bundle.manifest.retained, &retained_entries(&source));

        // JSON wire round-trip preserves TemplateBundle identically.
        let wire = serde_json::to_vec(&bundle).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let decoded: TemplateBundle =
            serde_json::from_slice(&wire).map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&decoded, &bundle);

        // No stripped identity string leaks into retained fields.
        let mut forbidden = BTreeSet::new();
        for role in &roles {
            for member in &role.members {
                forbidden.insert(member.as_str());
            }
        }
        for cred in &credentials {
            forbidden.insert(cred.id.as_str());
            forbidden.insert(cred.secret.as_str());
        }
        for datum in &per_user_data {
            forbidden.insert(datum.owner.as_str());
            forbidden.insert(datum.key.as_str());
            forbidden.insert(datum.value.as_str());
        }
        for grant in &grants {
            forbidden.insert(grant.as_str());
        }

        for role in &decoded.manifest.roles {
            prop_assert!(!forbidden.contains(role.name.as_str()));
            prop_assert!(!forbidden.contains(role.description.as_str()));
        }
        for (k, v) in &decoded.manifest.state {
            prop_assert!(!forbidden.contains(k.as_str()));
            prop_assert!(!forbidden.contains(v.as_str()));
        }
    }

    #[test]
    fn prop_export_import_roundtrip_partitions_installs_and_gaps(
        held_mask in prop::collection::vec(any::<bool>(), 1..5),
        roles in unique_roles_strategy(),
        state in state_strategy(),
        world_id in non_empty_token(),
    ) {
        let mut all_bundles = Vec::new();
        for (idx, _) in held_mask.iter().enumerate() {
            let payload = format!("\0asm\x01\0\0\0world-prog-{idx}");
            let b = signed_bundle(17, &format!("app-{idx}"), (idx as u64) + 1, payload.as_bytes())
                .map_err(TestCaseError::fail)?;
            all_bundles.push(b);
        }

        let source = TemplateSource {
            programs: all_bundles.iter().map(ProgramBundle::identity).collect(),
            roles: roles.clone(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: state.clone(),
        };
        let template = export_template(&source).map_err(|e| TestCaseError::fail(format!("{e}")))?;

        let mut initial_held = Vec::new();
        let mut missing_held = Vec::new();
        for (bundle, is_held) in all_bundles.iter().zip(held_mask.iter()) {
            if *is_held {
                initial_held.push(bundle.clone());
            } else {
                missing_held.push(bundle.clone());
            }
        }

        let mut imported = import_template(&template, &world_id, &initial_held)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&imported.world_id, &world_id);
        prop_assert_eq!(&imported.state, &state);
        prop_assert_eq!(imported.roles.len(), roles.len());
        prop_assert_eq!(imported.installs.len(), initial_held.len());
        prop_assert_eq!(imported.gaps.len(), missing_held.len());

        let resolved = imported
            .resolve_gaps(&missing_held)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(resolved, missing_held.len());
        prop_assert!(imported.gaps.is_empty());
        prop_assert_eq!(imported.installs.len(), all_bundles.len());

        let expected_ids: BTreeSet<String> = all_bundles
            .iter()
            .map(|b| b.identity().content_hash)
            .collect();
        let actual_ids: BTreeSet<String> = imported
            .installs
            .iter()
            .map(|b| b.identity().content_hash)
            .collect();
        prop_assert_eq!(actual_ids, expected_ids);
    }

    #[test]
    fn prop_import_rejects_bad_format_and_tampered_accounting(
        bad_format in (2u32..1000u32),
        world_id in non_empty_token(),
        state in state_strategy(),
    ) {
        let source = TemplateSource {
            programs: Vec::new(),
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state,
        };
        let mut bundle = export_template(&source).map_err(|e| TestCaseError::fail(format!("{e}")))?;

        // Empty world_id rejected at world_id check.
        let empty_world = import_template(&bundle, "", &[]);
        prop_assert!(matches!(empty_world, Err(TemplateImportError::EmptyWorldId)));
        if let Err(err) = empty_world {
            prop_assert_eq!(err.check(), "world_id");
        }

        // Unsupported format rejected at format check.
        let mut wrong_fmt = bundle.clone();
        wrong_fmt.manifest.format = bad_format;
        let fmt_res = import_template(&wrong_fmt, &world_id, &[]);
        prop_assert!(matches!(
            fmt_res,
            Err(TemplateImportError::UnsupportedFormat { found, supported })
            if found == bad_format && supported == TEMPLATE_FORMAT_VERSION
        ), "assertion failed");
        if let Err(err) = fmt_res {
            prop_assert_eq!(err.check(), "format");
        }

        // Tampered stripped entry (zero count) rejected at accounting check.
        bundle.manifest.stripped = vec!["members:0".to_owned()];
        let acc_res = import_template(&bundle, &world_id, &[]);
        prop_assert!(matches!(acc_res, Err(TemplateImportError::Accounting(_))));
        if let Err(err) = acc_res {
            prop_assert_eq!(err.check(), "accounting");
        }
    }

    #[test]
    fn prop_provenance_violation_rejects_mismatched_hash_and_preserves_state(
        version in 1u64..1000,
        world_id in non_empty_token(),
        suffix_a in "[a-z0-9]{1,8}",
        suffix_b in "[a-z0-9]{1,8}",
    ) {
        prop_assume!(suffix_a != suffix_b);
        let p_a = format!("\0asm\x01\0\0\0{suffix_a}");
        let p_b = format!("\0asm\x01\0\0\0{suffix_b}");
        let orig = signed_bundle(23, "shared-app", version, p_a.as_bytes())
            .map_err(TestCaseError::fail)?;
        let forged = signed_bundle(23, "shared-app", version, p_b.as_bytes())
            .map_err(TestCaseError::fail)?;

        let source = TemplateSource {
            programs: vec![orig.identity()],
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let template = export_template(&source).map_err(|e| TestCaseError::fail(format!("{e}")))?;

        // Direct import fails with ProvenanceViolation.
        let direct = import_template(&template, &world_id, std::slice::from_ref(&forged));
        prop_assert!(matches!(direct, Err(TemplateImportError::ProvenanceViolation { .. })), "assertion failed");
        if let Err(err) = direct {
            prop_assert_eq!(err.check(), "provenance_violation");
        }

        // Importing with empty held leaves 1 gap; resolve_gaps with forged fails without mutating.
        let mut imported = import_template(&template, &world_id, &[])
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(imported.gaps.len(), 1);
        let res = imported.resolve_gaps(&[forged]);
        prop_assert!(matches!(res, Err(TemplateImportError::ProvenanceViolation { .. })), "assertion failed");
        prop_assert_eq!(imported.gaps.len(), 1);
        prop_assert!(imported.installs.is_empty());
    }

    #[test]
    fn prop_journal_projection_filters_kv_and_tracks_active_grants(
        kv_pairs in prop::collection::btree_map("[a-z][a-z0-9_]{1,8}", "[a-z0-9_]{1,10}", 1..5),
        peer_portal in non_empty_token(),
        peer_sched in non_empty_token(),
        portal_live in any::<bool>(),
        sched_send in any::<bool>(),
        sched_recv in any::<bool>(),
    ) {
        let mut entries = vec![JournalEntry::Created {
            world_id: "template-source-world".to_owned(),
            version: 1,
        }];
        for (k, v) in &kv_pairs {
            entries.push(JournalEntry::KvSet {
                key: k.clone(),
                value: v.clone(),
            });
        }
        entries.push(JournalEntry::PortalGrantSet {
            peer: peer_portal.clone(),
            granted: portal_live,
        });
        entries.push(JournalEntry::ScheduleGrantSet {
            peer: peer_sched.clone(),
            send: sched_send,
            receive: sched_recv,
        });

        let keep: Vec<String> = kv_pairs.keys().cloned().collect();
        let projected = template_source_from_journal(&entries, &keep)
            .map_err(|e| TestCaseError::fail(format!("{e}")))?;
        prop_assert_eq!(&projected.state, &kv_pairs);

        let expected_grants = usize::from(portal_live) + usize::from(sched_send || sched_recv);
        prop_assert_eq!(projected.grants.len(), expected_grants);

        // Requesting an absent key returns UnknownStateKey.
        let missing = template_source_from_journal(&entries, &["__nonexistent_key__".to_owned()]);
        prop_assert!(matches!(
            missing,
            Err(TemplateProjectionError::UnknownStateKey { .. })
        ), "assertion failed");
    }
}

#[test]
fn export_rejects_empty_role_and_empty_program_hash() {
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
    assert_eq!(
        export_template(&bad_role),
        Err(TemplateError::EmptyRoleName)
    );

    let bad_prog = TemplateSource {
        programs: vec![ProgramIdentity {
            author: "alice".to_owned(),
            name: "demo".to_owned(),
            version: 1,
            content_hash: String::new(),
        }],
        roles: Vec::new(),
        credentials: Vec::new(),
        per_user_data: Vec::new(),
        grants: Vec::new(),
        state: BTreeMap::new(),
    };
    assert_eq!(
        export_template(&bad_prog),
        Err(TemplateError::EmptyProgramHash {
            program: "alice/demo".to_owned(),
        })
    );
}

// ---- fix-forward r11 content-compare union (published/id-worlds-world-template-proptest-v1) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn export_rejects_empty_role_and_empty_program_hash_cc11() {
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
    assert_eq!(
        export_template(&bad_role),
        Err(TemplateError::EmptyRoleName)
    );

    let bad_prog = TemplateSource {
        programs: vec![ProgramIdentity {
            author: "alice".to_owned(),
            name: "demo".to_owned(),
            version: 1,
            content_hash: String::new(),
        }],
        roles: Vec::new(),
        credentials: Vec::new(),
        per_user_data: Vec::new(),
        grants: Vec::new(),
        state: BTreeMap::new(),
    };
    assert_eq!(
        export_template(&bad_prog),
        Err(TemplateError::EmptyProgramHash {
            program: "alice/demo".to_owned(),
        })
    );
}
