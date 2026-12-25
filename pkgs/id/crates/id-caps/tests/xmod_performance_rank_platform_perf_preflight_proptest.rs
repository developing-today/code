//! Cross-module property-based tests for `performance_rank`,
//! `platform_performance`, and `preflight` invariants in `id-caps`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::performance_rank::{
    PerformanceMeasurement, PerformanceRank, PetnameTrust, ShieldAction, classify, shield_action,
    shield_decision,
};
use id_caps::platform_declaration::gemini_platform_declaration;
use id_caps::platform_performance::{
    PERFORMANCE_EVIDENCE_FORMAT_VERSION, PlatformPerformanceEvidence,
    SignedPlatformPerformanceEvidence,
};
use id_caps::preflight::{DeclaredSide, OfferedSide, ScannedSide, preflight};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

proptest! {
    #[test]
    fn performance_rank_monotonicity_and_shield_table_invariants(
        mem_a in 0u64..=100_000_000,
        mem_delta in 0u64..=100_000_000,
        fuel_a in 0u64..=10_000_000,
        fuel_delta in 0u64..=10_000_000,
        blob_a in 0u64..=100_000_000,
        blob_delta in 0u64..=100_000_000,
        comp_a in 0u64..=100_000,
        comp_delta in 0u64..=100_000,
        min_idx in 0..PerformanceRank::ALL.len(),
    ) {
        let lighter = PerformanceMeasurement {
            wasm_memory_bytes: mem_a,
            per_tick_fuel: fuel_a,
            blob_download_bytes: blob_a,
            media_complexity: comp_a,
        };
        let heavier = PerformanceMeasurement {
            wasm_memory_bytes: mem_a.saturating_add(mem_delta),
            per_tick_fuel: fuel_a.saturating_add(fuel_delta),
            blob_download_bytes: blob_a.saturating_add(blob_delta),
            media_complexity: comp_a.saturating_add(comp_delta),
        };
        let r_light = classify(&lighter);
        let r_heavy = classify(&heavier);
        // Increasing resource usage can never improve (lower) the rank enum order.
        prop_assert!(r_light <= r_heavy);

        let minimum = PerformanceRank::ALL[min_idx];
        for trust in [
            PetnameTrust::Trusted,
            PetnameTrust::Known,
            PetnameTrust::Stranger,
            PetnameTrust::Untrusted,
        ] {
            let dec = shield_decision(&lighter, minimum, trust);
            prop_assert_eq!(dec.rank, r_light);
            prop_assert_eq!(dec.action, shield_action(r_light, minimum, trust));
            if r_light <= minimum {
                prop_assert_eq!(dec.action, ShieldAction::Show);
            } else {
                match trust {
                    PetnameTrust::Trusted => prop_assert_eq!(dec.action, ShieldAction::Degrade),
                    PetnameTrust::Known => prop_assert_eq!(dec.action, ShieldAction::SubstituteFallback),
                    PetnameTrust::Stranger | PetnameTrust::Untrusted => {
                        prop_assert_eq!(dec.action, ShieldAction::Block);
                    }
                }
            }
        }
    }

    #[test]
    fn platform_performance_evidence_sign_verify_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        epoch in 1u64..=10_000,
        issued_at in 1u64..=1_000_000_000,
        p50_us in 1u64..=5_000,
        p95_delta in 1u64..=5_000,
        p99_delta in 1u64..=5_000,
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let identity = ProviderIdentity::from_verifying_key(&signing_key.verifying_key());
        // Evidence now binds a *signed* platform declaration.
        let decl = id_caps::platform_declaration::SignedPlatformDeclaration::sign(
            gemini_platform_declaration(identity, epoch, issued_at),
            &signing_key,
        );

        // The evidence sidecar's current shape: it binds the base
        // declaration digest and records the measurement context; the
        // percentile fields of the old shape no longer exist.
        let _ = (epoch, issued_at, p50_us, p95_delta, p99_delta, identity);
        let evidence = PlatformPerformanceEvidence {
            format_version: PERFORMANCE_EVIDENCE_FORMAT_VERSION,
            base_declaration_digest: decl.declaration.digest(),
            guest: "guest.app".to_owned(),
            guest_version: "1".to_owned(),
            runtime: "runtime".to_owned(),
            runtime_version: "1".to_owned(),
            fixture: "bench.v1".to_owned(),
            fixture_version: "1".to_owned(),
            fixture_digest: decl.digest(),
            entity_count: 128,
            update_count: 1_000,
            query_profile: vec!["scan".to_owned()],
            component_access: vec!["root".to_owned()],
            host_profile: "host".to_owned(),
            cpu_model: "cpu".to_owned(),
            cpu_cores: 4,
            memory_bytes: 1_024 * 1_024,
            os_release: "os".to_owned(),
            minimum_updates_per_second: 100,
            sample_count: 100,
            measurement_window_ms: 1_000,
        };
        let signed = SignedPlatformPerformanceEvidence::sign(evidence, &signing_key);
        prop_assert_eq!(signed.evidence.digest().len(), 64);
        prop_assert!(signed.verify_for(&decl).is_ok());

        // Tampering with a measured field invalidates signature verification.
        let mut tampered = signed;
        tampered.evidence.sample_count = tampered.evidence.sample_count.saturating_add(1);
        prop_assert!(tampered.verify_for(&decl).is_err());
    }

    #[test]
    fn preflight_certified_empty_passes_and_missing_offer_blocks(
        cap_idx in 0..PROVIDER_REGISTRY.entries().len(),
    ) {
        let cap_name = PROVIDER_REGISTRY.entries()[cap_idx].name.to_owned();
        let mut declared_set = BTreeSet::new();
        declared_set.insert(cap_name.clone());

        let declared = DeclaredSide {
            capabilities: declared_set.clone(),
            components: BTreeSet::new(),
        };
        let scanned = ScannedSide {
            capabilities: declared_set.clone(),
            certified: true,
        };
        let full_offered = OfferedSide {
            capabilities: declared_set,
            components: BTreeSet::new(),
        };

        let ok_report = preflight(&declared, &scanned, &full_offered);
        prop_assert!(ok_report.passes());
        prop_assert_eq!(ok_report.blocking().count(), 0);

        // Removing the required capability from offered causes a blocking disagreement.
        let empty_offered = OfferedSide {
            capabilities: BTreeSet::new(),
            components: BTreeSet::new(),
        };
        let blocked_report = preflight(&declared, &scanned, &empty_offered);
        prop_assert!(!blocked_report.passes());
        prop_assert!(blocked_report.blocking().count() >= 1);
    }
}
