//! Complementary audit and property-based tests for `id_worlds::world_template` (Refs #20785).
//!
//! Covers:
//! 1. Same-channel multi-version coexistence in `import_template` and exact-match
//!    precedence over conflicting-hash bundles in `held` regardless of slice order.
//! 2. `template_source_from_journal` grant lifecycle (portal + schedule grant/revoke
//!    toggles, lexicographic ordering with `"portal:*"` before `"schedule:*"`),
//!    last-wins credential deduplication per participant across revocations.
//! 3. `template_source_from_journal` `keep_state` order-independence, duplicate-key
//!    deduplication, `KvSet` -> `KvDeleted` -> `KvSet` resurrection, and full
//!    project -> export -> JSON -> import round-trip identity stripping.
//! 4. `TemplateImportError::check()` / `Display` stability and empty-field JSON
//!    omission invariants on `TemplateSource` and `RoleDefinition`.
//! 5. Boundary unit tests for empty-world round-trip and `MissingHeader` /
//!    `ProgramNotFromBundle` (`None` and `ModuleProvenance::Artifact`) refusals.

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramBundle, ProgramSpec, export};
use id_worlds::world::{JournalEntry, ModuleProvenance, Participant, WorldEvent, WorldEventKind};
use id_worlds::world_template::{
    RoleDefinition, TEMPLATE_FORMAT_VERSION, TemplateBundle, TemplateImportError,
    TemplateProjectionError, TemplateSource, export_template, import_template, retained_entries,
    stripped_entries, template_source_from_journal,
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

fn issued_entry(id: u64, digest: String) -> JournalEntry {
    JournalEntry::Issued {
        participant: Participant {
            id,
            display_name: format!("participant-{id}"),
        },
        digest,
        scopes: 1,
        parent: None,
        expires_at: None,
        uses: None,
        used: 0,
        subject: Some(format!("subject-{id}")),
        issued_at: None,
    }
}

fn revoked_entry(participant_id: u64) -> JournalEntry {
    JournalEntry::Revoked {
        participant_id,
        by: None,
        revoked_at: None,
    }
}

fn installed_entry(module_hash: &str, provenance: Option<ModuleProvenance>) -> JournalEntry {
    JournalEntry::Committed {
        event: WorldEvent {
            sequence: 1,
            participant_id: 1,
            kind: WorldEventKind::ProgramInstalled {
                module_hash: module_hash.to_owned(),
                seed: 11,
                provenance,
                trust: None,
            },
        },
    }
}

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn hex_digest_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{16}"
}

proptest! {
    #[test]
    fn prop_same_channel_multi_version_and_exact_match_beats_conflict(
        key_byte in 1_u8..=250_u8,
        prog_name in "[a-z][a-z0-9-]{1,10}",
        world_id in ident_strategy(),
        v1 in 1_u64..100_u64,
        delta in 1_u64..50_u64,
        payload_a in proptest::collection::vec(any::<u8>(), 1..32),
        payload_b in proptest::collection::vec(any::<u8>(), 1..32),
        conflict_first in any::<bool>(),
    ) {
        prop_assume!(payload_a != payload_b);
        let v2 = v1 + delta;

        let bundle_v1 = signed_bundle(key_byte, &prog_name, v1, &payload_a)
            .map_err(TestCaseError::fail)?;
        let conflict_v1 = signed_bundle(key_byte, &prog_name, v1, &payload_b)
            .map_err(TestCaseError::fail)?;
        let bundle_v2 = signed_bundle(key_byte, &prog_name, v2, &payload_b)
            .map_err(TestCaseError::fail)?;

        let id_v1 = bundle_v1.identity();
        let id_v2 = bundle_v2.identity();
        prop_assert!(id_v1.same_channel(&id_v2));
        prop_assert_ne!(id_v1.version, id_v2.version);

        // Template referencing two distinct versions on the same channel is valid.
        let source = TemplateSource {
            programs: vec![id_v1.clone(), id_v2.clone()],
            roles: Vec::new(),
            credentials: Vec::new(),
            per_user_data: Vec::new(),
            grants: Vec::new(),
            state: BTreeMap::new(),
        };
        let exported = export_template(&source).map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Holding only v2 leaves v1 as a gap (different version on same channel is NOT a ProvenanceViolation).
        let only_v2 = import_template(&exported, &world_id, std::slice::from_ref(&bundle_v2))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(only_v2.installs.len(), 1);
        prop_assert_eq!(only_v2.installs[0].identity(), id_v2.clone());
        prop_assert_eq!(only_v2.gaps, vec![id_v1.clone()]);

        // When both an exact match and a conflicting-hash bundle for v1 are held,
        // exact match wins regardless of slice order.
        let held = if conflict_first {
            vec![conflict_v1, bundle_v1, bundle_v2]
        } else {
            vec![bundle_v1, conflict_v1, bundle_v2]
        };
        let imported = import_template(&exported, &world_id, &held)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(imported.gaps.is_empty());
        prop_assert_eq!(imported.installs.len(), 2);
        prop_assert_eq!(imported.installs[0].identity(), id_v1);
        prop_assert_eq!(imported.installs[1].identity(), id_v2);
    }

    #[test]
    fn prop_journal_grants_lifecycle_and_credential_last_wins_across_revocations(
        world_id in ident_strategy(),
        portal_ops in proptest::collection::vec((ident_strategy(), any::<bool>()), 0..10),
        schedule_ops in proptest::collection::vec((ident_strategy(), any::<bool>(), any::<bool>()), 0..10),
        cred_ops in proptest::collection::vec((1_u64..8_u64, hex_digest_strategy(), any::<bool>()), 1..10),
    ) {
        let mut entries = vec![created_entry(&world_id)];
        let mut expected_portal: BTreeMap<String, bool> = BTreeMap::new();
        let mut expected_schedule: BTreeMap<String, bool> = BTreeMap::new();
        let mut expected_creds: BTreeMap<u64, String> = BTreeMap::new();

        for (peer, granted) in &portal_ops {
            expected_portal.insert(peer.clone(), *granted);
            entries.push(JournalEntry::PortalGrantSet {
                peer: peer.clone(),
                granted: *granted,
            });
        }
        for (peer, send, receive) in &schedule_ops {
            expected_schedule.insert(peer.clone(), *send || *receive);
            entries.push(JournalEntry::ScheduleGrantSet {
                peer: peer.clone(),
                send: *send,
                receive: *receive,
            });
        }
        for (pid, digest, revoke_after) in &cred_ops {
            expected_creds.insert(*pid, digest.clone());
            entries.push(issued_entry(*pid, digest.clone()));
            if *revoke_after {
                entries.push(revoked_entry(*pid));
            }
        }

        let source = template_source_from_journal(&entries, &[])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        // Portal grants come first in sorted peer order, followed by schedule grants in sorted peer order.
        let mut expected_grants: Vec<String> = expected_portal
            .into_iter()
            .filter(|(_, live)| *live)
            .map(|(peer, _)| format!("portal:{peer}"))
            .collect();
        expected_grants.extend(
            expected_schedule
                .into_iter()
                .filter(|(_, live)| *live)
                .map(|(peer, _)| format!("schedule:{peer}")),
        );
        prop_assert_eq!(&source.grants, &expected_grants);

        // Credentials deduplicate by participant ID (last-wins), sorted by ID, and include revoked participants.
        prop_assert_eq!(source.credentials.len(), expected_creds.len());
        for (actual, (expected_id, expected_digest)) in source.credentials.iter().zip(expected_creds.iter()) {
            prop_assert_eq!(&actual.id, &expected_id.to_string());
            prop_assert_eq!(&actual.secret, expected_digest);
        }

        // Exporting strips all credentials and grants while recording exact counts.
        let exported = export_template(&source).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&exported.manifest.stripped, &stripped_entries(&source));
        let json = serde_json::to_string(&exported).map_err(|e| TestCaseError::fail(e.to_string()))?;
        for digest in expected_creds.values() {
            prop_assert!(!json.contains(digest));
        }
    }

    #[test]
    fn prop_journal_keep_state_order_duplication_resurrection_and_roundtrip(
        world_id in ident_strategy(),
        target_world_id in ident_strategy(),
        k1 in ident_strategy(),
        k2 in ident_strategy(),
        v1_old in "[a-z0-9]{1,8}",
        v1_new in "[a-z0-9]{1,8}",
        v2_val in "[a-z0-9]{1,8}",
    ) {
        prop_assume!(k1 != k2);

        let entries = vec![
            created_entry(&world_id),
            JournalEntry::KvSet { key: k1.clone(), value: v1_old },
            JournalEntry::KvDeleted { key: k1.clone() },
            JournalEntry::KvSet { key: k1.clone(), value: v1_new.clone() },
            JournalEntry::KvSet { key: k2.clone(), value: v2_val.clone() },
            JournalEntry::TemplateRolesSet {
                roles: vec![RoleDefinition {
                    name: "editor".to_owned(),
                    description: String::new(),
                }],
            },
        ];

        // Order-independence and duplicate keep_state deduplication.
        let forward = template_source_from_journal(&entries, &[k1.clone(), k2.clone(), k1.clone()])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let reversed = template_source_from_journal(&entries, &[k2.clone(), k1.clone()])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&forward, &reversed);
        prop_assert_eq!(forward.state.get(&k1).map(String::as_str), Some(v1_new.as_str()));
        prop_assert_eq!(forward.state.get(&k2).map(String::as_str), Some(v2_val.as_str()));

        // Full project -> export -> JSON round-trip -> import preserves state and roles.
        let exported = export_template(&forward).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let json = serde_json::to_string(&exported).map_err(|e| TestCaseError::fail(e.to_string()))?;
        let decoded: TemplateBundle =
            serde_json::from_str(&json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(&decoded, &exported);

        let imported = import_template(&decoded, &target_world_id, &[])
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(imported.world_id, target_world_id);
        prop_assert_eq!(imported.state, forward.state);
        prop_assert_eq!(imported.roles.len(), 1);
        prop_assert_eq!(&imported.roles[0].name, "editor");
    }

    #[test]
    fn prop_import_error_check_name_appears_in_display_and_role_description_omitted_when_empty(
        found_fmt in 2_u32..=100_u32,
        role_name in ident_strategy(),
        prog_name in ident_strategy(),
        acct_msg in "[a-z ]{1,20}",
        h1 in hex_digest_strategy(),
        h2 in hex_digest_strategy(),
    ) {
        let variants = vec![
            (
                TemplateImportError::UnsupportedFormat {
                    found: found_fmt,
                    supported: TEMPLATE_FORMAT_VERSION,
                },
                "format",
            ),
            (TemplateImportError::EmptyWorldId, "world_id"),
            (TemplateImportError::EmptyRoleName, "roles"),
            (
                TemplateImportError::DuplicateRole {
                    name: role_name.clone(),
                },
                "roles",
            ),
            (
                TemplateImportError::EmptyProgramHash {
                    program: prog_name.clone(),
                },
                "programs",
            ),
            (
                TemplateImportError::DuplicateProgram {
                    program: prog_name.clone(),
                },
                "programs",
            ),
            (TemplateImportError::Accounting(acct_msg), "accounting"),
            (
                TemplateImportError::ProvenanceViolation {
                    program: prog_name,
                    template_hash: h1,
                    held_hash: h2,
                },
                "provenance_violation",
            ),
        ];

        let mut distinct_checks = BTreeSet::new();
        for (err, expected_check) in variants {
            prop_assert_eq!(err.check(), expected_check);
            distinct_checks.insert(err.check());
            let rendered = err.to_string();
            let prefix = format!("template refused at the {expected_check} check:");
            prop_assert!(
                rendered.starts_with(&prefix),
                "display {rendered:?} did not start with {prefix:?}"
            );
        }
        prop_assert_eq!(distinct_checks.len(), 6);

        // RoleDefinition omits empty `description` on JSON serialization.
        let role_empty_desc = RoleDefinition {
            name: role_name,
            description: String::new(),
        };
        let role_json = serde_json::to_string(&role_empty_desc)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(!role_json.contains("\"description\""));
        let decoded: RoleDefinition =
            serde_json::from_str(&role_json).map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(decoded, role_empty_desc);
    }
}

#[test]
fn empty_template_source_serializes_as_empty_object_and_roundtrips() -> Result<(), String> {
    let source = TemplateSource {
        programs: Vec::new(),
        roles: Vec::new(),
        credentials: Vec::new(),
        per_user_data: Vec::new(),
        grants: Vec::new(),
        state: BTreeMap::new(),
    };
    let json = serde_json::to_string(&source).map_err(|e| e.to_string())?;
    if json != "{}" {
        return Err(format!("expected empty JSON object, got {json}"));
    }
    let decoded: TemplateSource = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    if decoded != source {
        return Err("empty TemplateSource failed JSON round-trip".to_owned());
    }
    if !stripped_entries(&source).is_empty() || !retained_entries(&source).is_empty() {
        return Err(
            "empty TemplateSource should have empty stripped and retained lists".to_owned(),
        );
    }

    let exported = export_template(&source).map_err(|e| e.to_string())?;
    let mut imported = import_template(&exported, "world-empty", &[]).map_err(|e| e.to_string())?;
    let resolved = imported.resolve_gaps(&[]).map_err(|e| e.to_string())?;
    if resolved != 0 || !imported.installs.is_empty() || !imported.gaps.is_empty() {
        return Err(
            "empty template import should have zero installs, gaps, and resolved count".to_owned(),
        );
    }
    Ok(())
}

#[test]
fn journal_projection_refuses_non_created_first_entry_and_non_bundle_provenance()
-> Result<(), String> {
    // Created at index 1 (not index 0) still fails with MissingHeader.
    let displaced_header = vec![
        JournalEntry::KvSet {
            key: "k".to_owned(),
            value: "\"v\"".to_owned(),
        },
        created_entry("world-1"),
    ];
    let missing_err = template_source_from_journal(&displaced_header, &[]);
    if missing_err != Err(TemplateProjectionError::MissingHeader) {
        return Err(format!("expected MissingHeader, got {missing_err:?}"));
    }

    // Active program with None provenance or ModuleProvenance::Artifact both fail with ProgramNotFromBundle.
    let hash = "aa".repeat(32);
    for prov in [None, Some(ModuleProvenance::Artifact)] {
        let entries = vec![created_entry("world-2"), installed_entry(&hash, prov)];
        let err = template_source_from_journal(&entries, &[]);
        let expected = Err(TemplateProjectionError::ProgramNotFromBundle {
            module_hash: hash.clone(),
        });
        if err != expected {
            return Err(format!("expected {expected:?}, got {err:?}"));
        }
    }
    Ok(())
}
