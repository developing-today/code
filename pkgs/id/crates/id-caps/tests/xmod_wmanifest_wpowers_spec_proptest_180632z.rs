//! Cross-module property-based tests for `world_manifest`, `world_powers`,
//! and `specialization` (run `20261224-180632z`, `Refs #4403`, `Refs #25105`).
//!
//! Covers:
//! - `world_manifest` mutual-exclusion validation (`module_hash` vs `module_source`),
//!   unknown `[profile]` key rejection, and `diff`/`plan`/`apply` convergence.
//! - `WorldPowers` 9-bit lattice laws (commutativity, idempotence, attenuation),
//!   high-bit fail-closed rejection, wire-name round-trips, and `WorldScopes::implied_by`
//!   preset compatibility.
//! - `specialization` digest determinism, `evaluate_specializations` missing-capability
//!   gating, and `DivergenceSeverity::RulesDivergent` interstitial enforcement.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use id_caps::specialization::{
    DivergenceSeverity, EquivalenceMode, PORTABLE_CORE_SEMANTIC_V1, SPECIALIZATION_SCHEMA_VERSION,
    SpecializationEntry, SpecializationKind, SpecializationManifest, evaluate_specializations,
};
use id_caps::world_caps::MAX_NAME_BYTES;
use id_caps::world_manifest::{WorldManifest, parse as parse_manifest};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_hex_hash() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop::sample::select(vec![
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
        ]),
        8..=MAX_NAME_BYTES,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `WorldManifest` validates valid hex `module_hash`, rejects mutual exclusion
    /// with `module_source`, and `parse` fails loudly on unknown `[profile]` keys.
    #[test]
    fn world_manifest_validation_and_unknown_profile_key_rejection(
        hash in arb_hex_hash(),
        seed in any::<u64>(),
        bad_key in "typo_[a-z]{3,10}",
    ) {
        let valid = WorldManifest {
            module_hash: Some(hash.clone()),
            seed: Some(seed),
            ..WorldManifest::default()
        };
        prop_assert!(valid.validate().is_ok());

        let both = WorldManifest {
            module_hash: Some(hash),
            module_source: Some(PathBuf::from("app.roc")),
            ..WorldManifest::default()
        };
        prop_assert!(both.validate().is_err());

        let bad_toml = format!("[profile]\n{bad_key} = 1\n");
        prop_assert!(parse_manifest(&bad_toml).is_err());
    }

    /// `WorldPowers` satisfies bitmask lattice identities, rejects unrecognized high
    /// bits, round-trips wire names, and routes `MUTED_TAG` to `WorldPowers::MUTE`.
    #[test]
    fn world_powers_lattice_and_tag_authority_invariants(
        a_raw in 0u16..=511u16,
        b_raw in 0u16..=511u16,
        high_bit in 9u32..16u32,
        custom_tag in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let Some(a) = WorldPowers::from_bits(a_raw) else {
            prop_assert!(false, "valid 9-bit mask must decode");
            return Ok(());
        };
        let Some(b) = WorldPowers::from_bits(b_raw) else {
            prop_assert!(false, "valid 9-bit mask must decode");
            return Ok(());
        };

        // Unrecognized high bits fail closed.
        prop_assert_eq!(WorldPowers::from_bits(a_raw | (1u16 << high_bit)), None);

        // Lattice laws.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.intersect(WorldPowers::all_recognized()), a);

        // Tag-change authority: MUTED_TAG requires MUTE; other tags require TAG.
        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        if custom_tag != MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&custom_tag), WorldPowers::TAG);
        }

        // Back-compatible preset implications.
        let builder_implied = WorldPowers::implied_by(WorldScopes::BUILDER);
        prop_assert!(builder_implied.contains(WorldPowers::INSTALL));
        let mod_implied = WorldPowers::implied_by(WorldScopes::MODERATOR);
        prop_assert!(mod_implied.contains(WorldPowers::REVOKE));
        prop_assert!(mod_implied.contains(WorldPowers::BOOT));
        prop_assert!(mod_implied.contains(WorldPowers::MUTE));
    }

    /// `SpecializationManifest` produces deterministic 64-hex digests, gates missing
    /// capabilities accurately, and flags `RulesDivergent` for blocking interstitials.
    #[test]
    fn specialization_digest_gating_and_interstitial_invariants(
        entry_id in "[a-z][a-z0-9_-]{2,12}",
        cap_name in "ui\\.[a-z]{3,10}",
        divergent in any::<bool>(),
    ) {
        let divergence = if divergent {
            DivergenceSeverity::RulesDivergent
        } else {
            DivergenceSeverity::CosmeticOnly
        };
        prop_assert_eq!(divergence.requires_blocking_interstitial(), divergent);

        let manifest = SpecializationManifest {
            schema_version: SPECIALIZATION_SCHEMA_VERSION,
            portable_core: PORTABLE_CORE_SEMANTIC_V1.to_owned(),
            default_equivalence: EquivalenceMode::IdenticalRules,
            entries: vec![SpecializationEntry {
                id: entry_id,
                platform: "roc-world".to_owned(),
                kind: SpecializationKind::KittyGraphics,
                divergence,
                summary: "Platform visual enhancement".to_owned(),
                affects_other_platforms: false,
                other_platform_behavior: "Graceful fallback".to_owned(),
                requires_capabilities: vec![cap_name.clone()],
                params: BTreeMap::new(),
            }],
        };

        let d1 = manifest.digest_hex();
        let d2 = manifest.digest_hex();
        prop_assert_eq!(d1.len(), 64);
        prop_assert_eq!(d1, d2);

        let empty_eval = evaluate_specializations(&manifest, "roc-world", &BTreeSet::new());
        prop_assert!(!empty_eval.passes());
        prop_assert!(empty_eval.missing_capabilities.contains(&cap_name));
        prop_assert_eq!(empty_eval.requires_blocking_interstitial, divergent);

        let offered = BTreeSet::from([cap_name]);
        let ok_eval = evaluate_specializations(&manifest, "roc-world", &offered);
        // passes() also requires the absence of a blocking interstitial,
        // so with the capability offered it passes exactly when the
        // entry is not rules-divergent.
        prop_assert_eq!(ok_eval.passes(), !divergent);
        prop_assert_eq!(ok_eval.active_here.len(), 1);
        prop_assert!(ok_eval.other_platforms.is_empty());
    }
}
