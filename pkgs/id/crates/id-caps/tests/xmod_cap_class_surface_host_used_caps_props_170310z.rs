//! Cross-module property-based tests for `cap_class`, `surface_host`, and `used_caps`.
//!
//! Run 82 (`170310z`) — producer-side additive proptest suite covering:
//! - Fail-closed capability class resolution and registry completeness (`cap_class`).
//! - Analyzer-sealed `UsedCaps` construction, deterministic JSON record round-trips,
//!   purity partitioning cross-checked against `cap_class`, declared-set pairing, and
//!   end-to-end Roc app derivation (`used_caps`).
//! - Single-writer serialization, stale-decision rejection with missed-edit diffs,
//!   bounded `edit_with_retry` reconciliation/abandonment, and fail-closed poisoned-lock
//!   refusal with restart recovery (`surface_host`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use id_caps::agent_delegation::AgentId;
use id_caps::cap_class::{
    CAP_CLASS_TABLE_VERSION, CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class,
    is_known_cap_class, resolve_cap_class,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::used_caps::{UsedCaps, UsedCapsError, derive_used_caps};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, SurfaceError,
    SurfaceId, WorkSurfaces,
};
use id_caps::world_caps::{
    CATALOG_ENTRIES, PROVIDER_REGISTRY, PurityClass, PurityLevel, UNKNOWN_CAP_USAGE_KEY, is_known,
};
use proptest::prelude::*;

const TEST_WORLD: &str = "audit-world";
const TEST_T0: u64 = 1_800_000_000;

const MINIMAL_PLATFORM: &str = r#"platform ""
    requires {
        [Model : model] for program : {
            init : U64 -> model,
            update : model, U64, Str -> model,
            wants : model -> Str,
        }
    }
    exposes [Cap, Json]
    packages {}
    provides { "roc_init": init_for_host }

import Cap
import Json

init_for_host = |seed| Box.box((program.init)(seed))
"#;

const MINIMAL_JSON: &str = r#"Json := [Null, String(Str), Array(List(Json)), Object(List({ key : Str, value : Json }))].{
    encode : Json -> Str
    encode = |value| match value {
        String(text) => text
        _ => ""
    }
}
"#;

const MINIMAL_CAP: &str = r#"import Json
Cap := { next : U64 }.{
    request = |id, cap| Json.Object([{ key: "id", value: Json.String(id) }, { key: "cap", value: Json.String(cap) }])
}
"#;

const APP_HEADER: &str = "app [program] { pf: platform \"../pf/platform.roc\" }\n\nimport pf.Cap\nimport pf.Json\n\nprogram = { init, update, wants }\n\n";

fn make_agent(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn make_editor(byte: u8) -> SurfaceActor {
    SurfaceActor::agent(make_agent(byte), "participant")
}

fn make_owner() -> SurfaceActor {
    SurfaceActor::owner("owner")
}

fn make_registry() -> Result<RoleRegistry, TestCaseError> {
    let mut registry = RoleRegistry::new(TEST_WORLD);
    registry.install_starters("owner", TEST_T0);
    for byte in 1u8..=4u8 {
        if registry
            .grant("participant", make_agent(byte), "owner", TEST_T0)
            .decision
            .is_err()
        {
            return Err(TestCaseError::fail("failed to grant participant role"));
        }
    }
    Ok(registry)
}

fn make_host() -> Result<SurfaceHost, TestCaseError> {
    let mut surfaces = WorkSurfaces::new(TEST_WORLD);
    let doc_def = DocumentDefinition {
        name: "plan".to_owned(),
        conflict_model: ConflictModel::LastWriterWins,
        roles: BTreeMap::from([(
            "participant".to_owned(),
            DocumentPermissions {
                read: true,
                edit: true,
                review: true,
            },
        )]),
    };
    if surfaces
        .define_document(&make_owner(), doc_def, TEST_T0)
        .is_err()
    {
        return Err(TestCaseError::fail("failed to define test document"));
    }
    Ok(SurfaceHost::new(surfaces))
}

fn plan_surface() -> SurfaceId {
    SurfaceId::Document("plan".to_owned())
}

fn replace_op(text: &str) -> EditOp {
    EditOp::Replace {
        text: text.to_owned(),
    }
}

fn catalog_subset_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    let len = CATALOG_ENTRIES.len();
    prop::collection::vec(0..len, 0..=8).prop_map(|indices| {
        indices
            .into_iter()
            .map(|idx| CATALOG_ENTRIES[idx].name.to_owned())
            .collect()
    })
}

fn entry_points_strategy() -> impl Strategy<Value = BTreeSet<String>> {
    prop::collection::btree_set("[a-z]{1,6}\\.[a-z]{1,6}", 1..=4)
}

fn short_text_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.-]{1,24}"
}

#[allow(clippy::panic)]
fn poison_surface_host(host: &SurfaceHost) {
    let _ = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let _ = host.write(
                    &make_editor(1),
                    &plan_surface(),
                    TEST_T0,
                    |_| -> Result<(), SurfaceError> {
                        panic!("simulated writer crash for poison isolation test")
                    },
                );
            })
            .join()
    });
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Property 1: `cap_class`, `resolve_cap_class`, and `is_known_cap_class` agree
    /// on every arbitrary string and fail closed to `UNKNOWN_CAP_CLASS` for unknown ids.
    #[test]
    fn cap_class_resolution_fails_closed_for_arbitrary_ids(
        raw_id in "[a-z0-9._-]{0,32}",
        pick_known in any::<bool>(),
        known_idx in 0..CAP_CLASSES.len(),
    ) {
        prop_assert_eq!(CAP_CLASS_TABLE_VERSION, 3);
        let id = if pick_known {
            CAP_CLASSES[known_idx].id.to_owned()
        } else {
            raw_id
        };

        let looked_up = cap_class(&id);
        let resolved = resolve_cap_class(&id);
        prop_assert_eq!(is_known_cap_class(&id), looked_up.is_some());

        match looked_up {
            Some(found) => {
                prop_assert_eq!(resolved, found);
                prop_assert_eq!(resolved.id, id.as_str());
                prop_assert_eq!(resolved.disclosing(), !resolved.is_none());
                prop_assert_eq!(resolved.is_none(), id == CLASS_NONE);
                prop_assert_eq!(resolved.is_unknown(), id == CLASS_UNKNOWN);
            }
            None => {
                prop_assert_eq!(resolved, &UNKNOWN_CAP_CLASS);
                prop_assert!(resolved.is_unknown());
                prop_assert!(resolved.disclosing());
                prop_assert!(!resolved.is_none());
                prop_assert!(!resolved.is_reserved());
            }
        }
    }

    /// Property 2: Every catalog entry resolves to a known non-unknown `CapClass`,
    /// while any unregistered capability name fails closed to `UNKNOWN_CAP_CLASS`.
    #[test]
    fn cap_class_registry_fail_closed_and_catalog_completeness(
        idx in 0..CATALOG_ENTRIES.len(),
        unregistered_suffix in "[a-z0-9_]{1,20}",
    ) {
        let entry = &CATALOG_ENTRIES[idx];
        let by_manifest = entry.cap_class();
        let by_registry = PROVIDER_REGISTRY.class_for_name(entry.name);
        prop_assert_eq!(by_manifest, by_registry);
        prop_assert!(is_known_cap_class(entry.class));
        prop_assert!(!by_manifest.is_unknown());
        prop_assert_eq!(by_manifest.id, entry.class);

        let fake_name = format!("unregistered.cap.{unregistered_suffix}");
        prop_assume!(!is_known(&fake_name));
        let unknown_resolved = PROVIDER_REGISTRY.class_for_name(&fake_name);
        prop_assert_eq!(unknown_resolved, &UNKNOWN_CAP_CLASS);
        prop_assert!(unknown_resolved.is_unknown());
        prop_assert!(unknown_resolved.disclosing());
    }

    /// Property 3: `UsedCaps::new` seals `certified = true` (#25003), rejects empty
    /// entry points, and filters overlapping `used` entries out of `unreachable_refs`.
    #[test]
    fn used_caps_public_constructor_seals_certified_flag_and_validates_invariants(
        mut used in catalog_subset_strategy(),
        include_unknown in any::<bool>(),
        entry_points in entry_points_strategy(),
        partial in any::<bool>(),
        unreachable in catalog_subset_strategy(),
    ) {
        if include_unknown {
            used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }

        let forged = UsedCaps::new(
            used.clone(),
            true,
            entry_points.clone(),
            partial,
            unreachable.clone(),
        );
        prop_assert!(matches!(forged, Err(UsedCapsError::InvalidRecord(_))));

        let empty_eps = UsedCaps::new(
            used.clone(),
            false,
            BTreeSet::new(),
            partial,
            unreachable.clone(),
        );
        prop_assert!(matches!(empty_eps, Err(UsedCapsError::InvalidRecord(_))));

        let built = UsedCaps::new(
            used.clone(),
            false,
            entry_points.clone(),
            partial,
            unreachable.clone(),
        );
        let Ok(record) = built else {
            return Err(TestCaseError::fail("expected valid uncertified UsedCaps"));
        };

        prop_assert!(!record.certified());
        prop_assert_eq!(record.partial(), partial);
        prop_assert_eq!(record.used(), &used);
        prop_assert_eq!(record.entry_points(), &entry_points);
        let expected_unreachable: BTreeSet<String> = unreachable
            .into_iter()
            .filter(|name| !used.contains(name))
            .collect();
        prop_assert_eq!(record.unreachable_refs(), &expected_unreachable);
    }

    /// Property 4: `UsedCaps::to_record_string` is deterministic and round-trips
    /// losslessly through `UsedCaps::parse_record`.
    #[test]
    fn used_caps_record_roundtrip_and_determinism(
        mut used in catalog_subset_strategy(),
        include_unknown in any::<bool>(),
        entry_points in entry_points_strategy(),
        partial in any::<bool>(),
        unreachable in catalog_subset_strategy(),
        subject in "[a-z0-9/_-]{1,24}",
    ) {
        if include_unknown {
            used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let Ok(record) = UsedCaps::new(used, false, entry_points, partial, unreachable) else {
            return Err(TestCaseError::fail("valid UsedCaps construction failed"));
        };

        let serialized_a = record.to_record_string(&subject);
        let serialized_b = record.to_record_string(&subject);
        prop_assert_eq!(&serialized_a, &serialized_b);

        let parsed = UsedCaps::parse_record(&serialized_a);
        let Ok((parsed_subject, parsed_record)) = parsed else {
            return Err(TestCaseError::fail("parse_record failed on serialized record"));
        };
        prop_assert_eq!(&parsed_subject, &subject);
        prop_assert_eq!(&parsed_record, &record);
        prop_assert_eq!(parsed_record.to_record_string(&parsed_subject), serialized_a);
    }

    /// Property 5: `UsedCaps::partition_by_purity` forms a disjoint cover of `used()`,
    /// enforces fail-closed `UnscopedImpure` for uncertified records, and agrees with
    /// `cap_class` resolution.
    #[test]
    fn used_caps_purity_partition_disjoint_and_consistent_with_cap_class(
        mut used in catalog_subset_strategy(),
        include_unknown in any::<bool>(),
        entry_points in entry_points_strategy(),
        partial in any::<bool>(),
    ) {
        if include_unknown {
            used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let Ok(record) = UsedCaps::new(used.clone(), false, entry_points, partial, BTreeSet::new())
        else {
            return Err(TestCaseError::fail("valid UsedCaps construction failed"));
        };

        let partition = record.partition_by_purity();
        prop_assert!(!partition.certified);
        prop_assert!(!partition.certified_pure);
        prop_assert!(!record.is_certified_pure());
        prop_assert_eq!(partition.derived_level, PurityLevel::UnscopedImpure);

        // Disjointness and exact union cover.
        prop_assert!(partition.used_pure.is_disjoint(&partition.used_impure));
        let union: BTreeSet<String> = partition
            .used_pure
            .union(&partition.used_impure)
            .cloned()
            .collect();
        prop_assert_eq!(union, used);
        prop_assert_eq!(partition.impurities.len(), partition.used_impure.len());

        for pure_name in &partition.used_pure {
            prop_assert_eq!(PROVIDER_REGISTRY.purity_for_name(pure_name), PurityClass::Pure);
            prop_assert!(!PROVIDER_REGISTRY.class_for_name(pure_name).is_unknown());
        }
        for impure_name in &partition.used_impure {
            prop_assert!(partition.impurities.contains_key(impure_name));
            prop_assert!(matches!(
                PROVIDER_REGISTRY.purity_for_name(impure_name),
                PurityClass::Impure(_)
            ));
        }
        if include_unknown {
            prop_assert!(partition.used_impure.contains(UNKNOWN_CAP_USAGE_KEY));
            prop_assert!(PROVIDER_REGISTRY.class_for_name(UNKNOWN_CAP_USAGE_KEY).is_unknown());
        }
    }

    /// Property 6: `UsedCaps::pair_with_declared` computes exact set-difference for
    /// `under_declared` (excluding `<unknown>`), flags `unknown_use`, and suppresses
    /// `over_declared` on uncertified records.
    #[test]
    fn used_caps_pair_with_declared_set_algebra(
        mut used in catalog_subset_strategy(),
        include_unknown in any::<bool>(),
        declared in catalog_subset_strategy(),
        entry_points in entry_points_strategy(),
        partial in any::<bool>(),
    ) {
        if include_unknown {
            used.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let Ok(record) = UsedCaps::new(used.clone(), false, entry_points, partial, BTreeSet::new())
        else {
            return Err(TestCaseError::fail("valid UsedCaps construction failed"));
        };

        let pairing = record.pair_with_declared(&declared);
        let expected_under: BTreeSet<String> = used
            .iter()
            .filter(|name| name.as_str() != UNKNOWN_CAP_USAGE_KEY && !declared.contains(*name))
            .cloned()
            .collect();
        prop_assert_eq!(&pairing.under_declared, &expected_under);
        prop_assert!(!pairing.under_declared.contains(UNKNOWN_CAP_USAGE_KEY));
        prop_assert_eq!(pairing.unknown_use, include_unknown);
        prop_assert!(pairing.over_declared.is_none());
        prop_assert_eq!(pairing.partial, partial);
    }

    /// Property 7: `derive_used_caps` on a generated Roc app produces a certified record
    /// whose reachable capabilities all resolve to known `CapClass` entries and whose
    /// `pair_with_declared` exposes exact `over_declared`.
    #[test]
    fn used_caps_derive_certified_app_and_cap_class_closure(
        reachable_idxs in prop::collection::vec(0..CATALOG_ENTRIES.len(), 1..=5),
        dead_idx in 0..CATALOG_ENTRIES.len(),
        declared in catalog_subset_strategy(),
    ) {
        let reachable_names: BTreeSet<String> = reachable_idxs
            .iter()
            .map(|&idx| CATALOG_ENTRIES[idx].name.to_owned())
            .collect();
        let dead_name = CATALOG_ENTRIES[dead_idx].name.to_owned();

        let mut init_calls = String::new();
        for (i, cap_name) in reachable_names.iter().enumerate() {
            if i > 0 {
                init_calls.push_str(", ");
            }
            init_calls.push_str(&format!("Cap.request(\"r{i}\", \"{cap_name}\")"));
        }

        let app_body = format!(
            "init = |_seed| [{init_calls}]\n\n\
             dead_helper = |_x| Cap.request(\"dead\", \"{dead_name}\")\n\n\
             update = |model, _pid, _ev| model\n\n\
             wants = |_model| \"{{}}\"\n"
        );
        let files = BTreeMap::from([
            (PathBuf::from("/fx/pf/platform.roc"), MINIMAL_PLATFORM.to_owned()),
            (PathBuf::from("/fx/pf/Json.roc"), MINIMAL_JSON.to_owned()),
            (PathBuf::from("/fx/pf/Cap.roc"), MINIMAL_CAP.to_owned()),
            (PathBuf::from("/fx/app/main.roc"), format!("{APP_HEADER}{app_body}")),
        ]);

        let derived = derive_used_caps(&files, Path::new("/fx/app/main.roc"), None);
        let Ok(record) = derived else {
            return Err(TestCaseError::fail("derive_used_caps failed on valid synthetic app"));
        };

        prop_assert!(record.certified());
        prop_assert!(!record.partial());
        prop_assert_eq!(record.used(), &reachable_names);

        if reachable_names.contains(&dead_name) {
            prop_assert!(record.unreachable_refs().is_empty());
        } else {
            prop_assert!(record.unreachable_refs().contains(&dead_name));
        }

        for cap_name in record.used() {
            prop_assert!(!PROVIDER_REGISTRY.class_for_name(cap_name).is_unknown());
        }

        let pairing = record.pair_with_declared(&declared);
        let expected_over: BTreeSet<String> = declared.difference(&reachable_names).cloned().collect();
        prop_assert_eq!(pairing.over_declared, Some(expected_over));
        prop_assert!(!pairing.unknown_use);
    }

    /// Property 8: Sequential `SurfaceHost::write` edits advance revisions monotonically
    /// and reject both stale past revisions (with exact missed-edit diff length) and
    /// future revisions without mutating state.
    #[test]
    fn surface_host_sequential_edits_monotonic_revision_and_stale_rejection(
        edits in prop::collection::vec(short_text_strategy(), 1..=6),
        stale_offset in 1u64..=6,
        future_offset in 1u64..=5,
    ) {
        let registry = make_registry()?;
        let host = make_host()?;
        let actor = make_editor(1);
        let surface = plan_surface();

        let mut expected_rev = 0u64;
        for text in &edits {
            let res = host.write(&actor, &surface, TEST_T0 + expected_rev, |s| {
                s.edit_document(
                    &registry,
                    &actor,
                    "plan",
                    replace_op(text),
                    expected_rev,
                    TEST_T0 + expected_rev,
                )
            });
            expected_rev += 1;
            prop_assert_eq!(res, Ok(expected_rev));
        }

        let Some(last_text) = edits.last() else {
            return Err(TestCaseError::fail("edits vector unexpectedly empty"));
        };
        let stale_rev = expected_rev.saturating_sub(stale_offset);
        let stale_res = host.write(&make_editor(2), &surface, TEST_T0 + 100, |s| {
            s.edit_document(
                &registry,
                &make_editor(2),
                "plan",
                replace_op("stale-write"),
                stale_rev,
                TEST_T0 + 100,
            )
        });
        match stale_res {
            Err(SurfaceError::StaleDecision(stale)) => {
                prop_assert_eq!(stale.current, expected_rev);
                prop_assert_eq!(stale.decided_against, stale_rev);
                prop_assert_eq!(stale.surface, surface.clone());
                let expected_missed = usize::try_from(expected_rev - stale_rev)
                    .map_err(|_| TestCaseError::fail("revision delta overflowed usize"))?;
                prop_assert_eq!(stale.missed.len(), expected_missed);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleDecision for past rev, got {other:?}"
                )));
            }
        }

        let future_rev = expected_rev + future_offset;
        let future_res = host.write(&make_editor(2), &surface, TEST_T0 + 101, |s| {
            s.edit_document(
                &registry,
                &make_editor(2),
                "plan",
                replace_op("future-write"),
                future_rev,
                TEST_T0 + 101,
            )
        });
        match future_res {
            Err(SurfaceError::StaleDecision(stale)) => {
                prop_assert_eq!(stale.current, expected_rev);
                prop_assert_eq!(stale.decided_against, future_rev);
                prop_assert!(stale.missed.is_empty());
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleDecision for future rev, got {other:?}"
                )));
            }
        }

        let view = host
            .read(|s| s.document(&registry, &actor, "plan", TEST_T0 + 102))
            .map_err(|err| TestCaseError::fail(format!("read failed: {err:?}")))?;
        prop_assert_eq!(view.revision, expected_rev);
        prop_assert_eq!(view.content.as_str(), last_text.as_str());
    }

    /// Property 9: `SurfaceHost::edit_with_retry` bounds stale-decision retries by
    /// `max_attempts`, tracks exact rejection counts, and supports clean abandonment.
    #[test]
    fn surface_host_edit_with_retry_reconciles_bounded_conflicts_and_aborts_cleanly(
        conflicts in 0u32..=5,
        max_attempts in 1u32..=6,
        abandon_on_retry in any::<bool>(),
        final_text in short_text_strategy(),
    ) {
        let registry = make_registry()?;
        let host = make_host()?;
        let surface = plan_surface();
        let mut injected = 0u32;

        let result = host.edit_with_retry(
            &registry,
            &make_editor(2),
            "plan",
            max_attempts,
            TEST_T0,
            |view, refused| {
                if abandon_on_retry && refused.is_some() {
                    return None;
                }
                if injected < conflicts {
                    injected += 1;
                    let _ = host.write(&make_editor(1), &surface, TEST_T0, |s| {
                        s.edit_document(
                            &registry,
                            &make_editor(1),
                            "plan",
                            replace_op(&format!("rival-{injected}")),
                            view.revision,
                            TEST_T0,
                        )
                    });
                }
                Some(replace_op(&final_text))
            },
        );

        if abandon_on_retry && conflicts > 0 && max_attempts > 1 {
            prop_assert_eq!(&result, &Ok(RetryOutcome::Abandoned { rejections: 1 }));
            if let Ok(outcome) = result {
                prop_assert!(outcome.is_abandoned());
                prop_assert!(!outcome.is_edited());
                prop_assert_eq!(outcome.revision(), None);
                prop_assert_eq!(outcome.rejections(), 1);
                prop_assert!(outcome.had_conflicts());
            }
        } else if conflicts < max_attempts {
            let expected_rev = u64::from(conflicts) + 1;
            prop_assert_eq!(
                &result,
                &Ok(RetryOutcome::Edited {
                    revision: expected_rev,
                    rejections: conflicts,
                })
            );
            if let Ok(outcome) = result {
                prop_assert!(outcome.is_edited());
                prop_assert!(!outcome.is_abandoned());
                prop_assert_eq!(outcome.revision(), Some(expected_rev));
                prop_assert_eq!(outcome.rejections(), conflicts);
                prop_assert_eq!(outcome.had_conflicts(), conflicts > 0);
            }
        } else {
            match result {
                Err(SurfaceError::StaleDecision(stale)) => {
                    prop_assert_eq!(stale.current, u64::from(max_attempts));
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected StaleDecision after max_attempts, got {other:?}"
                    )));
                }
            }
        }
    }

    /// Property 10: A poisoned `SurfaceHost` fails closed for all subsequent writes
    /// with audited `EVENT_HOST_REFUSED`, continues serving reads, and recovers
    /// serialization cleanly after restart via `into_surfaces`.
    #[test]
    fn surface_host_poisoned_lock_fails_closed_for_writes_preserves_reads_and_recovers_on_restart(
        initial_text in short_text_strategy(),
        after_text in short_text_strategy(),
        refused_attempts in 1usize..=4,
    ) {
        let registry = make_registry()?;
        let host = make_host()?;
        let surface = plan_surface();

        let init_res = host.write(&make_editor(1), &surface, TEST_T0, |s| {
            s.edit_document(
                &registry,
                &make_editor(1),
                "plan",
                replace_op(&initial_text),
                0,
                TEST_T0,
            )
        });
        prop_assert_eq!(init_res, Ok(1));
        prop_assert!(host.serializes());

        poison_surface_host(&host);
        prop_assert!(!host.serializes());

        for idx in 0..refused_attempts {
            let ts = TEST_T0 + 1 + u64::try_from(idx).unwrap_or(0);
            let res = host.write(&make_editor(2), &surface, ts, |s| {
                s.edit_document(
                    &registry,
                    &make_editor(2),
                    "plan",
                    replace_op(&after_text),
                    1,
                    ts,
                )
            });
            prop_assert_eq!(res, Err(SurfaceError::HostCannotSerialize));
        }

        let retry_refused = host.edit_with_retry(
            &registry,
            &make_editor(2),
            "plan",
            3,
            TEST_T0 + 50,
            |_, _| Some(replace_op(&after_text)),
        );
        prop_assert_eq!(retry_refused, Err(SurfaceError::HostCannotSerialize));

        let refused_events: Vec<String> = host.read(|s| {
            s.events()
                .iter()
                .filter(|e| e.kind == EVENT_HOST_REFUSED)
                .map(|e| e.outcome.clone())
                .collect()
        });
        prop_assert_eq!(refused_events.len(), refused_attempts + 1);
        for outcome in &refused_events {
            prop_assert_eq!(outcome.as_str(), "refused:host_cannot_serialize");
        }

        let view = host
            .read(|s| s.document(&registry, &make_editor(2), "plan", TEST_T0 + 51))
            .map_err(|err| TestCaseError::fail(format!("read on poisoned host failed: {err:?}")))?;
        prop_assert_eq!(view.content.as_str(), initial_text.as_str());
        prop_assert_eq!(view.revision, 1);

        let restarted = SurfaceHost::new(host.into_surfaces());
        prop_assert!(restarted.serializes());
        let recovered = restarted.write(&make_editor(2), &surface, TEST_T0 + 52, |s| {
            s.edit_document(
                &registry,
                &make_editor(2),
                "plan",
                replace_op(&after_text),
                1,
                TEST_T0 + 52,
            )
        });
        prop_assert_eq!(recovered, Ok(2));
    }
}
