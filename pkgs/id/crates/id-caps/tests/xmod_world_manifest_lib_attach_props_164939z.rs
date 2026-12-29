//! Property-based tests for [`id_caps::world_manifest`] and
//! [`id_caps::library_attach`].
//!
//! Covers declarative `WorldManifest` TOML round-trips, `plan`/`apply`
//! convergence and atomicity, `fold_reported_ceiling`, schedule-horizon
//! boundaries, fail-closed `LibraryVersion` parsing, tick-boundary snapshot
//! isolation, intersection-only capability composition, and namespaced
//! attach/detach/minor/major state transitions.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use id_caps::library_attach::{
    AttachRefusal, AttachmentRegistry, EntityRecord, InertReason, LibraryOffer, LibraryVersion,
    StateDecisionRefusal, VersionParseError,
};
use id_caps::world_caps::{MAX_SCHEDULE_HORIZON_MS, default_ceiling_names};
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, diff,
    fold_reported_ceiling, parse, plan, round_trip,
};
use proptest::prelude::*;

const VALID_CAPS: &[&str] = &[
    "Ui",
    "Line",
    "RocJson",
    "RocText",
    "layout.self",
    "time.now",
    "world.info",
    "chat.say",
    "kv.get",
];

fn arb_valid_cap() -> impl Strategy<Value = String> {
    prop::sample::select(VALID_CAPS).prop_map(str::to_owned)
}

fn arb_cap_set() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set(arb_valid_cap(), 0..=6)
}

fn arb_hex_hash() -> impl Strategy<Value = String> {
    "[0-9a-f]{8,64}"
}

fn arb_valid_manifest() -> impl Strategy<Value = WorldManifest> {
    (
        arb_hex_hash(),
        any::<u64>(),
        prop::collection::vec(arb_valid_cap(), 0..=5),
        prop::collection::vec(arb_valid_cap(), 0..=5),
        prop::collection::btree_map("[a-z][a-z0-9_-]{1,10}", 1u64..=10_000_000u64, 0..=4),
    )
        .prop_map(|(hash, seed, grants, ceiling, schedules)| WorldManifest {
            module_hash: Some(hash),
            module_source: None,
            seed: Some(seed),
            grants: Some(grants),
            ceiling: Some(ceiling),
            schedules: Some(schedules),
            ..WorldManifest::default()
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `plan` followed by `apply` converges `WorldState` so a second `plan` is
    /// empty, `diff` reports `"no drift"`, and `round_trip` preserves the
    /// manifest losslessly.
    #[test]
    fn prop_world_manifest_plan_apply_idempotent_and_convergent(
        manifest in arb_valid_manifest(),
    ) {
        prop_assert!(manifest.validate().is_ok());

        let Ok(rt) = round_trip(&manifest) else {
            return Err(TestCaseError::fail("valid manifest should round-trip through TOML"));
        };
        prop_assert_eq!(&rt, &manifest);

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        let Ok(changed) = apply(&steps, &mut state) else {
            return Err(TestCaseError::fail("planned steps should apply cleanly"));
        };
        prop_assert!(changed <= steps.len());

        let second_steps = plan(&manifest, &state);
        prop_assert!(second_steps.is_empty());
        prop_assert_eq!(diff(&manifest, &state), "no drift");
    }

    /// `fold_reported_ceiling` folds any permutation of `default_ceiling_names()`
    /// to `None` and preserves non-default lists; reordering `grants` or
    /// `ceiling` on an already-applied state produces zero drift.
    #[test]
    fn prop_world_manifest_fold_reported_ceiling_and_order_invariance(
        manifest in arb_valid_manifest(),
    ) {
        let mut defaults: Vec<String> = default_ceiling_names().into_iter().collect();
        defaults.reverse();
        prop_assert_eq!(fold_reported_ceiling(defaults), None);
        prop_assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(apply(&steps, &mut state).is_ok());

        let mut reordered = manifest;
        if let Some(grants) = &mut reordered.grants {
            grants.reverse();
        }
        if let Some(ceiling) = &mut reordered.ceiling {
            ceiling.reverse();
        }
        prop_assert!(plan(&reordered, &state).is_empty());
    }

    /// `WorldManifest::validate` and `parse` fail closed on invalid fields, and
    /// `apply` is atomic: a failing later step leaves `WorldState` untouched.
    #[test]
    fn prop_world_manifest_validate_and_apply_atomicity(
        manifest in arb_valid_manifest(),
        bad_hash in prop_oneof![
            Just(String::new()),
            Just("not-hex-zzzz".to_owned()),
            Just("a".repeat(65)),
        ],
    ) {
        // Mutually exclusive module_hash and module_source.
        let mut both = manifest.clone();
        both.module_source = Some(PathBuf::from("src/main.roc"));
        prop_assert!(both.validate().is_err());

        // Malformed module_hash.
        let mut bad_m = manifest.clone();
        bad_m.module_hash = Some(bad_hash);
        prop_assert!(bad_m.validate().is_err());

        // Unknown grant capability.
        let mut bad_grant = manifest.clone();
        bad_grant.grants = Some(vec!["totally.unknown.cap".to_owned()]);
        prop_assert!(bad_grant.validate().is_err());

        // Zero fire-time schedule.
        let mut zero_sched = manifest;
        let mut map = BTreeMap::new();
        map.insert("tick-0".to_owned(), 0u64);
        zero_sched.schedules = Some(map);
        prop_assert!(zero_sched.validate().is_err());

        // Unknown key inside `[profile]` fails parse loudly.
        prop_assert!(parse("[profile]\nwasm_fuell = 1\n").is_err());

        // Atomicity: step 0 mutates grants, step 1 fails on at_ms == 0 -> state unchanged.
        let mut state = WorldState::default();
        let before = state.clone();
        let bad_steps = vec![
            ApplyStep::SetGrants {
                grants: vec!["Ui".to_owned()],
            },
            ApplyStep::ScheduleAt {
                id: "bad-zero".to_owned(),
                at_ms: 0,
            },
        ];
        prop_assert!(apply(&bad_steps, &mut state).is_err());
        prop_assert_eq!(state, before);
    }

    /// `check_schedule_horizon` accepts past and within-horizon fire times and
    /// rejects schedules strictly beyond `now_ms + MAX_SCHEDULE_HORIZON_MS`.
    #[test]
    fn prop_world_manifest_check_schedule_horizon_boundaries(
        now_ms in 10u64..=10_000_000_000u64,
        within_delta in 0u64..=MAX_SCHEDULE_HORIZON_MS,
        extra in 1u64..=1_000_000u64,
    ) {
        let ok_steps = vec![
            ApplyStep::ScheduleAt {
                id: "past".to_owned(),
                at_ms: now_ms - 1,
            },
            ApplyStep::ScheduleAt {
                id: "in-horizon".to_owned(),
                at_ms: now_ms.saturating_add(within_delta),
            },
        ];
        prop_assert!(check_schedule_horizon(&ok_steps, now_ms).is_ok());

        let too_far = now_ms
            .saturating_add(MAX_SCHEDULE_HORIZON_MS)
            .saturating_add(extra);
        let bad_steps = vec![ApplyStep::ScheduleAt {
            id: "too-far".to_owned(),
            at_ms: too_far,
        }];
        prop_assert!(check_schedule_horizon(&bad_steps, now_ms).is_err());
    }

    /// `LibraryVersion::parse` accepts `MAJOR`, `MAJOR.MINOR`, and
    /// `MAJOR.MINOR.PATCH` with exact `Display` round-trip, and rejects
    /// malformed strings preserving the offending text verbatim.
    #[test]
    fn prop_library_version_parse_display_roundtrip_and_reject_malformed(
        major in any::<u64>(),
        minor in any::<u64>(),
        patch in any::<u64>(),
        malformed in prop_oneof![
            Just(String::new()),
            Just("1.2.3.4".to_owned()),
            Just("v1.0.0".to_owned()),
            Just("1..2".to_owned()),
            Just("-1.0.0".to_owned()),
            Just("1.2.alpha".to_owned()),
        ],
    ) {
        let full = format!("{major}.{minor}.{patch}");
        let Ok(parsed_full) = LibraryVersion::parse(&full) else {
            return Err(TestCaseError::fail("valid MAJOR.MINOR.PATCH must parse"));
        };
        prop_assert_eq!(parsed_full, LibraryVersion { major, minor, patch });
        prop_assert_eq!(format!("{parsed_full}"), full);

        let two = format!("{major}.{minor}");
        prop_assert_eq!(
            LibraryVersion::parse(&two),
            Ok(LibraryVersion {
                major,
                minor,
                patch: 0,
            })
        );

        let one = format!("{major}");
        prop_assert_eq!(
            LibraryVersion::parse(&one),
            Ok(LibraryVersion {
                major,
                minor: 0,
                patch: 0,
            })
        );

        prop_assert_eq!(
            LibraryVersion::parse(&malformed),
            Err(VersionParseError { text: malformed })
        );
    }

    /// `AttachmentRegistry::attach` enforces entity existence, owner/class-author
    /// authorization, and intersection-only capability composition (`held ∩ ceiling`),
    /// naming every widening capability exhaustively and staging nothing on refusal.
    #[test]
    fn prop_library_attach_authorization_and_intersection_only_widening(
        ceiling in arb_cap_set(),
        held_caps in arb_cap_set(),
        requirements in arb_cap_set(),
        use_class_author in any::<bool>(),
    ) {
        let mut attach_capable = BTreeMap::new();
        let mut authors = BTreeSet::new();
        authors.insert("class-author".to_owned());
        attach_capable.insert("npc".to_owned(), authors);

        let mut reg = AttachmentRegistry::new(ceiling.clone(), attach_capable);
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "npc".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: held_caps.clone(),
        });

        let offer = LibraryOffer {
            library_id: "lib-hash-1".to_owned(),
            version: LibraryVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
            requirements: requirements.clone(),
            declares_migration: false,
        };

        // Unknown entity -> UnknownEntity.
        prop_assert_eq!(
            reg.attach("owner-1", "missing-ent", offer.clone()),
            Err(AttachRefusal::UnknownEntity)
        );

        // Unauthorized actor -> NotAuthorized.
        prop_assert_eq!(
            reg.attach("stranger", "ent-1", offer.clone()),
            Err(AttachRefusal::NotAuthorized {
                actor: "stranger".to_owned(),
            })
        );

        let actor = if use_class_author {
            "class-author"
        } else {
            "owner-1"
        };
        let permitted: BTreeSet<String> = held_caps.intersection(&ceiling).cloned().collect();
        let expected_widening: BTreeSet<String> =
            requirements.difference(&permitted).cloned().collect();

        let res = reg.attach(actor, "ent-1", offer);
        if expected_widening.is_empty() {
            prop_assert_eq!(res, Ok(()));
            // Staged attach is not active until begin_tick().
            prop_assert!(reg.attachment("ent-1", "lib-hash-1").is_none());
            let snap = reg.begin_tick();
            prop_assert!(snap.is_attached("ent-1", "lib-hash-1"));
        } else {
            prop_assert_eq!(
                res,
                Err(AttachRefusal::CapabilityWidening {
                    widening: expected_widening,
                })
            );
            let snap = reg.begin_tick();
            prop_assert!(!snap.is_attached("ent-1", "lib-hash-1"));
        }
    }

    /// Prior `TickSnapshot`s stay isolated across mid-tick detaches; detached
    /// state becomes inert (`InertReason::Detached`) and revives intact on
    /// same-major reattach.
    #[test]
    fn prop_library_attach_tick_snapshot_isolation_and_detach_revival(
        major in 1u64..=100u64,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let mut reg = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "item".to_owned(),
            owner: "alice".to_owned(),
            held_caps: BTreeSet::new(),
        });
        let offer = LibraryOffer {
            library_id: "lib-1".to_owned(),
            version: LibraryVersion {
                major,
                minor: 0,
                patch: 0,
            },
            requirements: BTreeSet::new(),
            declares_migration: false,
        };

        prop_assert_eq!(reg.attach("alice", "ent-1", offer.clone()), Ok(()));
        let snap1 = reg.begin_tick();
        prop_assert!(snap1.is_attached("ent-1", "lib-1"));
        prop_assert_eq!(reg.put_state("ent-1", "lib-1", payload.clone()), Ok(()));
        prop_assert_eq!(reg.get_state("ent-1", "lib-1"), Some(payload.as_slice()));

        // Stage detach mid-tick: live state & snap1 remain intact until boundary.
        prop_assert_eq!(reg.detach("alice", "ent-1", "lib-1"), Ok(()));
        prop_assert!(snap1.is_attached("ent-1", "lib-1"));
        prop_assert_eq!(reg.get_state("ent-1", "lib-1"), Some(payload.as_slice()));

        let snap2 = reg.begin_tick();
        prop_assert!(snap1.is_attached("ent-1", "lib-1"));
        prop_assert!(!snap2.is_attached("ent-1", "lib-1"));
        prop_assert_eq!(reg.get_state("ent-1", "lib-1"), None);

        let inert = reg.inert_entries("ent-1", "lib-1", major);
        prop_assert_eq!(inert.len(), 1);
        prop_assert_eq!(inert[0].reason, InertReason::Detached);
        prop_assert!(!inert[0].flagged());
        prop_assert_eq!(&inert[0].bytes, &payload);

        // Reattach same major version -> revives detached state.
        prop_assert_eq!(reg.attach("alice", "ent-1", offer), Ok(()));
        let snap3 = reg.begin_tick();
        prop_assert!(snap3.is_attached("ent-1", "lib-1"));
        prop_assert_eq!(reg.get_state("ent-1", "lib-1"), Some(payload.as_slice()));
        prop_assert!(reg.inert_entries("ent-1", "lib-1", major).is_empty());
    }

    /// Minor upgrade carries state live iff `declares_migration == true`;
    /// without a declared migration, state becomes inert and flagged.
    #[test]
    fn prop_library_attach_minor_upgrade_migration_vs_flagged_inert(
        major in 1u64..=50u64,
        minor in 0u64..=50u64,
        delta in 1u64..=10u64,
        declares_migration in any::<bool>(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let mut reg = AttachmentRegistry::new(BTreeSet::new(), BTreeMap::new());
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "item".to_owned(),
            owner: "alice".to_owned(),
            held_caps: BTreeSet::new(),
        });

        let v1 = LibraryOffer {
            library_id: "lib-m".to_owned(),
            version: LibraryVersion {
                major,
                minor,
                patch: 0,
            },
            requirements: BTreeSet::new(),
            declares_migration: false,
        };
        prop_assert_eq!(reg.attach("alice", "ent-1", v1), Ok(()));
        let _ = reg.begin_tick();
        prop_assert_eq!(reg.put_state("ent-1", "lib-m", payload.clone()), Ok(()));

        let v2 = LibraryOffer {
            library_id: "lib-m".to_owned(),
            version: LibraryVersion {
                major,
                minor: minor + delta,
                patch: 0,
            },
            requirements: BTreeSet::new(),
            declares_migration,
        };
        prop_assert_eq!(reg.attach("alice", "ent-1", v2), Ok(()));
        let _ = reg.begin_tick();

        if declares_migration {
            prop_assert_eq!(reg.get_state("ent-1", "lib-m"), Some(payload.as_slice()));
            prop_assert!(reg.inert_entries("ent-1", "lib-m", major).is_empty());
        } else {
            prop_assert_eq!(reg.get_state("ent-1", "lib-m"), None);
            let inert = reg.inert_entries("ent-1", "lib-m", major);
            prop_assert_eq!(inert.len(), 1);
            prop_assert_eq!(inert[0].reason, InertReason::MinorUpgradeNoMigration);
            prop_assert!(inert[0].flagged());
            prop_assert_eq!(&inert[0].bytes, &payload);
        }
    }

    /// Major upgrade parks old state under `InertReason::MajorParked`; only the
    /// entity owner may adopt or drop it, and adoption refuses to overwrite
    /// existing live state.
    #[test]
    fn prop_library_attach_major_upgrade_park_adopt_and_owner_drop(
        major in 1u64..=50u64,
        adopt_instead_of_drop in any::<bool>(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let mut attach_capable = BTreeMap::new();
        let mut authors = BTreeSet::new();
        authors.insert("author-1".to_owned());
        attach_capable.insert("item".to_owned(), authors);

        let mut reg = AttachmentRegistry::new(BTreeSet::new(), attach_capable);
        reg.register_entity(EntityRecord {
            entity_id: "ent-1".to_owned(),
            class: "item".to_owned(),
            owner: "owner-1".to_owned(),
            held_caps: BTreeSet::new(),
        });

        let v1 = LibraryOffer {
            library_id: "lib-maj".to_owned(),
            version: LibraryVersion {
                major,
                minor: 0,
                patch: 0,
            },
            requirements: BTreeSet::new(),
            declares_migration: false,
        };
        prop_assert_eq!(reg.attach("owner-1", "ent-1", v1), Ok(()));
        let _ = reg.begin_tick();
        prop_assert_eq!(reg.put_state("ent-1", "lib-maj", payload.clone()), Ok(()));

        let v2 = LibraryOffer {
            library_id: "lib-maj".to_owned(),
            version: LibraryVersion {
                major: major + 1,
                minor: 0,
                patch: 0,
            },
            requirements: BTreeSet::new(),
            declares_migration: true,
        };
        prop_assert_eq!(reg.attach("author-1", "ent-1", v2), Ok(()));
        let _ = reg.begin_tick();

        prop_assert_eq!(reg.get_state("ent-1", "lib-maj"), None);
        let parked = reg.inert_entries("ent-1", "lib-maj", major);
        prop_assert_eq!(parked.len(), 1);
        prop_assert_eq!(parked[0].reason, InertReason::MajorParked);
        prop_assert_eq!(&parked[0].bytes, &payload);

        // Class-capable author is NOT owner -> refused on both adopt and drop.
        prop_assert_eq!(
            reg.adopt_parked("author-1", "ent-1", "lib-maj", major),
            Err(StateDecisionRefusal::NotOwner {
                actor: "author-1".to_owned(),
            })
        );
        prop_assert_eq!(
            reg.drop_inert("author-1", "ent-1", "lib-maj", major),
            Err(StateDecisionRefusal::NotOwner {
                actor: "author-1".to_owned(),
            })
        );

        if adopt_instead_of_drop {
            prop_assert_eq!(reg.adopt_parked("owner-1", "ent-1", "lib-maj", major), Ok(()));
            prop_assert_eq!(reg.get_state("ent-1", "lib-maj"), Some(payload.as_slice()));
            prop_assert_eq!(
                reg.adopt_parked("owner-1", "ent-1", "lib-maj", major),
                Err(StateDecisionRefusal::LiveStatePresent)
            );
        } else {
            prop_assert_eq!(reg.drop_inert("owner-1", "ent-1", "lib-maj", major), Ok(1));
            prop_assert!(reg.inert_entries("ent-1", "lib-maj", major).is_empty());
        }
    }
}
