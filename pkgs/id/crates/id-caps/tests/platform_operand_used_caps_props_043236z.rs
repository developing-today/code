//! Property-based tests for `platform_operand` and `used_caps` (`id-caps`).
//!
//! Covers `evaluate_on_platform` specialization partitioning (`integrated` vs
//! `degraded` vs `RequiredAbsent` refusal), `UsedCaps::new` fail-closed
//! certification sealing, §6.2 JSON record round-trips, and §6.3 `pair_with_declared`
//! / purity-partition invariants.

use std::collections::BTreeSet;

use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{
    PLATFORM_FORMAT_VERSION, PlatformDeclaration, RESERVED_EXTENSIONS,
};
use id_caps::platform_operand::{
    Absence, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel, default_ceiling_names};
use proptest::prelude::*;

fn arb_comp_name() -> impl Strategy<Value = String> {
    "comp_[a-z0-9]{1,8}"
}

fn arb_subject() -> impl Strategy<Value = String> {
    "worlds/[a-z][a-z0-9_-]{1,12}"
}

fn make_declaration(
    platform: &str,
    components: Vec<String>,
    offered_capabilities: Vec<String>,
) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: platform.to_owned(),
        identity: ProviderIdentity([7_u8; 32]),
        epoch: 1,
        version: ContractVersion {
            major: 1,
            minor: 0,
            patch: 0,
        },
        issued_at: 1_000,
        expires_at: None,
        components,
        offered_capabilities,
        reserved_extensions: RESERVED_EXTENSIONS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
    }
}

proptest! {
    /// `evaluate_on_platform` with `Fallback::Unspecialized` cleanly partitions backed vs missing specializations.
    #[test]
    fn platform_operand_unspecialized_partitions_integrated_and_degraded(
        present_comp in arb_comp_name(),
        missing_comp in arb_comp_name(),
        is_embed in any::<bool>(),
    ) {
        prop_assume!(present_comp != missing_comp);

        let mode = if is_embed {
            CompositionMode::Embed
        } else {
            CompositionMode::Integrate
        };
        let decl = make_declaration("roc-tui", vec![present_comp.clone()], Vec::new());
        let specs = vec![
            OptionalSpecialization {
                component: present_comp.clone(),
                profile: CapabilityProfile::empty_pure(),
                fallback: Fallback::Unspecialized,
            },
            OptionalSpecialization {
                component: missing_comp.clone(),
                profile: CapabilityProfile::empty_pure(),
                fallback: Fallback::Unspecialized,
            },
        ];

        let composed = match evaluate_on_platform(
            mode,
            &CapabilityProfile::empty_pure(),
            &CapabilityProfile::empty_pure(),
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        ) {
            Ok(c) => c,
            Err(err) => return Err(TestCaseError::fail(format!("unspecialized should not refuse: {err}"))),
        };
        prop_assert_eq!(composed.integrated, vec![present_comp]);
        prop_assert_eq!(composed.degraded.len(), 1);
        prop_assert_eq!(composed.degraded[0].component.as_str(), missing_comp.as_str());
        prop_assert_eq!(composed.degraded[0].why, Absence::MissingComponent);
    }

    /// `evaluate_on_platform` with `Fallback::Refuse` fails closed whenever a required component is absent.
    #[test]
    fn platform_operand_refuse_fails_closed_when_required_missing(
        missing_comp in arb_comp_name(),
        platform in "[a-z][a-z0-9-]{2,12}",
    ) {
        let decl = make_declaration(&platform, Vec::new(), Vec::new());
        let specs = vec![OptionalSpecialization {
            component: missing_comp.clone(),
            profile: CapabilityProfile::empty_pure(),
            fallback: Fallback::Refuse,
        }];

        let res = evaluate_on_platform(
            CompositionMode::Integrate,
            &CapabilityProfile::empty_pure(),
            &CapabilityProfile::empty_pure(),
            &specs,
            &decl,
            &PROVIDER_REGISTRY,
        );
        match res {
            Err(err) => {
                prop_assert_eq!(err.platform, platform);
                prop_assert_eq!(err.missing.len(), 1);
                prop_assert_eq!(err.missing[0].component, missing_comp);
                prop_assert_eq!(err.missing[0].why, Absence::MissingComponent);
            }
            Ok(other) => {
                return Err(TestCaseError::fail(format!(
                    "expected RequiredAbsent, got {other:?}"
                )));
            }
        }
    }

    /// `UsedCaps::new` refuses `certified = true` and refuses empty `entry_points`.
    #[test]
    fn used_caps_new_seals_certification_and_requires_entry_point(partial in any::<bool>()) {
        let entries = BTreeSet::from([String::from("main")]);
        prop_assert!(
            UsedCaps::new(BTreeSet::new(), true, entries, partial, BTreeSet::new()).is_err()
        );
        prop_assert!(
            UsedCaps::new(BTreeSet::new(), false, BTreeSet::new(), partial, BTreeSet::new())
                .is_err()
        );
    }

    /// Valid uncertified `UsedCaps` round-trips deterministically through §6.2 JSON records,
    /// and §6.3 `pair_with_declared` / `partition_by_purity` fail closed when uncertified.
    #[test]
    fn used_caps_record_round_trip_and_pairing_invariants(
        subject in arb_subject(),
        partial in any::<bool>(),
        include_cap in any::<bool>(),
        declare_cap in any::<bool>(),
    ) {
        let mut used = BTreeSet::new();
        let first_cap = default_ceiling_names().into_iter().next();
        if include_cap && let Some(cap) = &first_cap {
            used.insert(cap.clone());
        }

        let entry_points = BTreeSet::from([String::from("main")]);
        let record = match UsedCaps::new(used.clone(), false, entry_points, partial, BTreeSet::new()) {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("UsedCaps::new failed: {err}"))),
        };

        let s1 = record.to_record_string(&subject);
        let s2 = record.to_record_string(&subject);
        prop_assert_eq!(&s1, &s2);

        let (parsed_subject, parsed_record) = match UsedCaps::parse_record(&s1) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("parse_record failed: {err}"))),
        };
        prop_assert_eq!(parsed_subject, subject);
        prop_assert_eq!(parsed_record, record);

        let mut declared = BTreeSet::new();
        if declare_cap && let Some(cap) = &first_cap {
            declared.insert(cap.clone());
        }
        let pairing = record.pair_with_declared(&declared);
        let expected_under: BTreeSet<String> = used.difference(&declared).cloned().collect();
        prop_assert_eq!(pairing.under_declared, expected_under);
        prop_assert_eq!(pairing.over_declared, None);
        prop_assert_eq!(pairing.partial, partial);

        let partition = record.partition_by_purity();
        prop_assert!(!partition.certified);
        prop_assert!(!partition.certified_pure);
        prop_assert_eq!(partition.derived_level, PurityLevel::UnscopedImpure);
        prop_assert!(!record.is_certified_pure());
    }
}
