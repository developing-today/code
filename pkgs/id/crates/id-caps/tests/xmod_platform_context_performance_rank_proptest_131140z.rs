//! Cross-module property-based tests for `platform_context` and `performance_rank`.
//!
//! Covers explicit platform capability ceilings, context narrowing monotonicity,
//! library ceiling violation reporting, static performance rank monotonicity,
//! and petname trust shield decisions (`Refs #4403`, `Refs #25105`).

use std::collections::BTreeSet;

use id_caps::declaration::ContractVersion;
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_context::{
    CeilingTable, CeilingViolation, ContextError, LibraryManifest, PlatformContext, PlatformTarget,
    check_library,
};
use proptest::prelude::*;

fn arb_rank() -> impl Strategy<Value = PerformanceRank> {
    prop_oneof![
        Just(PerformanceRank::Excellent),
        Just(PerformanceRank::Good),
        Just(PerformanceRank::Medium),
        Just(PerformanceRank::Poor),
        Just(PerformanceRank::VeryPoor),
    ]
}

fn arb_trust() -> impl Strategy<Value = PetnameTrust> {
    prop_oneof![
        Just(PetnameTrust::Trusted),
        Just(PetnameTrust::Known),
        Just(PetnameTrust::Stranger),
        Just(PetnameTrust::Untrusted),
    ]
}

fn arb_measurement() -> impl Strategy<Value = PerformanceMeasurement> {
    (
        0u64..=(6u64 << 30),
        0u64..=8_000_000,
        0u64..=(700u64 << 20),
        0u64..=40_000,
    )
        .prop_map(
            |(wasm_memory_bytes, per_tick_fuel, blob_download_bytes, media_complexity)| {
                PerformanceMeasurement {
                    wasm_memory_bytes,
                    per_tick_fuel,
                    blob_download_bytes,
                    media_complexity,
                }
            },
        )
}

proptest! {
    #[test]
    fn ceiling_table_grant_require_and_narrow_monotonicity(
        major in 1u32..10,
        minor in 0u32..20,
        cap_mask in 0u8..16,
        sub_mask in 0u8..16,
    ) {
        let all_caps = ["chat.read", "chat.write", "world.presence", "world.storage"];
        let target = PlatformTarget::new("roc-web", ContractVersion { major, minor });

        let mut table = CeilingTable::new();
        table.set(target.clone(), all_caps);
        prop_assert_eq!(table.ceiling(&target).map(BTreeSet::len), Some(4));

        let granted_caps: BTreeSet<String> = all_caps
            .iter()
            .enumerate()
            .filter(|(i, _)| (cap_mask & (1u8 << i)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();

        let Ok(ctx) = PlatformContext::grant(&table, target.clone(), granted_caps.clone()) else {
            return Err(TestCaseError::fail("grant within ceiling must succeed"));
        };
        prop_assert_eq!(ctx.target(), &target);
        prop_assert_eq!(ctx.granted(), &granted_caps);

        for cap in all_caps {
            let req = ctx.require(cap);
            if granted_caps.contains(cap) {
                prop_assert!(req.is_ok());
            } else {
                prop_assert_eq!(req, Err(ContextError::NotGranted(cap.to_owned())));
            }
        }

        let narrow_caps: BTreeSet<String> = all_caps
            .iter()
            .enumerate()
            .filter(|(i, _)| (sub_mask & (1u8 << i)) != 0)
            .map(|(_, c)| (*c).to_owned())
            .collect();

        let narrowed = ctx.narrow(narrow_caps.clone());
        if narrow_caps.is_subset(&granted_caps) {
            let Ok(child) = narrowed else {
                return Err(TestCaseError::fail("narrowing to subset must succeed"));
            };
            prop_assert_eq!(child.target(), &target);
            prop_assert_eq!(child.granted(), &narrow_caps);
        } else {
            prop_assert!(matches!(narrowed, Err(ContextError::Widening(_))));
        }
    }

    #[test]
    fn check_library_reports_unknown_targets_and_above_ceiling_caps(
        major in 1u32..5,
        minor in 0u32..10,
        extra_cap in "[a-z]{3,10}\\.[a-z]{3,10}",
    ) {
        let known_target = PlatformTarget::new("known", ContractVersion { major, minor });
        let unknown_target = PlatformTarget::new("unknown", ContractVersion { major, minor: minor + 1 });

        let mut table = CeilingTable::new();
        table.set(known_target.clone(), ["chat.read"]);

        let mut requires = BTreeSet::from(["chat.read".to_owned()]);
        if extra_cap != "chat.read" {
            requires.insert(extra_cap.clone());
        }

        let manifest = LibraryManifest {
            name: "sample-lib".to_owned(),
            requires,
            targets: vec![known_target.clone(), unknown_target.clone()],
        };
        let violations = check_library(&manifest, &table);

        prop_assert!(violations.contains(&CeilingViolation::UnknownTarget(unknown_target)));
        if extra_cap != "chat.read" {
            prop_assert!(
                violations.contains(&CeilingViolation::AboveCeiling {
                    target: known_target,
                    capability: extra_cap,
                }),
                "expected AboveCeiling violation"
            );
        }
    }

    #[test]
    fn performance_rank_classify_worst_dimension_and_monotonicity(
        m in arb_measurement(),
        delta_mem in 0u64..=(256u64 << 20),
        delta_fuel in 0u64..=500_000,
        delta_blob in 0u64..=(64u64 << 20),
        delta_media in 0u64..=5_000,
    ) {
        let base_rank = classify(&m);
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes.saturating_add(delta_mem),
            per_tick_fuel: m.per_tick_fuel.saturating_add(delta_fuel),
            blob_download_bytes: m.blob_download_bytes.saturating_add(delta_blob),
            media_complexity: m.media_complexity.saturating_add(delta_media),
        };
        let heavier_rank = classify(&heavier);
        // Declaration order is best-first (Excellent < VeryPoor), so heavier >= base_rank.
        prop_assert!(heavier_rank >= base_rank);

        let single_mem = classify(&PerformanceMeasurement {
            wasm_memory_bytes: m.wasm_memory_bytes,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let single_fuel = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: m.per_tick_fuel,
            blob_download_bytes: 0,
            media_complexity: 0,
        });
        let single_blob = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: m.blob_download_bytes,
            media_complexity: 0,
        });
        let single_media = classify(&PerformanceMeasurement {
            wasm_memory_bytes: 0,
            per_tick_fuel: 0,
            blob_download_bytes: 0,
            media_complexity: m.media_complexity,
        });
        let expected = single_mem
            .max(single_fuel)
            .max(single_blob)
            .max(single_media);
        prop_assert_eq!(base_rank, expected);
    }

    #[test]
    fn shield_action_and_decision_respect_minimum_and_trust_tiers(
        m in arb_measurement(),
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let decision = shield_decision(&m, minimum, trust);
        let rank = classify(&m);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(rank, minimum, trust));

        if rank <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            match trust {
                PetnameTrust::Trusted => prop_assert_eq!(decision.action, ShieldAction::Degrade),
                PetnameTrust::Known => {
                    prop_assert_eq!(decision.action, ShieldAction::SubstituteFallback);
                }
                PetnameTrust::Stranger | PetnameTrust::Untrusted => {
                    prop_assert_eq!(decision.action, ShieldAction::Block);
                }
            }
        }
    }
}
