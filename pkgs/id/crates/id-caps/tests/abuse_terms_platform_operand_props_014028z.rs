//! Property-based tests for `abuse_terms` and `platform_operand` (Run 014028z).
//!
//! Static-audit verified; covers `RateTerms` validation bounds, `bucket_limits`
//! arithmetic, `AbuseTerms` policy symmetry and JSON round-trips, and
//! `evaluate_on_platform` integration, degradation, and required-refusal semantics.

use std::collections::BTreeSet;

use id_caps::abuse_terms::{
    AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS,
    RateTerms,
};
use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn make_platform(platform: String, components: Vec<String>, offered: Vec<String>) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform,
        identity: ProviderIdentity([7; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components,
        offered_capabilities: offered,
        reserved_extensions: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn rate_terms_validate_matches_exact_bounds_and_bucket_limits(
        burst in 0u32..12_000u32,
        window_secs in 0u32..4_000u32,
    ) {
        let term = RateTerms::new(burst, window_secs);
        let expected_ok = burst >= 1
            && window_secs >= 1
            && burst <= MAX_BURST
            && window_secs <= MAX_WINDOW_SECS
            && burst >= window_secs;
        prop_assert_eq!(term.validate().is_ok(), expected_ok);

        let limits = term.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(
            limits.frames_per_sec,
            u64::from(burst) / u64::from(window_secs.max(1))
        );
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let abuse = AbuseTerms { chat: term };
        prop_assert_eq!(abuse.validate().is_ok(), expected_ok);
        let policy = abuse.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);
    }

    #[test]
    fn abuse_terms_default_and_json_roundtrip(
        window_secs in 1u32..=MAX_WINDOW_SECS,
        extra in 0u32..=500u32,
    ) {
        let default_terms = AbuseTerms::default();
        prop_assert_eq!(default_terms.chat.burst, DEFAULT_CHAT_BURST);
        prop_assert_eq!(default_terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
        prop_assert!(default_terms.validate().is_ok());

        let burst = window_secs.saturating_add(extra).min(MAX_BURST);
        let terms = AbuseTerms {
            chat: RateTerms::new(burst, window_secs),
        };
        prop_assert!(terms.validate().is_ok());
        match serde_json::to_string(&terms) {
            Ok(encoded) => {
                let decoded: Result<AbuseTerms, _> = serde_json::from_str(&encoded);
                prop_assert!(decoded.is_ok());
                if let Ok(roundtripped) = decoded {
                    prop_assert_eq!(roundtripped, terms);
                }
            }
            Err(err) => {
                prop_assert!(false, "AbuseTerms serialization failed: {}", err);
            }
        }
    }

    #[test]
    fn platform_operand_backed_degraded_and_refused_specializations(
        platform_name in "[a-z][a-z0-9_-]{2,12}",
        comp_ok in "[a-z]{3,10}",
        comp_missing in "[a-z]{3,10}",
        cap_ok in "[a-z]{2,8}\\.[a-z]{2,8}",
        cap_missing in "[a-z]{2,8}\\.[a-z]{2,8}",
        use_embed in any::<bool>(),
    ) {
        prop_assume!(comp_ok != comp_missing);
        prop_assume!(cap_ok != cap_missing);

        let mode = if use_embed {
            CompositionMode::Embed
        } else {
            CompositionMode::Integrate
        };
        let parent = CapabilityProfile {
            pure: BTreeSet::new(),
            impure: BTreeSet::new(),
            certified: true,
        };
        let child = CapabilityProfile {
            pure: BTreeSet::new(),
            impure: BTreeSet::new(),
            certified: true,
        };

        let decl = make_platform(
            platform_name.clone(),
            vec![comp_ok.clone()],
            vec![cap_ok.clone()],
        );

        let backed = OptionalSpecialization {
            component: comp_ok.clone(),
            profile: CapabilityProfile {
                pure: [cap_ok.clone()].into_iter().collect(),
                impure: BTreeSet::new(),
                certified: true,
            },
            fallback: Fallback::Refuse,
        };
        let unbacked_opt = OptionalSpecialization {
            component: comp_missing.clone(),
            profile: CapabilityProfile {
                pure: [cap_ok.clone()].into_iter().collect(),
                impure: BTreeSet::new(),
                certified: true,
            },
            fallback: Fallback::Unspecialized,
        };
        let missing_cap_opt = OptionalSpecialization {
            component: comp_ok.clone(),
            profile: CapabilityProfile {
                pure: [cap_missing.clone()].into_iter().collect(),
                impure: BTreeSet::new(),
                certified: true,
            },
            fallback: Fallback::Unspecialized,
        };

        match evaluate_on_platform(
            mode,
            &parent,
            &child,
            &[backed.clone(), unbacked_opt, missing_cap_opt],
            &decl,
            &PROVIDER_REGISTRY,
        ) {
            Ok(composed) => {
                prop_assert_eq!(composed.integrated, vec![comp_ok.clone()]);
                prop_assert_eq!(composed.degraded.len(), 2);
                prop_assert_eq!(composed.degraded[0].component.as_str(), comp_missing.as_str());
                prop_assert_eq!(composed.degraded[0].why, Absence::MissingComponent);
                prop_assert_eq!(composed.degraded[1].component.as_str(), comp_ok.as_str());
                prop_assert_eq!(
                    composed.degraded[1].why,
                    Absence::MissingCapabilities(vec![cap_missing.clone()])
                );
            }
            Err(err) => {
                prop_assert!(false, "expected degraded Ok, got Err: {}", err);
            }
        }

        let required_missing = OptionalSpecialization {
            component: comp_missing.clone(),
            profile: CapabilityProfile {
                pure: [cap_ok].into_iter().collect(),
                impure: BTreeSet::new(),
                certified: true,
            },
            fallback: Fallback::Refuse,
        };
        match evaluate_on_platform(
            mode,
            &parent,
            &child,
            &[backed, required_missing],
            &decl,
            &PROVIDER_REGISTRY,
        ) {
            Ok(_) => {
                prop_assert!(false, "expected RequiredAbsent error");
            }
            Err(err) => {
                prop_assert_eq!(err.platform, platform_name);
                prop_assert_eq!(err.missing.len(), 1);
                prop_assert_eq!(err.missing[0].component, comp_missing);
                prop_assert_eq!(err.missing[0].why, Absence::MissingComponent);
                prop_assert!(err.to_string().contains(&err.platform));
            }
        }
    }
}
