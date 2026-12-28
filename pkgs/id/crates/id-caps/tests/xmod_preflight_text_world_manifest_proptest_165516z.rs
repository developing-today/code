//! Cross-module property-based tests for [`id_caps::preflight_text`] and
//! [`id_caps::world_manifest`].
//!
//! Verifies manifest round-trip and plan/apply convergence, compatibility text
//! verdict parity against [`id_caps::preflight::preflight`], blocking-first
//! disagreement rendering, fail-closed refusal rendering, ceiling folding, and
//! schedule horizon enforcement.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::cap_agreement::PreflightRefusal;
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::preflight_text::{render_compatibility, render_refusal};
use id_caps::world_caps::{MAX_SCHEDULE_HORIZON_MS, default_ceiling_names};
use id_caps::world_manifest::{
    ApplyStep, WorldManifest, WorldState, apply, check_schedule_horizon, fold_reported_ceiling,
    plan, round_trip,
};
use proptest::prelude::*;

const VALID_GRANTS: [&str; 6] = [
    "time.now",
    "chat.say",
    "players",
    "kv.get",
    "kv.set",
    "blob.get",
];

fn grant_subset_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(0usize..VALID_GRANTS.len(), 0..=VALID_GRANTS.len()).prop_map(
        |indices| {
            indices
                .into_iter()
                .map(|idx| VALID_GRANTS[idx].to_owned())
                .collect()
        },
    )
}

fn schedule_map_strategy() -> impl Strategy<Value = BTreeMap<String, u64>> {
    prop::collection::btree_map(
        "[a-z][a-z0-9_-]{0,11}",
        1u64..=MAX_SCHEDULE_HORIZON_MS,
        0..=4,
    )
}

proptest! {
    #[test]
    fn manifest_round_trip_and_plan_apply_converge(
        grants in grant_subset_strategy(),
        schedules in schedule_map_strategy(),
        seed in any::<u64>(),
    ) {
        let manifest = WorldManifest {
            seed: Some(seed),
            grants: Some(grants.clone()),
            schedules: Some(schedules.clone()),
            ..WorldManifest::default()
        };

        prop_assert!(manifest.validate().is_ok());

        let rt = round_trip(&manifest);
        prop_assert!(rt.is_ok());
        if let Ok(parsed) = rt {
            prop_assert_eq!(&parsed, &manifest);
        }

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        let applied = apply(&steps, &mut state);
        prop_assert!(applied.is_ok());

        let follow_up = plan(&manifest, &state);
        prop_assert!(
            follow_up.is_empty(),
            "plan after apply must converge, got {follow_up:?}"
        );
        prop_assert_eq!(state.schedules, schedules);
    }

    #[test]
    fn manifest_grants_drive_preflight_text_verdict_and_blocking_order(
        declared_grants in grant_subset_strategy(),
        scanned_grants in grant_subset_strategy(),
        offered_grants in grant_subset_strategy(),
        certified in any::<bool>(),
    ) {
        let manifest = WorldManifest {
            grants: Some(declared_grants),
            ..WorldManifest::default()
        };
        prop_assert!(manifest.validate().is_ok());

        let mut state = WorldState::default();
        let steps = plan(&manifest, &state);
        prop_assert!(apply(&steps, &mut state).is_ok());

        let declared = DeclaredSide {
            capabilities: state.grants.into_iter().collect::<BTreeSet<_>>(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: scanned_grants.into_iter().collect::<BTreeSet<_>>(),
            certified,
        };
        let offered = OfferedSide {
            capabilities: offered_grants.into_iter().collect::<BTreeSet<_>>(),
            components: BTreeSet::new(),
        };

        let report = preflight(&declared, &scanned, &offered);
        let rendered = render_compatibility(&report);

        if report.passes() {
            prop_assert!(rendered.starts_with("Capability compatibility passed.\n"));
        } else {
            prop_assert!(rendered.starts_with("Capability compatibility blocked.\n"));
        }

        let has_blocking = report.disagreements.iter().any(|d| d.kind.is_blocking());
        let has_advisory = report.disagreements.iter().any(|d| !d.kind.is_blocking());
        if has_blocking && has_advisory {
            let advisory_pos = rendered.find("Advisory: capability");
            if let Some(adv_idx) = advisory_pos {
                let first_body_line_start = rendered
                    .find('\n')
                    .map_or(0, |newline_idx| newline_idx.saturating_add(1));
                prop_assert!(
                    adv_idx > first_body_line_start,
                    "blocking disagreements must appear before advisory lines:\n{rendered}"
                );
            }
        }
    }

    #[test]
    fn refusal_rendering_is_always_fail_closed(
        exceeded in grant_subset_strategy(),
        not_granted in grant_subset_strategy(),
        uncertified in any::<bool>(),
    ) {
        let refusal = PreflightRefusal {
            world_id: "world-alpha".to_owned(),
            release_digest: "deadbeef".to_owned(),
            client_platform: "linux-x86_64".to_owned(),
            shortfall: None,
            remediations: Vec::new(),
            unsupported_specializations: Vec::new(),
            scanned_uncertified: uncertified,
            scanned_exceeds_declared: exceeded.into_iter().collect(),
            scanned_not_granted: not_granted.into_iter().collect(),
        };

        let text = render_refusal(&refusal);
        prop_assert!(text.starts_with("Capability preflight blocked.\n"));
        prop_assert!(!text.contains("Capability compatibility passed."));
        if uncertified {
            prop_assert!(text.contains("Scan could not certify the app manifest."));
        }
    }

    #[test]
    fn ceiling_fold_and_schedule_horizon_enforce_bounds(
        reported in grant_subset_strategy(),
        now_ms in 0u64..=(u64::MAX / 4),
        offset_ms in 1u64..=(MAX_SCHEDULE_HORIZON_MS * 2),
    ) {
        let folded = fold_reported_ceiling(reported.clone());
        // #6817: only the exact default ceiling set folds to None; any
        // other list — including a strict subset and the empty list —
        // stays concrete.
        let reported_set: BTreeSet<String> = reported.iter().cloned().collect();
        if reported_set == default_ceiling_names() {
            prop_assert_eq!(folded, None);
        } else {
            prop_assert_eq!(folded, Some(reported));
        }

        let target_ms = now_ms.saturating_add(offset_ms);
        let steps = vec![ApplyStep::ScheduleAt {
            id: "tick-a".to_owned(),
            at_ms: target_ms,
        }];
        let horizon_res = check_schedule_horizon(&steps, now_ms);
        if offset_ms <= MAX_SCHEDULE_HORIZON_MS {
            prop_assert!(horizon_res.is_ok());
        } else {
            prop_assert!(horizon_res.is_err());
        }
    }
}
