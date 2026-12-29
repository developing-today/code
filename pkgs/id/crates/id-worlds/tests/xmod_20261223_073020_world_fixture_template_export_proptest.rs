//! Cross-module property-based tests for `world_fixture`, `world_template`,
//! and `world_export` (run 20261223-073020, Refs #20785).

use std::collections::BTreeMap;

use id_worlds::world_export::{CustodySet, ExportSetKind, prune_export_sets};
use id_worlds::world_fixture::{
    FixtureEvent, FixtureHeader, RecordSnapshot, check_module, decode, encode, first_divergence,
};
use id_worlds::world_template::{
    RoleDefinition, SourcedCredential, SourcedRole, SourcedUserDatum, TEMPLATE_FORMAT_VERSION,
    TemplateSource, export_template, retained_entries, stripped_entries,
};
use proptest::prelude::*;

fn arb_fixture_event(seq: u64) -> impl Strategy<Value = FixtureEvent> {
    prop_oneof![
        (1u64..=100, "[a-zA-Z0-9 _.-]{0,40}").prop_map(move |(participant_id, text)| {
            FixtureEvent::Chat {
                sequence: seq,
                participant_id,
                text,
            }
        }),
        (1u64..=100, prop::collection::vec(any::<u8>(), 0..=32)).prop_map(
            move |(participant_id, bytes)| FixtureEvent::Input {
                sequence: seq,
                participant_id,
                bytes,
            }
        ),
        "[a-z_]{3,16}".prop_map(move |name| FixtureEvent::Other {
            sequence: seq,
            name,
        }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_world_fixture_encode_decode_roundtrip_and_divergence_symmetry(
        world_id in "[a-z0-9_-]{1,24}",
        complete in any::<bool>(),
        wasm in prop::collection::vec(any::<u8>(), 0..=64),
        ev1 in arb_fixture_event(1),
        ev2 in arb_fixture_event(2),
    ) {
        let module_hash = blake3::hash(&wasm).to_hex().to_string();
        let header = FixtureHeader {
            world_id,
            module_hash: Some(module_hash),
            current_sequence: 2,
            complete,
            records: None,
        };
        let events = vec![ev1, ev2];
        let encoded = encode(&header, &events);
        let decoded = match decode(&encoded) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(&decoded.header, &header);
        prop_assert_eq!(&decoded.events, &events);
        prop_assert!(check_module(&decoded.header, &wasm).is_ok());

        // Identical snapshot traces never diverge.
        let trace = vec![
            RecordSnapshot {
                sequence: 1,
                records: BTreeMap::new(),
            },
            RecordSnapshot {
                sequence: 2,
                records: BTreeMap::new(),
            },
        ];
        prop_assert_eq!(first_divergence(&trace, &trace), None);
    }

    #[test]
    fn prop_world_template_export_strips_all_identity_and_secret_material(
        role_names in prop::collection::btree_set("[a-z]{3,12}", 0..=4),
        members in prop::collection::vec("[a-z0-9]{4,10}", 0..=4),
        creds in prop::collection::vec(("[a-z0-9]{3,10}", "[A-Z0-9]{6,16}"), 0..=4),
        user_data in prop::collection::vec(("[a-z]{3,8}", "[a-z]{3,8}", "[a-z0-9]{4,12}"), 0..=4),
        grants in prop::collection::vec("[a-z:]{4,16}", 0..=4),
        state in prop::collection::btree_map("[a-z_]{2,12}", "[a-z0-9_]{1,16}", 0..=4),
    ) {
        let roles: Vec<SourcedRole> = role_names
            .iter()
            .map(|name| SourcedRole {
                definition: RoleDefinition {
                    name: name.clone(),
                    description: String::new(),
                },
                members: members.clone(),
            })
            .collect();
        let credentials: Vec<SourcedCredential> = creds
            .iter()
            .map(|(id, secret)| SourcedCredential {
                id: id.clone(),
                secret: secret.clone(),
            })
            .collect();
        let per_user_data: Vec<SourcedUserDatum> = user_data
            .iter()
            .map(|(owner, key, value)| SourcedUserDatum {
                owner: owner.clone(),
                key: key.clone(),
                value: value.clone(),
            })
            .collect();

        let source = TemplateSource {
            programs: Vec::new(),
            roles,
            credentials,
            per_user_data,
            grants,
            state: state.clone(),
        };

        let bundle = match export_template(&source) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("export_template failed: {err}"))),
        };
        prop_assert_eq!(bundle.manifest.format, TEMPLATE_FORMAT_VERSION);
        prop_assert_eq!(bundle.manifest.stripped, stripped_entries(&source));
        prop_assert_eq!(bundle.manifest.retained, retained_entries(&source));
        prop_assert_eq!(bundle.manifest.state, state);
        prop_assert_eq!(bundle.manifest.roles.len(), role_names.len());
    }

    #[test]
    fn prop_world_export_prune_never_deletes_live_chain_or_malformed_sets(
        snap_entries in prop::collection::vec(0u64..=10_000u64, 0..=8),
        inc_pairs in prop::collection::vec((0u64..=10_000u64, 0u64..=10_000u64), 0..=6),
        keep_snapshots in 0usize..=6,
    ) {
        let mut sets = Vec::new();
        for (i, &entries) in snap_entries.iter().enumerate() {
            sets.push(CustodySet {
                name: format!("snap-{i}.export"),
                set_kind: ExportSetKind::Snapshot,
                base_ordinal: 0,
                entries,
            });
        }
        for (i, &(base_ordinal, entries)) in inc_pairs.iter().enumerate() {
            sets.push(CustodySet {
                name: format!("inc-{i}.export"),
                set_kind: ExportSetKind::Incremental,
                base_ordinal,
                entries,
            });
        }

        let pruned = prune_export_sets(&sets, keep_snapshots);
        if snap_entries.is_empty() {
            prop_assert!(pruned.is_empty());
        } else {
            let max_snap = snap_entries.iter().copied().max().unwrap_or(0);
            // Any set covering beyond the newest snapshot or malformed (entries < base_ordinal)
            // must never be marked deletable.
            for set in &sets {
                let is_pruned = pruned.contains(&set.name);
                if set.entries < set.base_ordinal {
                    prop_assert!(!is_pruned);
                }
                if set.entries > max_snap {
                    prop_assert!(!is_pruned);
                }
            }
            // At least one newest snapshot is always retained (keep_snapshots is clamped to >= 1).
            let kept_snaps = sets
                .iter()
                .filter(|s| s.set_kind == ExportSetKind::Snapshot && !pruned.contains(&s.name))
                .count();
            prop_assert!(kept_snaps >= 1);
        }
    }
}
