//! Contract tests pinning `id_caps::composition_purity` against the
//! `WANTS_PROTOCOL.md` capability-composition & purity boundary specification.
//!
//! `WANTS_PROTOCOL.md` currently has zero references to `composition_purity`
//! (`CompositionMode`, `CapabilityProfile`, `evaluate`,
//! `check_cross_boundary_call`, `check_integrated_import`, `build_ledgers`,
//! `evaluate_dual_vector`, `evaluate_workspace_purity`, and
//! `evaluate_purity_regression_gate`). These tests lock the existing
//! fail-closed containment vs. upsert-union algebra, B1/B2/B3 breach
//! escalation, and multi-slot regression gate invariants until
//! `WANTS_PROTOCOL.md` documents the composition purity contract.

use std::collections::BTreeSet;

use id_caps::cap_class::{CLASS_DEVICE_SCREEN, CLASS_EXEC_PYTHON, CLASS_NET_OUT, CLASS_UNKNOWN};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionLedgers, CompositionMode, EmbedBreach,
    ISOLATION_BOUNDARY_VIOLATION, IntegratedImportRefusal, PinnedPurityEnvelope, PinnedSlotCeiling,
    PurityRegression, SlotBadgeKind, SlotCompositionSpec, build_ledgers, check_cross_boundary_call,
    check_integrated_import, evaluate, evaluate_dual_vector, evaluate_purity_regression_gate,
    evaluate_workspace_purity, profile_purity_level,
};
use id_caps::library_gate::GateInputs;
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ClosureEntry, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::world_caps::{
    CapError, Decision, PROVIDER_REGISTRY, ProviderRegistry, PurityLevel, UNKNOWN_CAP_USAGE_KEY,
    catalog_names,
};
use proptest::prelude::*;

fn str_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().copied().map(ToOwned::to_owned).collect()
}

fn class_set<'a>(items: &[&'a str]) -> BTreeSet<&'a str> {
    items.iter().copied().collect()
}

fn sample_resolution(reqs: &[&str]) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "layout-host".to_owned(),
        library_name: "python-helper".to_owned(),
        library_version: "0.1.0".to_owned(),
        manifest_hash: "blake3:helper1".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: vec![ClosureEntry {
            name: "python-helper".to_owned(),
            hash: "blake3:helper1".to_owned(),
        }],
        transitive_requirements: reqs
            .iter()
            .map(|name| PlatformRequirement {
                name: (*name).to_owned(),
                version_pin: None,
            })
            .collect(),
        checked_surface: Some(CheckedSurface {
            platform: "roc-world/extended".to_owned(),
            catalog_version: "3".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

#[test]
fn composition_mode_wire_labels_serde_and_predicates_are_stable() -> Result<(), String> {
    assert!(CompositionMode::Embed.is_embed());
    assert!(!CompositionMode::Embed.is_integrate());
    assert_eq!(CompositionMode::Embed.as_str(), "embed");

    assert!(CompositionMode::Integrate.is_integrate());
    assert!(!CompositionMode::Integrate.is_embed());
    assert_eq!(CompositionMode::Integrate.as_str(), "integrate");

    for (mode, wire) in [
        (CompositionMode::Embed, "\"embed\""),
        (CompositionMode::Integrate, "\"integrate\""),
    ] {
        let encoded = serde_json::to_string(&mode).map_err(|err| format!("serialize: {err}"))?;
        assert_eq!(encoded, wire);
        let decoded: CompositionMode =
            serde_json::from_str(&encoded).map_err(|err| format!("deserialize: {err}"))?;
        assert_eq!(decoded, mode);
    }
    Ok(())
}

#[test]
fn capability_profile_fail_closed_wildcard_unregistered_unknown_and_helpers() {
    let empty = CapabilityProfile::empty_pure();
    assert!(empty.certified);
    assert!(empty.is_pure());
    assert!(empty.is_empty());
    assert_eq!(empty.pure_count(), 0);
    assert_eq!(empty.impure_count(), 0);
    assert_eq!(empty.total_count(), 0);
    assert!(!empty.contains("LayoutPure"));

    let wildcard = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["*"]));
    assert!(wildcard.certified);
    assert!(!wildcard.is_pure());
    assert!(!wildcard.impure.is_empty());
    assert_eq!(
        wildcard.total_count(),
        wildcard.pure_count() + wildcard.impure_count()
    );

    let empty_registry = ProviderRegistry::new(&[]);
    let wildcard_empty = CapabilityProfile::from_names(&empty_registry, &str_set(&["*"]));
    assert!(!wildcard_empty.is_pure());
    assert!(wildcard_empty.impure.contains("*"));

    let unregistered =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["future.unregistered.cap"]));
    assert!(unregistered.certified);
    assert!(!unregistered.is_pure());
    assert!(unregistered.contains("future.unregistered.cap"));
    assert_eq!(
        unregistered.message_set(&PROVIDER_REGISTRY, &BTreeSet::new()),
        class_set(&[CLASS_UNKNOWN])
    );

    let unknown =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&[UNKNOWN_CAP_USAGE_KEY]));
    assert!(!unknown.certified);
    assert!(!unknown.is_pure());
    assert!(unknown.impure.contains(UNKNOWN_CAP_USAGE_KEY));

    let merged = empty.upsert(&unknown);
    assert!(!merged.certified);
    assert!(!merged.is_pure());
    assert_eq!(merged.all(), str_set(&[UNKNOWN_CAP_USAGE_KEY]));
}

#[test]
fn evaluate_embed_isolates_and_integrate_unifies_disclosures() {
    let parent = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &str_set(&["Screen", "LayoutPure", "layout.self"]),
    );
    let child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &str_set(&["Qr", "exec.python", "net.connect"]),
    );

    let embedded = evaluate(CompositionMode::Embed, &parent, &child, &PROVIDER_REGISTRY);
    assert!(embedded.is_isolated());
    assert!(!embedded.is_unified());
    assert!(!embedded.allow_direct_ipc);
    assert_eq!(embedded.parent_effective, parent);
    assert_eq!(embedded.child_effective, child);
    assert!(embedded.unified.is_none());
    assert!(embedded.unified_disclosure.is_none());
    assert_eq!(
        embedded.parent_disclosure,
        class_set(&[CLASS_DEVICE_SCREEN])
    );
    assert_eq!(
        embedded.child_disclosure,
        class_set(&[CLASS_EXEC_PYTHON, CLASS_NET_OUT])
    );

    let integrated = evaluate(
        CompositionMode::Integrate,
        &parent,
        &child,
        &PROVIDER_REGISTRY,
    );
    assert!(!integrated.is_isolated());
    assert!(integrated.is_unified());
    assert!(integrated.allow_direct_ipc);
    assert!(!integrated.parent_effective.is_pure());
    assert_eq!(integrated.parent_effective, integrated.child_effective);
    assert_eq!(
        integrated.unified.as_ref(),
        Some(&integrated.parent_effective)
    );
    let expected_disclosure = class_set(&[CLASS_DEVICE_SCREEN, CLASS_EXEC_PYTHON, CLASS_NET_OUT]);
    assert_eq!(integrated.parent_disclosure, expected_disclosure);
    assert_eq!(integrated.child_disclosure, expected_disclosure);
    assert_eq!(integrated.unified_disclosure, Some(expected_disclosure));
}

#[test]
fn cross_boundary_call_enforces_isolation_boundary_violation_wire_code() -> Result<(), String> {
    assert_eq!(ISOLATION_BOUNDARY_VIOLATION, "isolation_boundary_violation");

    let refusal = match check_cross_boundary_call(
        CompositionMode::Embed,
        "layout-host",
        "child-worker",
        "ipc.call",
    ) {
        Ok(()) => return Err("Embed cross-boundary call must fail closed".to_owned()),
        Err(refusal) => refusal,
    };
    assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
    assert_eq!(refusal.source_app, "layout-host");
    assert_eq!(refusal.target_app, "child-worker");
    assert_eq!(refusal.capability, "ipc.call");

    let cap_err = refusal.to_cap_error();
    assert_eq!(cap_err.code(), "cap_denied");
    assert_eq!(
        cap_err.reason().map(String::as_str),
        Some(ISOLATION_BOUNDARY_VIOLATION)
    );
    let rendered = format!("{refusal}");
    assert!(rendered.contains(ISOLATION_BOUNDARY_VIOLATION));
    assert!(rendered.contains("layout-host"));
    assert!(rendered.contains("child-worker"));

    check_cross_boundary_call(
        CompositionMode::Integrate,
        "layout-host",
        "child-worker",
        "ipc.call",
    )
    .map_err(|err| format!("Integrate cross-boundary call should succeed: {err}"))?;
    Ok(())
}

#[test]
fn check_integrated_import_enforces_library_gate_purity_policy_and_diff() -> Result<(), String> {
    let parent = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &str_set(&["Screen", "LayoutPure", "layout.self"]),
    );
    let impure_record = sample_resolution(&["exec.python"]);

    let unrequested_inputs = GateInputs {
        platform_surface: str_set(&["Screen", "LayoutPure", "layout.self", "exec.python"]),
        world_requested: str_set(&["Screen", "LayoutPure", "layout.self"]),
        discovered_used: str_set(&["exec.python"]),
        discovered_used_certified: true,
        require_checked: true,
    };
    let gate_refused = check_integrated_import(
        &impure_record,
        &PROVIDER_REGISTRY,
        &unrequested_inputs,
        &parent,
        Some(&class_set(&[CLASS_DEVICE_SCREEN])),
        false,
    );
    assert!(!gate_refused.accepted);
    assert!(matches!(
        gate_refused.refusal,
        Some(IntegratedImportRefusal::Gate(_))
    ));
    assert!(gate_refused.outcome.is_none());
    assert!(gate_refused.diff.is_none());

    let requested_inputs = GateInputs {
        platform_surface: str_set(&["Screen", "LayoutPure", "layout.self", "exec.python"]),
        world_requested: str_set(&["Screen", "LayoutPure", "layout.self", "exec.python"]),
        discovered_used: str_set(&["exec.python"]),
        discovered_used_certified: true,
        require_checked: true,
    };
    let purity_refused = check_integrated_import(
        &impure_record,
        &PROVIDER_REGISTRY,
        &requested_inputs,
        &parent,
        Some(&class_set(&[CLASS_DEVICE_SCREEN])),
        true,
    );
    assert!(!purity_refused.accepted);
    assert!(matches!(
        purity_refused.refusal,
        Some(IntegratedImportRefusal::PurityViolation {
            ref impure_caps,
            certified: true,
        }) if impure_caps == &str_set(&["exec.python"])
    ));

    let accepted = check_integrated_import(
        &impure_record,
        &PROVIDER_REGISTRY,
        &requested_inputs,
        &parent,
        Some(&class_set(&[CLASS_DEVICE_SCREEN])),
        false,
    );
    assert!(accepted.accepted);
    assert!(accepted.refusal.is_none());
    let diff = accepted
        .diff
        .as_ref()
        .ok_or_else(|| "expected unified CapDiff when baseline supplied".to_owned())?;
    assert!(diff.triggers());
    assert_eq!(diff.new_classes, [CLASS_EXEC_PYTHON]);

    let pure_record = sample_resolution(&["Qr"]);
    let pure_inputs = GateInputs {
        platform_surface: str_set(&["Screen", "LayoutPure", "Qr"]),
        world_requested: str_set(&["Screen", "LayoutPure", "Qr"]),
        discovered_used: BTreeSet::new(),
        discovered_used_certified: true,
        require_checked: true,
    };
    let pure_ok = check_integrated_import(
        &pure_record,
        &PROVIDER_REGISTRY,
        &pure_inputs,
        &parent,
        Some(&class_set(&[CLASS_DEVICE_SCREEN])),
        true,
    );
    assert!(pure_ok.accepted);
    let pure_outcome = pure_ok
        .outcome
        .as_ref()
        .ok_or_else(|| "expected outcome for pure integrated import".to_owned())?;
    assert!(pure_outcome.parent_effective.is_pure());
    let pure_diff = pure_ok
        .diff
        .as_ref()
        .ok_or_else(|| "expected diff for pure integrated import".to_owned())?;
    assert!(!pure_diff.triggers());
    Ok(())
}

#[test]
fn build_ledgers_provisions_isolated_vs_unified_ledgers_under_ceiling() -> Result<(), String> {
    let ceiling = catalog_names();
    let parent_grants = str_set(&["layout.self", "embed.slot"]);
    let child_grants = str_set(&["exec.python", "net.connect"]);

    match build_ledgers(
        CompositionMode::Embed,
        &parent_grants,
        &child_grants,
        &ceiling,
    ) {
        CompositionLedgers::Isolated {
            mut parent,
            mut child,
        } => {
            assert_eq!(parent.decide("layout.self"), Decision::Allow);
            assert_eq!(
                parent.decide("exec.python"),
                Decision::Deny(CapError::denied())
            );
            assert_eq!(child.decide("exec.python"), Decision::Allow);
            assert_eq!(
                child.decide("layout.self"),
                Decision::Deny(CapError::denied())
            );
        }
        CompositionLedgers::Unified(_) => {
            return Err("Embed mode must return isolated ledgers".to_owned());
        }
    }

    match build_ledgers(
        CompositionMode::Integrate,
        &parent_grants,
        &child_grants,
        &ceiling,
    ) {
        CompositionLedgers::Unified(mut unified) => {
            assert_eq!(unified.decide("layout.self"), Decision::Allow);
            assert_eq!(unified.decide("exec.python"), Decision::Allow);
            assert_eq!(unified.decide("net.connect"), Decision::Allow);
        }
        CompositionLedgers::Isolated { .. } => {
            return Err("Integrate mode must return a unified ledger".to_owned());
        }
    }
    Ok(())
}

#[test]
fn dual_vector_purity_enforces_theorem_1_theorem_2_and_b1_b2_b3_breaches() {
    let uncertified =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&[UNKNOWN_CAP_USAGE_KEY]));
    assert_eq!(
        profile_purity_level(&uncertified, &PROVIDER_REGISTRY),
        PurityLevel::UnscopedImpure
    );

    let pure_host =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["Screen", "LayoutPure"]));
    let fetch_child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["http.fetch"]));

    // Clean Embed (Theorem 2): host remains L1Pure while envelope lifts to L5FetchImpure.
    let clean_embed = evaluate_dual_vector(
        CompositionMode::Embed,
        &pure_host,
        &fetch_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert_eq!(clean_embed.self_level, PurityLevel::L1Pure);
    assert_eq!(clean_embed.envelope_level, PurityLevel::L5FetchImpure);
    assert!(clean_embed.breaches.is_empty());
    assert!(!clean_embed.escalated_to_integrate);

    // Integrate (Theorem 1): self_level == envelope_level == join.
    let integrated = evaluate_dual_vector(
        CompositionMode::Integrate,
        &pure_host,
        &fetch_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert_eq!(integrated.self_level, PurityLevel::L5FetchImpure);
    assert_eq!(integrated.envelope_level, PurityLevel::L5FetchImpure);
    assert!(integrated.breaches.is_empty());
    assert!(!integrated.escalated_to_integrate);

    // B1 explicit shared writable channel (empty string ignored) escalates to Integrate.
    let b1_explicit = evaluate_dual_vector(
        CompositionMode::Embed,
        &pure_host,
        &fetch_child,
        &str_set(&["", "shared-bus"]),
        &PROVIDER_REGISTRY,
    );
    assert!(b1_explicit.escalated_to_integrate);
    assert_eq!(b1_explicit.self_level, PurityLevel::L5FetchImpure);
    assert_eq!(
        b1_explicit.breaches,
        vec![EmbedBreach::SharedWritableChannel {
            channel: "shared-bus".to_owned(),
        }]
    );

    // B1 implicit clipboard channel across parent & child escalates to Integrate.
    let clip_host =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["Screen", "clipboard.read"]));
    let clip_child = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &str_set(&["clipboard.write", "http.fetch"]),
    );
    let b1_clipboard = evaluate_dual_vector(
        CompositionMode::Embed,
        &clip_host,
        &clip_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert!(b1_clipboard.escalated_to_integrate);
    assert!(
        b1_clipboard
            .breaches
            .contains(&EmbedBreach::SharedWritableChannel {
                channel: "clipboard".to_owned(),
            })
    );

    // B2 layout introspection lifts self_level to at least L4GraphContained without Integrate escalation.
    let b2_host = CapabilityProfile::from_names(
        &PROVIDER_REGISTRY,
        &str_set(&["Screen", "layout.inspect.page"]),
    );
    let b2 = evaluate_dual_vector(
        CompositionMode::Embed,
        &b2_host,
        &fetch_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert!(!b2.escalated_to_integrate);
    assert!(b2.self_level >= PurityLevel::L4GraphContained);
    assert_eq!(b2.envelope_level, PurityLevel::L5FetchImpure);
    assert!(b2.breaches.iter().any(|breach| matches!(
        breach,
        EmbedBreach::LayoutIntrospectionEscalation { capabilities }
            if capabilities.contains("layout.inspect.page")
    )));

    // B3 cross-slot bridge capability escalates to Integrate.
    let b3_host =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["Screen", "portal.send"]));
    let b3 = evaluate_dual_vector(
        CompositionMode::Embed,
        &b3_host,
        &fetch_child,
        &BTreeSet::new(),
        &PROVIDER_REGISTRY,
    );
    assert!(b3.escalated_to_integrate);
    assert_eq!(b3.self_level, b3.envelope_level);
    assert!(b3.breaches.iter().any(|breach| matches!(
        breach,
        EmbedBreach::CrossSlotPayloadProxy { capabilities }
            if capabilities.contains("portal.send")
    )));
}

#[test]
fn workspace_purity_merges_duplicate_slots_conservatively_and_preserves_lattice()
-> Result<(), String> {
    let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["Screen"]));
    let pure_child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["Qr"]));
    let fetch_child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["http.fetch"]));

    let slots = vec![
        SlotCompositionSpec {
            slot_id: "slot-a".to_owned(),
            app_id: "decoy-pure".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: pure_child,
            shared_writable_channels: BTreeSet::new(),
        },
        SlotCompositionSpec {
            slot_id: "slot-a".to_owned(),
            app_id: "real-fetch".to_owned(),
            mode: CompositionMode::Integrate,
            child_profile: fetch_child,
            shared_writable_channels: str_set(&["kv-bus"]),
        },
    ];

    let env = evaluate_workspace_purity(&host, &slots, &PROVIDER_REGISTRY);
    assert!(env.self_level <= env.envelope_level);
    assert_eq!(env.self_level, PurityLevel::L5FetchImpure);
    assert_eq!(env.envelope_level, PurityLevel::L5FetchImpure);
    assert_eq!(env.slots.len(), 1);
    let merged = env
        .slots
        .get("slot-a")
        .ok_or_else(|| "expected merged slot-a entry".to_owned())?;
    assert_eq!(merged.app_id, "decoy-pure+real-fetch");
    assert_eq!(merged.mode, CompositionMode::Integrate);
    assert_eq!(merged.child_level, PurityLevel::L5FetchImpure);
    Ok(())
}

#[test]
fn purity_regression_gate_covers_unchanged_improved_escalated_added_removed() {
    let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["Screen"]));
    let pure_child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["Qr"]));
    let fetch_child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&["http.fetch"]));
    let uncertified_child =
        CapabilityProfile::from_names(&PROVIDER_REGISTRY, &str_set(&[UNKNOWN_CAP_USAGE_KEY]));

    let baseline_slots = vec![
        SlotCompositionSpec {
            slot_id: "slot-1".to_owned(),
            app_id: "widget-a".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: fetch_child.clone(),
            shared_writable_channels: BTreeSet::new(),
        },
        SlotCompositionSpec {
            slot_id: "slot-2".to_owned(),
            app_id: "widget-b".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: pure_child.clone(),
            shared_writable_channels: BTreeSet::new(),
        },
    ];
    let baseline_env = evaluate_workspace_purity(&host, &baseline_slots, &PROVIDER_REGISTRY);
    let pinned = PinnedPurityEnvelope::from_workspace(&baseline_env, false);

    // Unchanged passes cleanly.
    let unchanged =
        evaluate_purity_regression_gate(&pinned, &host, &baseline_slots, &PROVIDER_REGISTRY);
    assert!(unchanged.passed);
    assert!(!unchanged.requires_confirmation);
    assert!(
        unchanged
            .slot_badges
            .iter()
            .all(|badge| badge.kind == SlotBadgeKind::Unchanged)
    );

    // Slot-1 improves (L5FetchImpure -> L1Pure) and slot-2 is removed: still passes.
    let improved_slots = vec![SlotCompositionSpec {
        slot_id: "slot-1".to_owned(),
        app_id: "widget-a".to_owned(),
        mode: CompositionMode::Embed,
        child_profile: pure_child.clone(),
        shared_writable_channels: BTreeSet::new(),
    }];
    let improved =
        evaluate_purity_regression_gate(&pinned, &host, &improved_slots, &PROVIDER_REGISTRY);
    assert!(improved.passed);
    assert_eq!(improved.slot_badges.len(), 2);
    assert_eq!(improved.slot_badges[0].kind, SlotBadgeKind::Improved);
    assert_eq!(improved.slot_badges[1].kind, SlotBadgeKind::RemovedSlot);

    // Slot-2 escalates to UnscopedImpure and slot-3 is added while allow_new_unpinned_slots=false.
    let regressed_slots = vec![
        SlotCompositionSpec {
            slot_id: "slot-1".to_owned(),
            app_id: "widget-a".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: fetch_child,
            shared_writable_channels: BTreeSet::new(),
        },
        SlotCompositionSpec {
            slot_id: "slot-2".to_owned(),
            app_id: "widget-b".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: uncertified_child,
            shared_writable_channels: BTreeSet::new(),
        },
        SlotCompositionSpec {
            slot_id: "slot-3".to_owned(),
            app_id: "widget-c".to_owned(),
            mode: CompositionMode::Embed,
            child_profile: pure_child,
            shared_writable_channels: BTreeSet::new(),
        },
    ];
    let regressed =
        evaluate_purity_regression_gate(&pinned, &host, &regressed_slots, &PROVIDER_REGISTRY);
    assert!(!regressed.passed);
    assert!(regressed.requires_confirmation);
    assert!(regressed.regressions.iter().any(|reg| matches!(
        reg,
        PurityRegression::SlotNewlyUnscopedImpure { slot_id, .. } if slot_id == "slot-2"
    )));
    assert!(regressed.regressions.iter().any(|reg| matches!(
        reg,
        PurityRegression::UnpinnedSlotAdded { slot_id, .. } if slot_id == "slot-3"
    )));
    assert_eq!(
        regressed.slot_badges[1].kind,
        SlotBadgeKind::NewlyUnscopedImpure
    );
    assert_eq!(regressed.slot_badges[2].kind, SlotBadgeKind::AddedSlot);

    // Verify PinnedSlotCeiling serde round-trip is stable.
    let ceiling = PinnedSlotCeiling {
        app_id: "widget-a".to_owned(),
        mode: CompositionMode::Embed,
        max_level: PurityLevel::L5FetchImpure,
        allow_breaches: false,
    };
    assert!(serde_json::to_string(&ceiling).is_ok());
}

fn cap_name_set() -> impl Strategy<Value = BTreeSet<String>> {
    let names: Vec<String> = PROVIDER_REGISTRY
        .ordered_names()
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    proptest::collection::btree_set(proptest::sample::select(names), 0..=6)
}

proptest! {
    #[test]
    fn dual_vector_always_satisfies_self_le_envelope(
        parent_names in cap_name_set(),
        child_names in cap_name_set(),
        integrate in any::<bool>(),
    ) {
        let parent = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &parent_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        let mode = if integrate {
            CompositionMode::Integrate
        } else {
            CompositionMode::Embed
        };
        let vec = evaluate_dual_vector(
            mode,
            &parent,
            &child,
            &BTreeSet::new(),
            &PROVIDER_REGISTRY,
        );
        prop_assert!(vec.self_level <= vec.envelope_level);
        if integrate {
            prop_assert_eq!(vec.self_level, vec.envelope_level);
            prop_assert!(!vec.escalated_to_integrate);
        }
    }

    #[test]
    fn workspace_purity_always_satisfies_self_le_envelope(
        host_names in cap_name_set(),
        child_a_names in cap_name_set(),
        child_b_names in cap_name_set(),
        mode_a_integrate in any::<bool>(),
        mode_b_integrate in any::<bool>(),
    ) {
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_names);
        let slots = vec![
            SlotCompositionSpec {
                slot_id: "slot-a".to_owned(),
                app_id: "app-a".to_owned(),
                mode: if mode_a_integrate {
                    CompositionMode::Integrate
                } else {
                    CompositionMode::Embed
                },
                child_profile: CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_a_names),
                shared_writable_channels: BTreeSet::new(),
            },
            SlotCompositionSpec {
                slot_id: "slot-b".to_owned(),
                app_id: "app-b".to_owned(),
                mode: if mode_b_integrate {
                    CompositionMode::Integrate
                } else {
                    CompositionMode::Embed
                },
                child_profile: CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_b_names),
                shared_writable_channels: BTreeSet::new(),
            },
        ];
        let env = evaluate_workspace_purity(&host, &slots, &PROVIDER_REGISTRY);
        prop_assert!(env.self_level <= env.envelope_level);
        prop_assert_eq!(env.slots.len(), 2);
    }
}
