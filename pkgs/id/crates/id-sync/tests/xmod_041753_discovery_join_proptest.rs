//! Integration property-based tests for [`id_sync::discovery_join`].
//!
//! Audited source: `pkgs/id/crates/id-sync/src/discovery_join.rs` (`Refs #15646`).
//! Run telemetry: model `Gemini` (generic runtime identifier),
//! UTC `2026-12-30T04:17:53Z`, local `2026-12-29T22:17:53-06:00`,
//! seed prefix `276589c1804e5e19` (Rank #1 of 8 unlocked non-recent modules).

use std::collections::BTreeSet;
use std::future::Future;

use anyhow::Result;
use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, client_resolver, facts_state, plan_join,
    route_for,
};
use id_sync::discovery_resolver::Layer;
use id_sync::registry::{Registry, SignedRegistryList};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

struct EmptyRelays;

impl BridgeHttp for EmptyRelays {
    fn request(
        &mut self,
        _request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse>> + Send {
        std::future::ready(Ok(HttpResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        }))
    }
}

fn make_announcement(
    seed: u8,
    seq: u64,
    visibility: Visibility,
    node_id: [u8; 32],
    relay: Option<String>,
    facts_hash: Option<[u8; 32]>,
) -> Result<SignedAnnouncement, String> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: format!("World-{seed}"),
            description: "property test world".to_owned(),
            subject: Subject::Endpoint { node_id, relay },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq,
            facts_hash,
        },
    )
    .map_err(|e| format!("sign announcement failed: {e}"))
}

fn make_facts(seed: u8, world_name: &str, epoch: u64) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&[seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset: "rules-v1".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW - 60,
            expires_at: None,
        },
        &key,
    )
}

fn make_registry_list(
    seed: u8,
    listed: Option<SignedAnnouncement>,
) -> Result<SignedRegistryList, String> {
    let mut reg = Registry::new(SigningKey::from_bytes(&[seed; 32]), "proptest registry")
        .map_err(|e| format!("registry new failed: {e}"))?;
    if let Some(ann) = listed {
        reg.include(ann, NOW - 30)
            .map_err(|e| format!("registry include failed: {e}"))?;
    }
    reg.publish(NOW - 10)
        .map_err(|e| format!("registry publish failed: {e}"))
}

#[test]
fn disclosure_constants_are_distinct_and_non_empty() {
    let disclosures = [
        DIRECT_DISCLOSURE,
        RELAY_REQUIRED_DISCLOSURE,
        FACTS_VERIFIED_DISCLOSURE,
        FACTS_MISMATCH_DISCLOSURE,
        FACTS_ABSENT_DISCLOSURE,
    ];
    for text in disclosures {
        assert!(!text.is_empty());
    }
    let unique: BTreeSet<&str> = disclosures.into_iter().collect();
    assert_eq!(unique.len(), disclosures.len());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// `route_for` enforces relay-required mode strictly: when `relay_required`
    /// is true, `None` fails and `Some(r)` yields `RelayOnly` (never direct);
    /// when false, both `None` and `Some(r)` yield `DirectAllowed`.
    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay in prop::option::of("https://[a-z0-9]{1,12}\\.example"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        let result = route_for(&config, relay.as_deref());
        match (relay_required, relay) {
            (true, None) => {
                prop_assert!(result.is_err());
            }
            (true, Some(r)) => {
                let Ok(route) = result else {
                    return Err(TestCaseError::fail("expected RelayOnly route"));
                };
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, maybe_r) => {
                let Ok(route) = result else {
                    return Err(TestCaseError::fail("expected DirectAllowed route"));
                };
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: maybe_r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }

    /// `facts_state` returns `Absent` for `None`, `Verified` iff the bound hash
    /// equals `record.facts.digest_bytes()` and the signature verifies, and
    /// `Mismatched` when unbound, digest-mismatched, or signature-corrupted.
    #[test]
    fn facts_state_tracks_digest_binding_and_signature_integrity(
        op_seed in 1_u8..=250,
        world_name in "[a-zA-Z0-9_-]{1,16}",
        epoch in 1_u64..1_000,
        flip_byte in 0_usize..64,
        flip_mask in 1_u8..=255,
    ) {
        let record = make_facts(op_seed, &world_name, epoch);
        let digest = record.facts.digest_bytes();

        let Ok(bound) = make_announcement(7, 1, Visibility::Unlisted, [8_u8; 32], None, Some(digest)) else {
            return Err(TestCaseError::fail("failed to build bound announcement"));
        };
        let Ok(unbound) = make_announcement(7, 1, Visibility::Unlisted, [8_u8; 32], None, None) else {
            return Err(TestCaseError::fail("failed to build unbound announcement"));
        };

        let absent = facts_state(&bound.announcement, None);
        prop_assert_eq!(&absent, &FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        let verified = facts_state(&bound.announcement, Some(&record));
        prop_assert_eq!(&verified, &FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        let unbound_mismatch = facts_state(&unbound.announcement, Some(&record));
        prop_assert_eq!(&unbound_mismatch, &FactsState::Mismatched(record.clone()));
        prop_assert!(!unbound_mismatch.is_verified());
        prop_assert_eq!(unbound_mismatch.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        let mut tampered = record;
        tampered.signature[flip_byte] ^= flip_mask;
        let sig_mismatch = facts_state(&bound.announcement, Some(&tampered));
        prop_assert_eq!(&sig_mismatch, &FactsState::Mismatched(tampered));
        prop_assert!(!sig_mismatch.is_verified());
        prop_assert_eq!(sig_mismatch.disclosure(), FACTS_MISMATCH_DISCLOSURE);
    }

    /// `client_resolver` keeps only subscribed registries, preserves the exact
    /// subscription order regardless of fetch order, and deduplicates repeated
    /// fetched lists for the same registry key.
    #[test]
    fn client_resolver_filters_deduplicates_and_preserves_subscription_order(
        sub_seeds in prop::collection::btree_set(1_u8..=40, 0..6),
        extra_seeds in prop::collection::btree_set(41_u8..=80, 0..4),
        reverse_fetch in any::<bool>(),
    ) {
        let ordered_subs: Vec<u8> = sub_seeds.into_iter().collect();
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        let mut expected_keys = Vec::new();
        let mut fetched = Vec::new();

        for &seed in &ordered_subs {
            let Ok(list) = make_registry_list(seed, None) else {
                return Err(TestCaseError::fail("failed to make subscribed list"));
            };
            config.subscribe(list.list.registry_key);
            expected_keys.push(list.list.registry_key);
            fetched.push(list.clone());
            // Duplicate fetched list for the same subscribed registry.
            fetched.push(list);
        }
        for seed in extra_seeds {
            let Ok(list) = make_registry_list(seed, None) else {
                return Err(TestCaseError::fail("failed to make unsubscribed list"));
            };
            fetched.push(list);
        }
        if reverse_fetch {
            fetched.reverse();
        }

        let resolver = client_resolver(&config, None, fetched);
        let actual_keys: Vec<[u8; 32]> = resolver
            .registries()
            .iter()
            .map(|list| list.list.registry_key)
            .collect();
        prop_assert_eq!(actual_keys, expected_keys);
    }

    /// `plan_join` enforces `facts_required` and `relay_required` together:
    /// a valid invite plans iff both requirements are satisfied, and carries
    /// the exact `node_id`, `route`, and `facts` state.
    #[test]
    fn plan_join_enforces_relay_and_facts_gates_together(
        node_id in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        has_relay in any::<bool>(),
        supply_matching_facts in any::<bool>(),
        epoch in 1_u64..500,
    ) {
        let record = make_facts(19, "Harbor", epoch);
        let relay = if has_relay {
            Some("https://relay.example".to_owned())
        } else {
            None
        };
        let Ok(invite) = make_announcement(
            23,
            5,
            Visibility::Unlisted,
            node_id,
            relay.clone(),
            Some(record.facts.digest_bytes()),
        ) else {
            return Err(TestCaseError::fail("failed to build invite"));
        };
        let world_id = invite.announcement.world_id;

        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;
        config.facts_required = facts_required;

        let supplied_facts = if supply_matching_facts {
            Some(record.clone())
        } else {
            None
        };

        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };

        let outcome = rt.block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(invite),
            supplied_facts,
            NOW,
        ));

        let should_succeed = (!relay_required || has_relay) && (!facts_required || supply_matching_facts);
        if should_succeed {
            let Ok(plan) = outcome else {
                return Err(TestCaseError::fail("expected plan_join to succeed"));
            };
            prop_assert_eq!(plan.node_id, node_id);
            prop_assert_eq!(plan.resolution.layer, Layer::Invite);
            prop_assert_eq!(plan.route.opens_direct(), !relay_required);
            prop_assert_eq!(plan.facts.is_verified(), supply_matching_facts);
        } else {
            prop_assert!(outcome.is_err());
        }
    }

    /// `plan_join` always refuses a `Subject::Program` announcement, even when
    /// it is validly signed and delivered via an invite link.
    #[test]
    fn plan_join_refuses_program_announcements(
        content_hash in any::<[u8; 32]>(),
        seq in 1_u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&[31_u8; 32]);
        let world_id = key.verifying_key().to_bytes();
        let Ok(program) = SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id,
                name: "Prog".to_owned(),
                description: "not a world".to_owned(),
                subject: Subject::Program { content_hash },
                occupancy: Occupancy::HasRoom,
                tags: Vec::new(),
                visibility: Visibility::Unlisted,
                issued_at: NOW - 60,
                expires_at: NOW + 3_600,
                seq,
                facts_hash: None,
            },
        ) else {
            return Err(TestCaseError::fail("failed to sign program announcement"));
        };

        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };

        let config = ClientDiscoveryConfig::fresh_self_host();
        let outcome = rt.block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut EmptyRelays,
            &world_id,
            Some(program),
            None,
            NOW,
        ));
        prop_assert!(outcome.is_err());
    }

    /// When both an invite and a subscribed registry carry valid listed
    /// announcements for the same world, `plan_join` chooses the strictly
    /// higher `seq` announcement and records the corresponding winning layer.
    #[test]
    fn plan_join_picks_fresher_seq_between_invite_and_subscribed_registry(
        invite_seq in 1_u64..500,
        delta in 1_u64..500,
        registry_is_newer in any::<bool>(),
    ) {
        let (inv_s, reg_s) = if registry_is_newer {
            (invite_seq, invite_seq.saturating_add(delta))
        } else {
            (invite_seq.saturating_add(delta), invite_seq)
        };

        let Ok(inv_ann) = make_announcement(
            41,
            inv_s,
            Visibility::Listed,
            [1_u8; 32],
            Some("https://inv.example".to_owned()),
            None,
        ) else {
            return Err(TestCaseError::fail("failed to sign invite announcement"));
        };
        let Ok(reg_ann) = make_announcement(
            41,
            reg_s,
            Visibility::Listed,
            [2_u8; 32],
            Some("https://reg.example".to_owned()),
            None,
        ) else {
            return Err(TestCaseError::fail("failed to sign registry announcement"));
        };
        let world_id = inv_ann.announcement.world_id;
        let Ok(reg_list) = make_registry_list(55, Some(reg_ann)) else {
            return Err(TestCaseError::fail("failed to publish registry list"));
        };
        let reg_key = reg_list.list.registry_key;
        let config = ClientDiscoveryConfig::hosted_with_curated(reg_key);

        let Ok(rt) = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        else {
            return Err(TestCaseError::fail("failed to build tokio runtime"));
        };

        let Ok(plan) = rt.block_on(plan_join(
            &config,
            None,
            vec![reg_list],
            &mut EmptyRelays,
            &world_id,
            Some(inv_ann),
            None,
            NOW,
        )) else {
            return Err(TestCaseError::fail("plan_join failed unexpectedly"));
        };

        if registry_is_newer {
            prop_assert_eq!(plan.resolution.layer, Layer::Registry(reg_key));
            prop_assert_eq!(plan.resolution.announcement.announcement.seq, reg_s);
            prop_assert_eq!(plan.node_id, [2_u8; 32]);
        } else {
            prop_assert_eq!(plan.resolution.layer, Layer::Invite);
            prop_assert_eq!(plan.resolution.announcement.announcement.seq, inv_s);
            prop_assert_eq!(plan.node_id, [1_u8; 32]);
        }
    }
}
