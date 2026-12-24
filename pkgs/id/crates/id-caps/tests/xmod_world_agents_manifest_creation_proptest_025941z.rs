//! Cross-module property-based tests for `world_agents` × `world_manifest` × `creation_cap`.
//!
//! Run telemetry:
//! - Active model: Gemini (runtime exposes only generic name `Gemini`)
//! - Run UTC: 2026-12-24T02:59:41Z
//! - Run America/Chicago: 2026-12-23T20:59:41-06:00
//! - Seed: Gemini|2026-12-24T02:59:41Z|2026-12-23T20:59:41-06:00

use std::collections::BTreeSet;

use id_caps::creation_cap::{
    AttenuateError, Attenuation, CreationAct, CreationCap, CreationDenial, CreationGrant,
    CreationLedger, CreationRequest, CreationRights, MAX_KIND_LEN, MAX_NAMESPACE_LEN, Namespace,
    ObjectKind, SourceEvent,
};
use id_caps::world_agents::{ConcurrencyCaps, WorldAgents};
use id_caps::world_manifest::{WorldManifest, WorldState, apply, fold_reported_ceiling, parse, plan};
use proptest::prelude::*;

proptest! {
    #[test]
    fn concurrency_caps_and_world_agents_preserve_role_bounds(
        world in "[a-z0-9_-]{1,24}",
        role in "[a-z0-9_-]{1,16}",
        cap_a in any::<u32>(),
        cap_b in any::<u32>(),
    ) {
        let empty = ConcurrencyCaps::none();
        prop_assert_eq!(empty.cap(&role), None);

        let updated = empty.with(role.clone(), cap_a).with(role.clone(), cap_b);
        prop_assert_eq!(updated.cap(&role), Some(cap_b));

        let mut agents = WorldAgents::new(world.clone(), updated.clone());
        prop_assert_eq!(agents.world(), world.as_str());
        prop_assert_eq!(agents.caps(), &updated);
        prop_assert_eq!(agents.holding(&role), 0);
        prop_assert!(agents.presence().is_empty());

        let reset = ConcurrencyCaps::none();
        agents.set_caps(reset.clone());
        prop_assert_eq!(agents.caps(), &reset);
    }

    #[test]
    fn world_manifest_with_hex_hash_and_seed_round_trips_and_converges(
        hex_hash in "[0-9a-f]{8,32}",
        seed in any::<u64>(),
    ) {
        let manifest = WorldManifest {
            module_hash: Some(hex_hash),
            seed: Some(seed),
            ..WorldManifest::default()
        };
        prop_assert!(manifest.validate().is_ok());

        let toml_res = manifest.to_toml();
        prop_assert!(toml_res.is_ok());
        if let Ok(toml_text) = toml_res {
            let parsed = parse(&toml_text);
            prop_assert!(parsed.is_ok());
            if let Ok(parsed_manifest) = parsed {
                prop_assert_eq!(parsed_manifest.clone(), manifest);

                let mut state = WorldState::default();
                let first_steps = plan(&parsed_manifest, &state);
                prop_assert!(!first_steps.is_empty());
                prop_assert!(apply(&first_steps, &mut state).is_ok());

                let second_steps = plan(&parsed_manifest, &state);
                prop_assert!(second_steps.is_empty());
            }
        }
    }

    #[test]
    fn creation_rights_lattice_and_bit_decoding_hold(a_bits in 0u8..=3u8, b_bits in 0u8..=3u8, invalid in 4u8..=255u8) {
        prop_assert_eq!(CreationRights::from_bits(invalid), None);
        let a = CreationRights::from_bits(a_bits);
        let b = CreationRights::from_bits(b_bits);
        prop_assert!(a.is_some());
        prop_assert!(b.is_some());
        if let (Some(ra), Some(rb)) = (a, b) {
            prop_assert_eq!(ra.bits(), a_bits);
            prop_assert_eq!(ra.union(rb), rb.union(ra));
            prop_assert_eq!(ra.union(ra), ra);
            prop_assert!(CreationRights::ALL.contains(ra));
            prop_assert!(ra.contains(CreationRights::NONE));
        }
    }

    #[test]
    fn creation_cap_issue_attenuate_and_ledger_enforce_quota_and_expiry(
        ns_raw in "[a-z][a-z0-9_-]{0,15}",
        kind_raw in "[a-z][a-z0-9_-]{0,15}",
        quota in 1u64..=6u64,
        expires_at in 10u64..=10_000u64,
        nonce1 in any::<u64>(),
        nonce2 in any::<u64>(),
    ) {
        prop_assume!(nonce1 != nonce2);
        let ns_res = Namespace::new(&ns_raw);
        let kind_res = ObjectKind::new(&kind_raw);
        prop_assert!(ns_res.is_ok());
        prop_assert!(kind_res.is_ok());
        if let (Ok(ns), Ok(kind)) = (ns_res, kind_res) {
            let mut kinds = BTreeSet::new();
            kinds.insert(kind.clone());

            let cap1_res = CreationCap::issue(CreationGrant {
                holder: "agent-alpha".to_owned(),
                namespace: ns.clone(),
                kinds: kinds.clone(),
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce: nonce1,
            });
            let cap2_res = CreationCap::issue(CreationGrant {
                holder: "agent-alpha".to_owned(),
                namespace: ns.clone(),
                kinds,
                rights: CreationRights::ALL,
                quota,
                expires_at,
                nonce: nonce2,
            });
            prop_assert!(cap1_res.is_ok());
            prop_assert!(cap2_res.is_ok());

            if let (Ok(cap1), Ok(cap2)) = (cap1_res, cap2_res) {
                prop_assert_ne!(cap1.grant, cap2.grant);
                prop_assert!(!cap1.is_expired(expires_at - 1));
                prop_assert!(cap1.is_expired(expires_at));

                // Widening quota or expiry must be refused.
                let wider_quota = cap1.attenuate(&Attenuation {
                    quota: Some(quota + 1),
                    ..Attenuation::default()
                });
                prop_assert!(matches!(wider_quota, Err(AttenuateError::LargerQuota { .. })));

                let later_expiry = cap1.attenuate(&Attenuation {
                    expires_at: Some(expires_at + 1),
                    ..Attenuation::default()
                });
                prop_assert!(matches!(later_expiry, Err(AttenuateError::LaterExpiry { .. })));

                // Narrowing to Objects-only succeeds and preserves grant/holder/namespace.
                let narrowed_res = cap1.attenuate(&Attenuation {
                    rights: Some(CreationRights::OBJECTS),
                    quota: Some(quota),
                    expires_at: Some(expires_at),
                    ..Attenuation::default()
                });
                prop_assert!(narrowed_res.is_ok());

                if let Ok(narrowed) = narrowed_res {
                    prop_assert_eq!(narrowed.grant, cap1.grant);
                    prop_assert_eq!(narrowed.namespace, cap1.namespace);

                    let mut ledger = CreationLedger::new();
                    let req_obj = CreationRequest {
                        namespace: ns.clone(),
                        kind: kind.clone(),
                        act: CreationAct::Object,
                        source: SourceEvent::Bridge {
                            network: "irc".to_owned(),
                            message_id: "m1".to_owned(),
                        },
                    };
                    let req_link = CreationRequest {
                        namespace: ns,
                        kind,
                        act: CreationAct::Link,
                        source: SourceEvent::Bridge {
                            network: "irc".to_owned(),
                            message_id: "m2".to_owned(),
                        },
                    };

                    // Refused act must not consume quota.
                    prop_assert!(matches!(
                        ledger.authorize(&narrowed, &req_link, expires_at - 1),
                        Err(CreationDenial::ActNotGranted(CreationAct::Link))
                    ));
                    prop_assert_eq!(ledger.used(&narrowed.grant), 0);

                    // Refused expiry must not consume quota.
                    prop_assert!(matches!(
                        ledger.authorize(&narrowed, &req_obj, expires_at),
                        Err(CreationDenial::Expired { .. })
                    ));
                    prop_assert_eq!(ledger.used(&narrowed.grant), 0);

                    // Exactly `quota` valid creations succeed with sequential numbers.
                    for expected_seq in 1..=quota {
                        let prov = ledger.authorize(&narrowed, &req_obj, expires_at - 1);
                        prop_assert!(prov.is_ok());
                        if let Ok(p) = prov {
                            prop_assert_eq!(p.sequence, expected_seq);
                        }
                    }
                    prop_assert_eq!(ledger.used(&narrowed.grant), quota);

                    // Next creation hits QuotaExhausted and records exactly one exhaustion event.
                    prop_assert!(matches!(
                        ledger.authorize(&narrowed, &req_obj, expires_at - 1),
                        Err(CreationDenial::QuotaExhausted(_))
                    ));
                    prop_assert_eq!(ledger.exhaustion_events().len(), 1);
                }
            }
        }
    }
}

#[test]
fn namespace_and_kind_bounds_and_empty_ceiling_fold() {
    assert!(Namespace::new("").is_err());
    assert!(ObjectKind::new("").is_err());
    assert!(Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + 1)).is_err());
    assert!(ObjectKind::new(&"a".repeat(MAX_KIND_LEN + 1)).is_err());
    assert_eq!(fold_reported_ceiling(Vec::new()), Some(Vec::new()));
}
