//! Property-based tests for `world_scopes` and `embed_coupling` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-27T20:34:00Z / 2026-12-27T14:34:00-06:00
//! - Seed: Gemini|2026-12-27T20:34:00Z|2026-12-27T14:34:00-06:00
//! - Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::embed_coupling::{
    CouplingDirection, EmbedChannel, EmbedDisclosure, EmbedKind, EmbedRefusal, evaluate_embed,
    unannotated_names,
};
use id_caps::composition_purity::CapabilityProfile;
use id_caps::world_caps::{PROVIDER_REGISTRY, PurityLevel};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn recognized_scope_strategy() -> impl Strategy<Value = WorldScopes> {
    let mask = WorldScopes::all_recognized().bits();
    (0u8..=mask).prop_filter_map("recognized scope bits", WorldScopes::from_bits)
}

fn known_provider_subset() -> impl Strategy<Value = BTreeSet<String>> {
    let pool: Vec<String> = vec![
        "layout.self".to_owned(),
        "embed.slot".to_owned(),
        "kv.get".to_owned(),
        "kv.set".to_owned(),
        "chat.history".to_owned(),
        "chat.say".to_owned(),
        "http.fetch".to_owned(),
        "Ui".to_owned(),
    ];
    proptest::collection::btree_set(proptest::sample::select(pool), 0..=5)
}

fn coupling_direction_strategy() -> impl Strategy<Value = CouplingDirection> {
    prop_oneof![
        Just(CouplingDirection::HostToChild),
        Just(CouplingDirection::ChildToHost),
        Just(CouplingDirection::Both),
    ]
}

fn channel_strategy() -> impl Strategy<Value = EmbedChannel> {
    ("[a-z][a-z0-9_.]{0,16}", coupling_direction_strategy())
        .prop_map(|(name, dir)| EmbedChannel::new(&name, dir))
}

proptest! {
    #[test]
    fn world_scopes_from_bits_accepts_iff_recognized(raw in any::<u8>()) {
        let mask = WorldScopes::all_recognized().bits();
        let parsed = WorldScopes::from_bits(raw);
        if raw & !mask == 0 {
            let Some(scope) = parsed else {
                return Err(TestCaseError::fail("recognized bits must parse"));
            };
            prop_assert_eq!(scope.bits(), raw);
            prop_assert_eq!(scope.is_empty(), raw == 0);
        } else {
            prop_assert!(parsed.is_none());
        }
    }

    #[test]
    fn world_scopes_boolean_lattice_and_attenuation(
        a in recognized_scope_strategy(),
        b in recognized_scope_strategy(),
        c in recognized_scope_strategy(),
    ) {
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.difference(b).intersect(b).is_empty());
        prop_assert_eq!(a.difference(b).union(a.intersect(b)), a);

        // Production contract (world_scopes.rs `attenuate`): succeeds iff
        // self holds DELEGATE, the request keeps JOIN, and the request is
        // contained in self.implied() (CHAT implies HISTORY) — plain
        // subset containment alone is not sufficient.
        let attenuated = a.attenuate(b);
        if a.contains(WorldScopes::DELEGATE)
            && b.contains(WorldScopes::JOIN)
            && a.implied().contains(b)
        {
            prop_assert_eq!(attenuated, Some(b));
        } else {
            prop_assert_eq!(attenuated, None);
        }

        prop_assert_eq!(a.has_admin_authority(), a.is_builder() || a.is_moderator());
        let implied = a.implied();
        prop_assert!(implied.contains(a));
        prop_assert_eq!(implied.implied(), implied);
    }

    #[test]
    fn world_scopes_names_round_trip_and_roles_valid(scope in recognized_scope_strategy()) {
        let names: Vec<&str> = scope.names().collect();
        prop_assert_eq!(WorldScopes::from_names(names), Some(scope));

        for role in WorldScopes::ROLES {
            let Some(role_scope) = WorldScopes::from_role(role) else {
                return Err(TestCaseError::fail("known role must resolve"));
            };
            prop_assert_eq!(WorldScopes::from_bits(role_scope.bits()), Some(role_scope));
        }
    }

    #[test]
    fn embed_viewport_vs_data_coupled_invariants(
        host_names in known_provider_subset(),
        child_names in known_provider_subset(),
        channels in proptest::collection::vec(channel_strategy(), 0..=4),
    ) {
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        let waived = BTreeSet::new();

        let eval = evaluate_embed(&host, &child, &channels, &waived, &PROVIDER_REGISTRY);
        prop_assert!(eval.envelope_level >= eval.host_reducer_level);
        prop_assert!(eval.envelope_level >= eval.child_level);
        prop_assert!(eval.unannotated.is_empty());

        if channels.is_empty() {
            prop_assert_eq!(eval.kind, EmbedKind::ViewportOnly);
            prop_assert_eq!(
                eval.disclosure,
                EmbedDisclosure::Separate {
                    host: host.clone(),
                    child: child.clone(),
                }
            );
            prop_assert!(eval.exfiltration_warnings.is_empty());
        } else {
            prop_assert_eq!(eval.kind, EmbedKind::DataCoupled);
            prop_assert_eq!(
                eval.disclosure,
                EmbedDisclosure::Union {
                    merged: host.upsert(&child),
                }
            );
            let carries_host = channels.iter().any(|ch| ch.direction.carries_host_data());
            if !carries_host || eval.child_level < PurityLevel::L5FetchImpure {
                prop_assert!(eval.exfiltration_warnings.is_empty());
            } else {
                prop_assert!(!eval.exfiltration_warnings.is_empty());
            }
        }
    }

    #[test]
    fn embed_unannotated_providers_refused_unless_waived(
        unknown_suffix in "[a-z0-9]{2,12}",
        waive in any::<bool>(),
    ) {
        let fake_cap = format!("unregistered.cap.{unknown_suffix}");
        let mut child_set = BTreeSet::new();
        child_set.insert(fake_cap.clone());
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &BTreeSet::new());
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_set);

        let missing = unannotated_names(&child, &PROVIDER_REGISTRY);
        prop_assert!(missing.contains(&fake_cap));

        let mut waived = BTreeSet::new();
        if waive {
            waived.insert(fake_cap.clone());
        }
        let eval = evaluate_embed(&host, &child, &[], &waived, &PROVIDER_REGISTRY);
        if waive {
            prop_assert!(!eval.refusals.iter().any(|r| matches!(r, EmbedRefusal::UnannotatedProviders { .. })), "expected no UnannotatedProviders refusal");
        } else {
            prop_assert!(!eval.admitted());
            prop_assert!(eval.refusals.iter().any(|r| matches!(
                r,
                EmbedRefusal::UnannotatedProviders { names } if names.contains(&fake_cap)
            )), "expected UnannotatedProviders refusal naming the fake cap");
        }
    }

    #[test]
    fn world_scopes_attenuation_never_widens_effects_with_embed(
        granted in recognized_scope_strategy(),
        requested in recognized_scope_strategy(),
        host_names in known_provider_subset(),
        child_names in known_provider_subset(),
    ) {
        if let Some(attenuated) = granted.attenuate(requested) {
            for cap in ["chat.say", "chat.history", "kv.get", "http.fetch", "layout.self"] {
                if attenuated.allows_effect(cap) {
                    prop_assert!(granted.allows_effect(cap));
                }
            }
        }
        let host = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &host_names);
        let child = CapabilityProfile::from_names(&PROVIDER_REGISTRY, &child_names);
        let eval = evaluate_embed(&host, &child, &[], &BTreeSet::new(), &PROVIDER_REGISTRY);
        prop_assert!(eval.envelope_level >= eval.child_level);
    }
}
