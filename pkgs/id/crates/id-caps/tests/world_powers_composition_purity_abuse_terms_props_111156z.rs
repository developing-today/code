//! Property-based tests for `world_powers`, `composition_purity`, and `abuse_terms`.
//!
//! Covers `WorldPowers` bitmask lattice and wire-name round-trips,
//! `CapabilityProfile` / `CompositionMode` Embed-vs-Integrate purity algebra and
//! cross-boundary refusal invariants, and `RateTerms` / `AbuseTerms` validation
//! bounds and token-bucket policy derivation.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::abuse_terms::{AbuseTerms, DEFAULT_CHAT_BURST, DEFAULT_CHAT_WINDOW_SECS, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::composition_purity::{
    CapabilityProfile, CompositionMode, ISOLATION_BOUNDARY_VIOLATION, check_cross_boundary_call,
    evaluate,
};
use id_caps::world_caps::{PROVIDER_REGISTRY, UNKNOWN_CAP_USAGE_KEY};
use id_caps::world_powers::{MUTED_TAG, WorldPowers, power_to_change_tag};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

proptest! {
    #[test]
    fn world_powers_lattice_and_wire_name_round_trips(
        a_raw in 0u16..=511u16,
        b_raw in 0u16..=511u16,
        high_bit in 9u32..16u32,
        scope_bits in 0u8..=127u8,
        tag in "[a-z0-9_-]{1,24}",
    ) {
        let Some(a) = WorldPowers::from_bits(a_raw) else {
            prop_assert!(false, "valid 9-bit mask must decode");
            return Ok(());
        };
        let Some(b) = WorldPowers::from_bits(b_raw) else {
            prop_assert!(false, "valid 9-bit mask must decode");
            return Ok(());
        };

        // Unrecognized high bits are always rejected.
        let invalid_mask = a_raw | (1u16 << high_bit);
        prop_assert_eq!(WorldPowers::from_bits(invalid_mask), None);

        // Bitmask lattice properties: commutativity, idempotence, attenuation.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(b.contains(a.intersect(b)));
        prop_assert_eq!(a.intersect(WorldPowers::all_recognized()), a);
        prop_assert_eq!(a.is_empty(), a_raw == 0);

        // Wire name round-trip and Display formatting.
        let names: Vec<&str> = a.names().collect();
        prop_assert_eq!(WorldPowers::from_names(names.iter().copied()), Some(a));
        prop_assert_eq!(a.to_string(), names.join(","));
        prop_assert_eq!(WorldPowers::from_names(["not_a_real_power"]), None);

        // Legacy scope implication and effective union.
        if let Some(scopes) = WorldScopes::from_bits(scope_bits) {
            let implied = WorldPowers::implied_by(scopes);
            prop_assert_eq!(implied.contains(WorldPowers::INSTALL), scopes.is_builder());
            prop_assert_eq!(implied.contains(WorldPowers::REVOKE), scopes.is_moderator());
            prop_assert_eq!(implied.contains(WorldPowers::BOOT), scopes.is_moderator());
            prop_assert_eq!(implied.contains(WorldPowers::MUTE), scopes.is_moderator());
            let eff = WorldPowers::effective(scopes, a);
            prop_assert!(eff.contains(implied));
            prop_assert!(eff.contains(a));
        }

        // Tag power routing: reserved "muted" requires MUTE; all others require TAG.
        prop_assert_eq!(power_to_change_tag(MUTED_TAG), WorldPowers::MUTE);
        if tag != MUTED_TAG {
            prop_assert_eq!(power_to_change_tag(&tag), WorldPowers::TAG);
        }
    }

    #[test]
    fn composition_purity_embed_vs_integrate_and_boundary_invariants(
        parent_unreg in "[a-z]{3,10}\\.[a-z]{3,10}",
        child_unreg in "[a-z]{3,10}\\.[a-z]{3,10}",
        src_app in "[a-z0-9_-]{1,16}",
        dst_app in "[a-z0-9_-]{1,16}",
        cap_name in "[a-z0-9_.-]{1,24}",
        include_unknown in any::<bool>(),
    ) {
        let registry = &PROVIDER_REGISTRY;

        // Empty pure profile is certified and pure.
        let empty = CapabilityProfile::empty_pure();
        prop_assert!(empty.is_pure());
        prop_assert!(empty.all().is_empty());

        // Unregistered names fail closed into `impure`; `<unknown>` clears `certified`.
        let mut child_names = BTreeSet::new();
        child_names.insert(format!("unregistered.{child_unreg}"));
        if include_unknown {
            child_names.insert(UNKNOWN_CAP_USAGE_KEY.to_owned());
        }
        let child_profile = CapabilityProfile::from_names(registry, &child_names);
        prop_assert!(!child_profile.is_pure());
        prop_assert_eq!(child_profile.certified, !include_unknown);

        // Embed preserves parent purity and blocks direct IPC.
        let embed = evaluate(CompositionMode::Embed, &empty, &child_profile, registry);
        prop_assert_eq!(embed.mode, CompositionMode::Embed);
        prop_assert!(embed.parent_effective.is_pure());
        prop_assert_eq!(embed.child_effective, child_profile.clone());
        prop_assert_eq!(embed.unified, None);
        prop_assert!(!embed.allow_direct_ipc);
        prop_assert_eq!(embed.unified_disclosure, None);

        // Integrate upserts both sides into one unified profile and propagates impurity.
        let mut parent_names = BTreeSet::new();
        parent_names.insert(format!("unregistered.{parent_unreg}"));
        let parent_profile = CapabilityProfile::from_names(registry, &parent_names);
        let integrated = evaluate(CompositionMode::Integrate, &parent_profile, &child_profile, registry);
        prop_assert_eq!(integrated.mode, CompositionMode::Integrate);
        prop_assert!(integrated.allow_direct_ipc);
        let Some(unified) = integrated.unified else {
            prop_assert!(false, "Integrate must produce unified profile");
            return Ok(());
        };
        prop_assert_eq!(integrated.parent_effective, unified.clone());
        prop_assert_eq!(integrated.child_effective, unified.clone());
        prop_assert!(!unified.is_pure());
        prop_assert_eq!(unified.certified, parent_profile.certified && child_profile.certified);

        // Upsert is commutative and idempotent.
        prop_assert_eq!(parent_profile.upsert(&child_profile), child_profile.upsert(&parent_profile));
        prop_assert_eq!(child_profile.upsert(&child_profile), child_profile);

        // Cross-boundary call gate fails closed under Embed and permits Integrate.
        let embed_call = check_cross_boundary_call(CompositionMode::Embed, &src_app, &dst_app, &cap_name);
        prop_assert!(embed_call.is_err());
        if let Err(refusal) = embed_call {
            prop_assert_eq!(refusal.code, ISOLATION_BOUNDARY_VIOLATION);
            prop_assert_eq!(refusal.source_app.clone(), src_app);
            prop_assert_eq!(refusal.target_app, dst_app);
            prop_assert_eq!(refusal.capability.clone(), cap_name);
            let _ = refusal.to_cap_error();
        }
        prop_assert!(check_cross_boundary_call(CompositionMode::Integrate, &src_app, &dst_app, &cap_name).is_ok());
    }

    #[test]
    fn abuse_terms_validation_bounds_and_bucket_limits(
        window_secs in 1u32..=MAX_WINDOW_SECS,
        extra_burst in 0u32..=(MAX_BURST - 1),
    ) {
        let default_terms = AbuseTerms::default();
        prop_assert_eq!(default_terms.chat.burst, DEFAULT_CHAT_BURST);
        prop_assert_eq!(default_terms.chat.window_secs, DEFAULT_CHAT_WINDOW_SECS);
        prop_assert!(default_terms.validate().is_ok());

        // Valid range: window_secs <= burst <= MAX_BURST.
        let burst = window_secs.saturating_add(extra_burst).min(MAX_BURST);
        let rate = RateTerms::new(burst, window_secs);
        prop_assert!(rate.validate().is_ok());
        let limits = rate.bucket_limits();
        prop_assert_eq!(limits.frame_burst, u64::from(burst));
        prop_assert_eq!(limits.frames_per_sec, u64::from(burst) / u64::from(window_secs));
        prop_assert!(limits.frames_per_sec >= 1);
        prop_assert_eq!(limits.bytes_per_sec, 0);
        prop_assert_eq!(limits.byte_burst, 0);

        let terms = AbuseTerms { chat: rate };
        prop_assert!(terms.validate().is_ok());
        let policy = terms.chat_policy();
        prop_assert_eq!(policy.authorized, limits);
        prop_assert_eq!(policy.pre_authorization, limits);
        prop_assert_eq!(policy.max_connections_per_peer, usize::MAX);

        // JSON round-trip preserves RateTerms and AbuseTerms.
        let json = serde_json::to_string(&terms).unwrap();
        let decoded: AbuseTerms = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(decoded, terms);

        // Rejection boundaries: zero burst, zero window, burst < window, above max.
        prop_assert!(RateTerms::new(0, window_secs).validate().is_err());
        prop_assert!(RateTerms::new(burst, 0).validate().is_err());
        prop_assert!(RateTerms::new(MAX_BURST + 1, window_secs).validate().is_err());
        prop_assert!(RateTerms::new(MAX_BURST, MAX_WINDOW_SECS + 1).validate().is_err());
        if window_secs > 1 {
            prop_assert!(RateTerms::new(window_secs - 1, window_secs).validate().is_err());
        }
    }
}
