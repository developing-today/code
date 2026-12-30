//! Cross-module property-based tests for `library_manifest`, `world_agents`,
//! and `world_caps` invariants in `id-caps`.

use std::collections::BTreeSet;

use id_caps::library_manifest::{BuildMode, LibraryKind, LibraryManifest};
use id_caps::world_agents::{ConcurrencyCaps, WorldAgents};
use id_caps::world_caps::{
    CapLedger, Decision, MAX_KV_KEY_BYTES, MAX_SCHEDULE_ID_BYTES, MAX_SCHEDULE_RECURRENCES,
    PRODUCTION_CATALOG_ENTRIES, PROVIDER_REGISTRY, Subscription, validate_blob_hash,
    validate_kv_key, validate_schedule_id, validate_schedule_recurrence,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,20}".prop_map(String::from)
}

/// Library manifest requirements validate against the PRODUCTION
/// catalog, which is narrower than the provider registry.
fn production_catalog_name_strategy() -> impl Strategy<Value = &'static str> {
    let names: Vec<&'static str> = PRODUCTION_CATALOG_ENTRIES
        .iter()
        .map(|entry| entry.name)
        .collect();
    proptest::sample::select(names)
}

fn catalog_name_strategy() -> impl Strategy<Value = &'static str> {
    let names: Vec<&'static str> = PROVIDER_REGISTRY
        .entries()
        .iter()
        .map(|entry| entry.name)
        .collect();
    proptest::sample::select(names)
}

proptest! {
    #[test]
    fn library_manifest_pure_and_unknown_requirement_boundaries(
        name in ident_strategy(),
        hash_hex in "[0-9a-f]{8,24}",
        cap in production_catalog_name_strategy(),
        bogus_suffix in "[a-z0-9]{4,12}",
    ) {
        let pure_kdl = format!(
            "library \"{name}\" version=\"1.0.0\" {{\n    kind \"{}\"\n    build-mode \"{}\"\n    hash \"blake3:{hash_hex}\"\n    license \"MIT\"\n}}\n",
            LibraryKind::SourceLibrary.as_str(),
            BuildMode::CompileIn.as_str(),
        );
        let parsed = LibraryManifest::parse(&pure_kdl);
        prop_assert!(parsed.is_ok());
        if let Ok(manifest) = parsed {
            prop_assert_eq!(manifest.name.as_str(), name.as_str());
            prop_assert_eq!(manifest.kind, LibraryKind::SourceLibrary);
            prop_assert_eq!(manifest.build_mode, BuildMode::CompileIn);
            prop_assert!(manifest.is_pure());
            prop_assert!(manifest.is_structurally_pure(&PROVIDER_REGISTRY));
        }

        let with_req_kdl = format!(
            "library \"{name}\" version=\"1.0.0\" {{\n    kind \"dll-library\"\n    build-mode \"dll\"\n    hash \"blake3:{hash_hex}\"\n    license \"MIT\"\n    platform {{\n        requires \"{cap}\"\n    }}\n}}\n"
        );
        let parsed_req = LibraryManifest::parse(&with_req_kdl);
        prop_assert!(parsed_req.is_ok());
        if let Ok(manifest) = parsed_req {
            prop_assert!(!manifest.is_pure());
            prop_assert!(manifest.requirement_names().contains(cap));
        }

        let bogus_kdl = format!(
            "library \"{name}\" version=\"1.0.0\" {{\n    kind \"dll-library\"\n    build-mode \"dll\"\n    hash \"blake3:{hash_hex}\"\n    license \"MIT\"\n    platform {{\n        requires \"bogus.cap.{bogus_suffix}\"\n    }}\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&bogus_kdl).is_err());

        let world_kind_kdl = format!(
            "library \"{name}\" version=\"1.0.0\" {{\n    kind \"world\"\n    build-mode \"dll\"\n    hash \"blake3:{hash_hex}\"\n    license \"MIT\"\n}}\n"
        );
        prop_assert!(LibraryManifest::parse(&world_kind_kdl).is_err());
    }

    #[test]
    fn world_agents_concurrency_caps_and_empty_presence_invariants(
        world_id in ident_strategy(),
        role_a in ident_strategy(),
        role_b in ident_strategy(),
        cap_a in 0u32..=128,
        cap_b in 0u32..=128,
        agent_key in any::<[u8; 32]>(),
        now in any::<u64>(),
    ) {
        let caps = ConcurrencyCaps::none().with(role_a.clone(), cap_a);
        prop_assert_eq!(caps.cap(&role_a), Some(cap_a));
        if role_a != role_b {
            prop_assert_eq!(caps.cap(&role_b), None);
        }

        let mut agents = WorldAgents::new(world_id.clone(), caps);
        prop_assert_eq!(agents.world(), world_id.as_str());
        prop_assert_eq!(agents.caps().cap(&role_a), Some(cap_a));
        prop_assert_eq!(agents.holding(&role_a), 0);
        prop_assert!(agents.presence().is_empty());
        prop_assert!(agents.events().is_empty());
        prop_assert!(agents.session(&agent_key).is_none());
        prop_assert!(agents.spend(&agent_key, now).is_none());

        let updated = ConcurrencyCaps::none().with(role_b.clone(), cap_b);
        agents.set_caps(updated);
        prop_assert_eq!(agents.caps().cap(&role_b), Some(cap_b));
    }

    #[test]
    fn world_caps_validators_ledger_attenuation_and_subscription_roundtrip(
        over_sched in 1usize..=32,
        over_kv in 1usize..=32,
        bad_hex_len in 0usize..=63,
        cap in catalog_name_strategy(),
        actor_permits in any::<bool>(),
    ) {
        prop_assert!(validate_schedule_id("").is_err());
        let long_sched = "a".repeat(MAX_SCHEDULE_ID_BYTES + over_sched);
        prop_assert!(validate_schedule_id(&long_sched).is_err());

        prop_assert!(validate_kv_key("").is_err());
        let long_kv = "k".repeat(MAX_KV_KEY_BYTES + over_kv);
        prop_assert!(validate_kv_key(&long_kv).is_err());

        let short_hash = "0".repeat(bad_hex_len);
        prop_assert!(validate_blob_hash(&short_hash).is_err());

        prop_assert!(validate_schedule_recurrence(Some(0), Some(1)).is_err());
        prop_assert!(
            validate_schedule_recurrence(Some(1_000), Some(MAX_SCHEDULE_RECURRENCES + 1)).is_err()
        );

        // Ledger attenuation: effective() is always a subset of granted() intersect allowed().
        let mut granted = BTreeSet::new();
        granted.insert(cap.to_owned());
        let mut ledger = CapLedger::new(granted.clone(), false);
        ledger.set_allowed(granted.clone());

        let decision = ledger.decide_for(cap, actor_permits);
        if actor_permits {
            prop_assert_eq!(decision, Decision::Allow);
        } else {
            prop_assert!(matches!(decision, Decision::Deny(_)), "expected Deny");
        }

        let effective = ledger.effective();
        for name in &effective {
            prop_assert!(ledger.granted().contains(name));
            prop_assert!(ledger.allowed().contains(name));
        }

        // Subscription round-trip preserves capability name and spec,
        // except bare "loc.watch", which production normalizes to the
        // default interval (loc.watch:5000).
        let sub = Subscription::parse(cap);
        prop_assert_eq!(sub.cap(), cap);
        if cap == "loc.watch" {
            prop_assert_eq!(sub.spec(), "loc.watch:5000");
        } else {
            prop_assert_eq!(sub.spec(), cap);
        }
    }
}
