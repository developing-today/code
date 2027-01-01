//! Property-based tests for `world_manifest` and `specialization` invariants.
//!
//! Covers:
//! - `world_manifest`: `validate` hex hash acceptance & mutual exclusion with
//!   `module_source`, `round_trip` TOML stability, and `check_schedule_horizon`
//!   boundary acceptance/refusal at `now_ms + MAX_SCHEDULE_HORIZON_MS`.
//! - `specialization`: canonical byte & SHA-256 digest permutation invariance
//!   across `entries` and `requires_capabilities` ordering, plus fail-closed
//!   `validate_specializations` checks on schema version, portable core, and empty entries.

use std::collections::BTreeMap;
use std::path::PathBuf;

use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationError, SpecializationKind, SpecializationManifest,
    validate_specializations,
};
use id_caps::world_caps::{MAX_NAME_BYTES, MAX_SCHEDULE_HORIZON_MS, PROVIDER_REGISTRY};
use id_caps::world_manifest::{ApplyStep, WorldManifest, check_schedule_horizon, round_trip};
use proptest::prelude::*;

fn arb_hex_hash() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![prop::char::range('0', '9'), prop::char::range('a', 'f')],
        1..=MAX_NAME_BYTES,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn arb_kind() -> impl Strategy<Value = SpecializationKind> {
    prop_oneof![
        Just(SpecializationKind::RawHtml),
        Just(SpecializationKind::RawCss),
        Just(SpecializationKind::KittyGraphics),
        Just(SpecializationKind::TerminalKeybindings),
        Just(SpecializationKind::NativeEngineHook),
    ]
}

fn arb_severity() -> impl Strategy<Value = DivergenceSeverity> {
    prop_oneof![
        Just(DivergenceSeverity::CosmeticOnly),
        Just(DivergenceSeverity::ErgonomicEnhanced),
        Just(DivergenceSeverity::FeatureExtended),
        Just(DivergenceSeverity::RulesDivergent),
    ]
}

proptest! {
    #[test]
    fn world_manifest_validate_round_trip_and_schedule_horizon(
        hash in arb_hex_hash(),
        seed in any::<u64>(),
        now_ms in 0u64..1_000_000_000_000u64,
        offset_ms in 0u64..=MAX_SCHEDULE_HORIZON_MS,
        extra_ms in 1u64..10_000u64,
    ) {
        let valid = WorldManifest {
            module_hash: Some(hash.clone()),
            seed: Some(seed),
            ..WorldManifest::default()
        };
        prop_assert!(valid.validate().is_ok());

        let rt = match round_trip(&valid) {
            Ok(m) => m,
            Err(_) => return Err(TestCaseError::fail("valid WorldManifest must round-trip via TOML")),
        };
        prop_assert_eq!(rt.module_hash, valid.module_hash);
        prop_assert_eq!(rt.seed, valid.seed);

        let both = WorldManifest {
            module_hash: Some(hash),
            module_source: Some(PathBuf::from("app.roc")),
            ..WorldManifest::default()
        };
        prop_assert!(both.validate().is_err());

        let ok_step = [ApplyStep::ScheduleAt {
            id: "tick-ok".to_owned(),
            at_ms: now_ms.saturating_add(offset_ms),
        }];
        prop_assert!(check_schedule_horizon(&ok_step, now_ms).is_ok());

        let far_step = [ApplyStep::ScheduleAt {
            id: "tick-far".to_owned(),
            at_ms: now_ms.saturating_add(MAX_SCHEDULE_HORIZON_MS).saturating_add(extra_ms),
        }];
        prop_assert!(check_schedule_horizon(&far_step, now_ms).is_err());
    }

    #[test]
    fn specialization_canonical_digest_is_permutation_invariant_and_validates(
        kind_a in arb_kind(),
        kind_b in arb_kind(),
        sev_a in arb_severity(),
        sev_b in arb_severity(),
        bad_ver in 2u32..100u32,
    ) {
        let entry_a = SpecializationEntry {
            id: "spec-a".to_owned(),
            platform: "roc-web-wasm".to_owned(),
            kind: kind_a,
            divergence: sev_a,
            summary: "Web styling".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "Standard layout".to_owned(),
            requires_capabilities: vec!["time.now".to_owned(), "chat.say".to_owned()],
            params: BTreeMap::new(),
        };
        let entry_b = SpecializationEntry {
            id: "spec-b".to_owned(),
            platform: "kitty".to_owned(),
            kind: kind_b,
            divergence: sev_b,
            summary: "Terminal graphics".to_owned(),
            affects_other_platforms: false,
            other_platform_behavior: "ASCII fallback".to_owned(),
            requires_capabilities: vec!["chat.say".to_owned(), "time.now".to_owned()],
            params: BTreeMap::new(),
        };

        let m1 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![entry_a.clone(), entry_b.clone()],
        };
        let mut entry_a_rev = entry_a;
        entry_a_rev.requires_capabilities.reverse();
        let m2 = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![entry_b, entry_a_rev],
        };

        prop_assert_eq!(m1.canonical_bytes(), m2.canonical_bytes());
        prop_assert_eq!(m1.digest(), m2.digest());
        prop_assert_eq!(m1.digest_hex(), m2.digest_hex());

        let mut bad_schema = m1.clone();
        bad_schema.schema_version = bad_ver;
        prop_assert!(matches!(
            validate_specializations(&bad_schema, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnsupportedSchemaVersion(_))
        ));

        let mut bad_core = m1.clone();
        bad_core.portable_core = "portable-core-unknown".to_owned();
        prop_assert!(matches!(
            validate_specializations(&bad_core, None, &PROVIDER_REGISTRY),
            Err(SpecializationError::UnsupportedPortableCore(_))
        ));

        let mut empty_entries = m1;
        empty_entries.entries.clear();
        prop_assert!(validate_specializations(&empty_entries, None, &PROVIDER_REGISTRY).is_err());
    }
}
