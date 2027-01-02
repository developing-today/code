//! Offline-replay verification tests for `id_worlds::world_template` (#8282).
//!
//! Covers adversarial unknown-field wire injection (`#[serde(deny_unknown_fields)]`),
//! zero-leakage identity stripping and deterministic manifest accounting, malformed
//! stripped/retained accounting refusal, `import_template` validation precedence,
//! provenance-violation rejection with atomic `resolve_gaps` rollback, stowaway
//! bundle isolation, and empty-journal projection refusal.

use std::collections::BTreeMap;
use std::error::Error;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramIdentity, ProgramSpec, export};
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateBundle, TemplateImportError, TemplateManifest, TemplateProjectionError, TemplateSource,
    UNRESOLVED_REFERENCE, export_template, import_template, template_source_from_journal,
};

fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&[11; 32])
}

fn signed_bundle(
    name: &str,
    version: u64,
    payload: &[u8],
) -> Result<ProgramBundle, Box<dyn Error>> {
    let spec = ProgramSpec {
        name,
        version,
        licence: None,
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    };
    Ok(export(payload.to_vec(), spec, &signing_key())?)
}

fn sample_source(programs: Vec<ProgramIdentity>) -> TemplateSource {
    TemplateSource {
        programs,
        roles: vec![
            SourcedRole {
                definition: RoleDefinition {
                    name: "host".to_owned(),
                    description: "World host role".to_owned(),
                },
                members: vec!["member-alice-001".to_owned()],
            },
            SourcedRole {
                definition: RoleDefinition {
                    name: "guest".to_owned(),
                    description: "Visitor role".to_owned(),
                },
                members: vec!["member-bob-002".to_owned()],
            },
        ],
        credentials: vec![SourcedCredential {
            id: "cred-id-sentinel".to_owned(),
            secret: "cred-value-sentinel".to_owned(),
        }],
        per_user_data: vec![SourcedUserDatum {
            owner: "owner-carol-003".to_owned(),
            key: "private-pref-key".to_owned(),
            value: "private-pref-val".to_owned(),
        }],
        grants: vec![
            "portal:world-alpha:peer-1".to_owned(),
            "schedule:world-alpha:peer-2".to_owned(),
        ],
        state: BTreeMap::from([("rules".to_owned(), "standard".to_owned())]),
    }
}

#[test]
fn offline_replay_rejects_unknown_fields_in_template_wire_artifacts() -> Result<(), Box<dyn Error>>
{
    let bundle_prog = signed_bundle("plaza", 1, b"\0asm\x01\0\0\0 plaza")?;
    let source = sample_source(vec![bundle_prog.identity()]);
    let bundle = export_template(&source)?;

    let mut source_json = serde_json::to_value(&source)?;
    if let Some(obj) = source_json.as_object_mut() {
        obj.insert("smuggled_secret".to_owned(), serde_json::json!("leak"));
    }
    assert!(serde_json::from_value::<TemplateSource>(source_json).is_err());

    let mut manifest_json = serde_json::to_value(&bundle.manifest)?;
    if let Some(obj) = manifest_json.as_object_mut() {
        obj.insert("override_format".to_owned(), serde_json::json!(99));
    }
    assert!(serde_json::from_value::<TemplateManifest>(manifest_json).is_err());

    let mut bundle_json = serde_json::to_value(&bundle)?;
    if let Some(obj) = bundle_json.as_object_mut() {
        obj.insert("extra_member".to_owned(), serde_json::json!("mallory"));
    }
    assert!(serde_json::from_value::<TemplateBundle>(bundle_json).is_err());

    let mut role_json = serde_json::to_value(&bundle.manifest.roles[0])?;
    if let Some(obj) = role_json.as_object_mut() {
        obj.insert("members".to_owned(), serde_json::json!(["mallory"]));
    }
    assert!(serde_json::from_value::<RoleDefinition>(role_json).is_err());

    Ok(())
}

#[test]
fn offline_replay_export_strips_all_identity_material_deterministically()
-> Result<(), Box<dyn Error>> {
    let prog = signed_bundle("arena", 2, b"\0asm\x01\0\0\0 arena")?;
    let source = sample_source(vec![prog.identity()]);

    let first = export_template(&source)?;
    let second = export_template(&source)?;
    let wire_first = serde_json::to_string(&first)?;
    let wire_second = serde_json::to_string(&second)?;
    assert_eq!(wire_first, wire_second);

    for stripped_sentinel in [
        "member-alice-001",
        "member-bob-002",
        "cred-id-sentinel",
        "cred-value-sentinel",
        "owner-carol-003",
        "private-pref-key",
        "private-pref-val",
        "portal:world-alpha:peer-1",
        "schedule:world-alpha:peer-2",
    ] {
        assert!(!wire_first.contains(stripped_sentinel));
    }

    assert_eq!(
        first.manifest.stripped,
        vec![
            "members:2".to_owned(),
            "credentials:1".to_owned(),
            "per-user-data:1".to_owned(),
            "grants:2".to_owned(),
        ]
    );
    assert_eq!(
        first.manifest.retained,
        vec![
            "programs:1".to_owned(),
            "roles:2".to_owned(),
            "state-keys:1".to_owned(),
        ]
    );

    Ok(())
}

#[test]
fn offline_replay_import_rejects_malformed_stripped_and_retained_accounting()
-> Result<(), Box<dyn Error>> {
    let prog = signed_bundle("chess", 1, b"\0asm\x01\0\0\0 chess")?;
    let base = export_template(&sample_source(vec![prog.identity()]))?;

    let bad_stripped_cases: Vec<Vec<String>> = vec![
        vec!["credentials:1".to_owned(), "members:1".to_owned()],
        vec!["members:1".to_owned(), "members:2".to_owned()],
        vec!["members:0".to_owned()],
        vec!["members:01".to_owned()],
        vec!["secrets:1".to_owned()],
        vec!["members1".to_owned()],
    ];

    for bad_stripped in bad_stripped_cases {
        let mut tampered = base.clone();
        tampered.manifest.stripped = bad_stripped;
        let Err(err) = import_template(&tampered, "world-replay", &[]) else {
            return Err("expected Accounting error for malformed stripped entry".into());
        };
        assert_eq!(err.check(), "accounting");
        assert!(matches!(err, TemplateImportError::Accounting(_)));
    }

    let mut bad_retained = base;
    bad_retained.manifest.retained = vec!["roles:99".to_owned()];
    let Err(err) = import_template(&bad_retained, "world-replay", &[]) else {
        return Err("expected Accounting error for mismatched retained entry".into());
    };
    assert_eq!(err.check(), "accounting");
    assert!(matches!(err, TemplateImportError::Accounting(_)));

    Ok(())
}

#[test]
fn offline_replay_import_validation_precedence_and_duplicate_checks() -> Result<(), Box<dyn Error>>
{
    let prog = signed_bundle("quiz", 1, b"\0asm\x01\0\0\0 quiz")?;
    let base = export_template(&sample_source(vec![prog.identity()]))?;

    // Format check runs before world_id check.
    let mut bad_format = base.clone();
    bad_format.manifest.format = TEMPLATE_FORMAT_VERSION + 1;
    let Err(err) = import_template(&bad_format, "", &[]) else {
        return Err("expected UnsupportedFormat error".into());
    };
    assert_eq!(err.check(), "format");
    assert_eq!(
        err,
        TemplateImportError::UnsupportedFormat {
            found: TEMPLATE_FORMAT_VERSION + 1,
            supported: TEMPLATE_FORMAT_VERSION,
        }
    );

    // Empty world_id rejected next.
    let Err(err) = import_template(&base, "", &[]) else {
        return Err("expected EmptyWorldId error".into());
    };
    assert_eq!(err.check(), "world_id");
    assert_eq!(err, TemplateImportError::EmptyWorldId);

    // Duplicate role rejected at roles check.
    let mut dup_role = base.clone();
    dup_role.manifest.roles.push(RoleDefinition {
        name: "host".to_owned(),
        description: "duplicate".to_owned(),
    });
    let Err(err) = import_template(&dup_role, "world-dup-role", &[]) else {
        return Err("expected DuplicateRole error".into());
    };
    assert_eq!(err.check(), "roles");
    assert_eq!(
        err,
        TemplateImportError::DuplicateRole {
            name: "host".to_owned(),
        }
    );

    // Empty program hash rejected at programs check.
    let mut empty_hash = base.clone();
    empty_hash.manifest.programs[0].content_hash.clear();
    let Err(err) = import_template(&empty_hash, "world-empty-hash", &[]) else {
        return Err("expected EmptyProgramHash error".into());
    };
    assert_eq!(err.check(), "programs");
    assert!(matches!(err, TemplateImportError::EmptyProgramHash { .. }));

    // Duplicate program identity rejected at programs check.
    let mut dup_prog = base;
    let first_prog = dup_prog.manifest.programs[0].clone();
    dup_prog.manifest.programs.push(first_prog);
    let Err(err) = import_template(&dup_prog, "world-dup-prog", &[]) else {
        return Err("expected DuplicateProgram error".into());
    };
    assert_eq!(err.check(), "programs");
    assert!(matches!(err, TemplateImportError::DuplicateProgram { .. }));

    Ok(())
}

#[test]
fn offline_replay_provenance_violation_and_atomic_resolve_gaps_rollback()
-> Result<(), Box<dyn Error>> {
    assert_eq!(UNRESOLVED_REFERENCE, "template_reference_unresolved");

    let alpha = signed_bundle("alpha", 1, b"\0asm\x01\0\0\0 alpha-v1")?;
    let beta = signed_bundle("beta", 2, b"\0asm\x01\0\0\0 beta-v2")?;
    let beta_tampered = signed_bundle("beta", 2, b"\0asm\x01\0\0\0 beta-tampered")?;
    let stowaway = signed_bundle("stowaway", 1, b"\0asm\x01\0\0\0 stowaway")?;

    let bundle = export_template(&sample_source(vec![alpha.identity(), beta.identity()]))?;

    // Unreferenced stowaway bundle must never be installed.
    let mut imported = import_template(&bundle, "world-atomic", &[stowaway])?;
    assert!(imported.installs.is_empty());
    assert_eq!(imported.gaps, vec![alpha.identity(), beta.identity()]);

    // Passing valid alpha alongside tampered beta must fail atomically with zero mutations.
    let Err(err) = imported.resolve_gaps(&[alpha.clone(), beta_tampered]) else {
        return Err("expected ProvenanceViolation on tampered beta bundle".into());
    };
    assert_eq!(err.check(), "provenance_violation");
    assert!(matches!(
        err,
        TemplateImportError::ProvenanceViolation { .. }
    ));
    assert!(imported.installs.is_empty());
    assert_eq!(imported.gaps, vec![alpha.identity(), beta.identity()]);

    // Resolving with authentic bundles clears all gaps and stages both installs.
    let resolved = imported.resolve_gaps(&[alpha.clone(), beta.clone()])?;
    assert_eq!(resolved, 2);
    assert!(imported.gaps.is_empty());
    assert_eq!(imported.installs.len(), 2);

    Ok(())
}

#[test]
fn offline_replay_journal_projection_refuses_empty_journal_without_created_header() {
    assert_eq!(
        template_source_from_journal(&[], &[]),
        Err(TemplateProjectionError::MissingHeader)
    );
}
