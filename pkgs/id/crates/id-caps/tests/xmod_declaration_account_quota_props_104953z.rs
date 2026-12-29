//! Cross-module property-based tests for `declaration` and `account_quota`.
//!
//! Producer telemetry:
//! - Active model: Gemini (the executing runtime exposes only the generic name `Gemini`)
//! - Run timestamp (UTC): 2026-12-27T10:49:53Z
//! - Run timestamp (America/Chicago): 2026-12-27T04:49:53-06:00
//! - Randomization seed: Gemini|2026-12-27T10:49:53Z|2026-12-27T04:49:53-06:00

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, Instant};

use ed25519_dalek::SigningKey;
use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::declaration::{
    CURRENT_FORMAT_VERSION, CapabilityEntry, ContractVersion, DeclarationRefusal,
    DeclarationRegistry, DeclarationScope, EffectClass, LifecycleState, ProviderDeclaration,
    ProviderIdentity, SensitivityClass, SignedManifest, TtlClass,
};
use id_caps::world_caps::{
    DefaultCeiling, PROVIDER_REGISTRY, ProviderKind, ProviderSide, RequiredScope,
};
use proptest::prelude::*;

fn sample_declaration(
    sk: &SigningKey,
    name: String,
    instance: String,
    epoch: u64,
    manifest_version: u64,
    issued_at: u64,
    expires_at: Option<u64>,
) -> ProviderDeclaration {
    let provider = ProviderIdentity::from_verifying_key(&sk.verifying_key());
    ProviderDeclaration {
        format_version: CURRENT_FORMAT_VERSION,
        provider,
        instance,
        name,
        side: ProviderSide::Host,
        kind: ProviderKind::Request,
        manifest_version,
        epoch,
        scope: DeclarationScope::World("local".to_owned()),
        ttl_class: TtlClass::Static,
        issued_at,
        expires_at,
        capabilities: vec![CapabilityEntry {
            capability_id: "cap.ping".to_owned(),
            contract_version: ContractVersion { major: 1, minor: 0 },
            argument_schema: "record { msg: string }".to_owned(),
            bounds: Vec::new(),
            required_scope: RequiredScope::Join,
            sensitivity_class: SensitivityClass::S0,
            effect_class: EffectClass::Observation,
            default_ceiling: DefaultCeiling::Excluded,
            store_and_forward: false,
            deprecated: false,
        }],
        extensions: Vec::new(),
    }
}

proptest! {
    #[test]
    fn account_quotas_validate_iff_all_axes_nonzero(
        max_worlds in 0u32..=4u32,
        max_storage_bytes in 0u64..=4u64,
        max_fuel_per_second in 0u64..=4u64,
    ) {
        let q = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second,
        };
        let expected_ok = max_worlds > 0 && max_storage_bytes > 0 && max_fuel_per_second > 0;
        prop_assert_eq!(q.validate().is_ok(), expected_ok);
    }

    #[test]
    fn fuel_rate_budget_conservation_refusal_and_rollover(
        limit in 1u64..=10_000u64,
        charges in prop::collection::vec((0u64..=1500u64, 0u64..=12_000u64), 1..=20),
    ) {
        let mut budget = FuelRateBudget::new(limit);
        let mut now = Instant::now();
        let mut expected_total = 0u64;
        let mut expected_refusals = 0u64;

        for (delta_ms, fuel) in charges {
            now += Duration::from_millis(delta_ms);
            let preflight = budget.would_admit(now, fuel);
            let before_charged = budget.charged_in_window();
            match budget.try_charge(now, fuel) {
                Ok(()) => {
                    prop_assert!(preflight);
                    expected_total = expected_total.saturating_add(fuel);
                    prop_assert_eq!(budget.total_charged(), expected_total);
                    prop_assert!(budget.charged_in_window() <= limit);
                }
                Err(refusal) => {
                    prop_assert!(!preflight);
                    expected_refusals += 1;
                    prop_assert_eq!(budget.refusal_count(), expected_refusals);
                    prop_assert_eq!(budget.total_charged(), expected_total);
                    prop_assert_eq!(refusal.limit_per_second, limit);
                    prop_assert_eq!(refusal.requested_fuel, fuel);
                    prop_assert_eq!(
                        refusal.deficit(),
                        fuel.saturating_sub(refusal.remaining_in_window())
                    );
                    prop_assert_eq!(refusal.exceeds_limit_alone(), fuel > limit);
                    let _ = before_charged;
                }
            }
        }

        let after_window = now + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.remaining_at(after_window), limit);
        prop_assert_eq!(budget.time_until_rollover(after_window), Duration::ZERO);
    }

    #[test]
    fn declaration_signed_lifecycle_and_digest_determinism(
        key_seed in any::<[u8; 32]>(),
        epoch in 1u64..=50u64,
        version in 1u64..=50u64,
        now in 1_000u64..=100_000u64,
        name_suffix in "[a-z]{3,10}",
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let decl = sample_declaration(
            &sk,
            format!("prov.{name_suffix}"),
            "inst-1".to_owned(),
            epoch,
            version,
            now,
            Some(now + 3_600),
        );
        prop_assert_eq!(decl.canonical_bytes(), decl.canonical_bytes());
        let signed = SignedManifest::sign(decl.clone(), &sk);
        prop_assert!(signed.verify_signature().is_ok());

        let mut reg = DeclarationRegistry::new();
        let digest = reg.file_signed(&signed, now).unwrap();
        prop_assert_eq!(&digest, &decl.digest());
        prop_assert_eq!(reg.fetch_by_digest(&digest).unwrap().state, LifecycleState::Filed);

        let admission = reg.admit(&digest, "owner", now + 1).unwrap();
        prop_assert_eq!(admission.ceiling, DefaultCeiling::Excluded);
        prop_assert_eq!(reg.fetch_by_digest(&digest).unwrap().state, LifecycleState::Admitted);

        reg.mark_live(&digest).unwrap();
        prop_assert_eq!(reg.fetch_by_digest(&digest).unwrap().state, LifecycleState::Live);
    }

    #[test]
    fn declaration_rollback_and_expiry_fail_closed(
        key_seed in any::<[u8; 32]>(),
        epoch in 2u64..=50u64,
        version in 2u64..=50u64,
        now in 1_000u64..=100_000u64,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let mut reg = DeclarationRegistry::new();

        let expired = sample_declaration(
            &sk,
            "prov.exp".to_owned(),
            "inst-a".to_owned(),
            epoch,
            version,
            now - 10,
            Some(now),
        );
        let signed_exp = SignedManifest::sign(expired, &sk);
        prop_assert_eq!(
            reg.file_signed(&signed_exp, now),
            Err(DeclarationRefusal::ExpiredManifest)
        );

        let fresh = sample_declaration(
            &sk,
            "prov.fresh".to_owned(),
            "inst-a".to_owned(),
            epoch,
            version,
            now,
            None,
        );
        let d1 = reg.file_signed(&SignedManifest::sign(fresh, &sk), now).unwrap();
        prop_assert!(reg.fetch_by_digest(&d1).is_some());

        let rollback_ver = sample_declaration(
            &sk,
            "prov.fresh".to_owned(),
            "inst-a".to_owned(),
            epoch,
            version,
            now + 1,
            None,
        );
        prop_assert_eq!(
            reg.file_signed(&SignedManifest::sign(rollback_ver, &sk), now + 1),
            Err(DeclarationRefusal::RollbackVersion)
        );

        let rollback_epoch = sample_declaration(
            &sk,
            "prov.fresh".to_owned(),
            "inst-a".to_owned(),
            epoch - 1,
            version + 1,
            now + 2,
            None,
        );
        prop_assert_eq!(
            reg.file_signed(&SignedManifest::sign(rollback_epoch, &sk), now + 2),
            Err(DeclarationRefusal::RollbackEpoch)
        );
    }

    #[test]
    fn cross_module_fuel_gated_declaration_admission_and_static_projection(
        key_seed in any::<[u8; 32]>(),
        cost in 10u64..=500u64,
    ) {
        let quotas = AccountQuotas {
            max_worlds: 4,
            max_storage_bytes: 4096,
            max_fuel_per_second: cost,
        };
        prop_assert!(quotas.validate().is_ok());
        let mut budget = quotas.fuel_budget();
        let t0 = Instant::now();

        let mut reg = DeclarationRegistry::new();
        let static_digests = reg.load_static_catalog(&PROVIDER_REGISTRY);
        prop_assert_eq!(static_digests.len(), PROVIDER_REGISTRY.entries().len());
        let baseline_ceiling = reg.default_ceiling_names();

        let sk = SigningKey::from_bytes(&key_seed);
        let d_ok = sample_declaration(&sk, "prov.gated".to_owned(), "i1".to_owned(), 1, 1, 100, None);
        prop_assert!(budget.try_charge(t0, cost).is_ok());
        let digest = reg.file_signed(&SignedManifest::sign(d_ok, &sk), 100).unwrap();
        reg.admit(&digest, "owner", 101).unwrap();
        reg.mark_live(&digest).unwrap();
        // Runtime-admitted providers enter excluded and never widen the default ceiling.
        prop_assert_eq!(reg.default_ceiling_names(), baseline_ceiling);

        // Second charge in the same window is refused without mutating the registry.
        let refusal = budget.try_charge(t0, 1).unwrap_err();
        prop_assert_eq!(refusal.remaining_in_window(), 0);
        prop_assert_eq!(budget.refusal_count(), 1);
    }
}
