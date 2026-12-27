//! Cross-module property-based tests for `platform_operand` and `performance_rank`
//! (batch 20261227-044856z, Refs #4403, Refs #25105).

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn make_profile(pure: &[&str], impure: &[&str]) -> CapabilityProfile {
    CapabilityProfile {
        pure: pure.iter().map(|s| (*s).to_owned()).collect(),
        impure: impure.iter().map(|s| (*s).to_owned()).collect(),
        certified: true,
    }
}

fn make_platform(components: &[&str], offered: &[&str]) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: "desk".to_owned(),
        identity: ProviderIdentity([7u8; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: components.iter().map(|c| (*c).to_owned()).collect(),
        offered_capabilities: offered.iter().map(|c| (*c).to_owned()).collect(),
        reserved_extensions: Vec::new(),
    }
}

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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `evaluate_on_platform` integrates specializations only when both the
    /// component and every required capability are offered; missing optional
    /// specializations degrade cleanly without adding capabilities, whereas
    /// `Fallback::Refuse` fails closed naming every missing required component.
    #[test]
    fn platform_operand_degrades_or_refuses_fail_closed(
        has_component in any::<bool>(),
        has_capability in any::<bool>(),
        require_spec in any::<bool>(),
        integrate_mode in any::<bool>(),
        comp_name in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let cap_name = "gpu.compute";
        let parent = make_profile(&["layout.self"], &[]);
        let child = make_profile(&["Screen"], &[]);
        let spec = OptionalSpecialization {
            component: comp_name.clone(),
            profile: make_profile(&[], &[cap_name]),
            fallback: if require_spec {
                Fallback::Refuse
            } else {
                Fallback::Unspecialized
            },
        };
        let comps: Vec<&str> = if has_component { vec![comp_name.as_str()] } else { Vec::new() };
        let caps: Vec<&str> = if has_capability { vec![cap_name] } else { Vec::new() };
        let decl = make_platform(&comps, &caps);
        let mode = if integrate_mode {
            CompositionMode::Integrate
        } else {
            CompositionMode::Embed
        };

        let result = evaluate_on_platform(
            mode,
            &parent,
            &child,
            &[spec],
            &decl,
            &PROVIDER_REGISTRY,
        );

        if has_component && has_capability {
            let Ok(composed) = result else {
                return Err(TestCaseError::fail("backed specialization was unexpectedly refused"));
            };
            prop_assert_eq!(composed.integrated, vec![comp_name]);
            prop_assert!(composed.degraded.is_empty());
            if integrate_mode {
                let Some(unified) = composed.outcome.unified else {
                    return Err(TestCaseError::fail("Integrate mode missing unified profile"));
                };
                prop_assert!(unified.impure.contains(cap_name));
            }
        } else if require_spec {
            let Err(err) = result else {
                return Err(TestCaseError::fail("unbacked Fallback::Refuse unexpectedly succeeded"));
            };
            prop_assert_eq!(err.platform.as_str(), "desk");
            prop_assert_eq!(err.missing.len(), 1);
            prop_assert_eq!(err.missing[0].component.as_str(), comp_name.as_str());
            if !has_component {
                prop_assert_eq!(&err.missing[0].why, &Absence::MissingComponent);
            } else {
                prop_assert_eq!(
                    &err.missing[0].why,
                    &Absence::MissingCapabilities(vec![cap_name.to_owned()])
                );
            }
            prop_assert!(err.to_string().contains(&comp_name));
        } else {
            let Ok(composed) = result else {
                return Err(TestCaseError::fail("Fallback::Unspecialized unexpectedly refused"));
            };
            prop_assert!(composed.integrated.is_empty());
            prop_assert_eq!(composed.degraded.len(), 1);
            if let Some(unified) = composed.outcome.unified {
                prop_assert!(!unified.impure.contains(cap_name));
            }
        }
    }

    /// `performance_rank::classify` is monotonic in every measurement dimension:
    /// increasing any resource cost never improves (decreases) the rank, and
    /// `PerformanceMeasurement` round-trips cleanly through JSON.
    #[test]
    fn performance_rank_is_monotonic_in_all_dimensions(
        mem in 0u64..(8u64 << 30),
        fuel in 0u64..10_000_000,
        blob in 0u64..(1u64 << 30),
        media in 0u64..50_000,
        d_mem in 0u64..(1u64 << 28),
        d_fuel in 0u64..500_000,
        d_blob in 0u64..(1u64 << 26),
        d_media in 0u64..5_000,
    ) {
        let base = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: mem.saturating_add(d_mem),
            per_tick_fuel: fuel.saturating_add(d_fuel),
            blob_download_bytes: blob.saturating_add(d_blob),
            media_complexity: media.saturating_add(d_media),
        };
        let r_base = classify(&base);
        let r_heavier = classify(&heavier);
        prop_assert!(r_heavier >= r_base);
        prop_assert_eq!(r_base.to_string(), r_base.as_str());

        let Ok(json) = serde_json::to_string(&base) else {
            return Err(TestCaseError::fail("serde_json::to_string failed"));
        };
        let Ok(decoded) = serde_json::from_str::<PerformanceMeasurement>(&json) else {
            return Err(TestCaseError::fail("serde_json::from_str failed"));
        };
        prop_assert_eq!(decoded, base);
    }

    /// `shield_decision` agrees with `classify` + `shield_action`, shows
    /// content meeting the minimum at every trust tier, and tiers below-minimum
    /// content strictly by `PetnameTrust`.
    #[test]
    fn shield_action_respects_minimum_and_petname_trust_tiers(
        mem in 0u64..(8u64 << 30),
        fuel in 0u64..10_000_000,
        blob in 0u64..(1u64 << 30),
        media in 0u64..50_000,
        minimum in arb_rank(),
        trust in arb_trust(),
    ) {
        let m = PerformanceMeasurement {
            wasm_memory_bytes: mem,
            per_tick_fuel: fuel,
            blob_download_bytes: blob,
            media_complexity: media,
        };
        let decision = shield_decision(&m, minimum, trust);
        let rank = classify(&m);
        prop_assert_eq!(decision.rank, rank);
        prop_assert_eq!(decision.minimum, minimum);
        prop_assert_eq!(decision.trust, trust);
        prop_assert_eq!(decision.action, shield_action(rank, minimum, trust));

        if rank <= minimum {
            prop_assert_eq!(decision.action, ShieldAction::Show);
        } else {
            let expected = match trust {
                PetnameTrust::Trusted => ShieldAction::Degrade,
                PetnameTrust::Known => ShieldAction::SubstituteFallback,
                PetnameTrust::Stranger | PetnameTrust::Untrusted => ShieldAction::Block,
            };
            prop_assert_eq!(decision.action, expected);
        }

        // Verify ALL contains 5 distinct canonical rank strings.
        let unique: BTreeSet<&str> = PerformanceRank::ALL.iter().map(|r| r.as_str()).collect();
        prop_assert_eq!(unique.len(), 5);
    }
}
