//! Cross-module property-based tests for `discovery_client`, `discovery_join`,
//! and `discovery_resolver` (#4406, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, client_resolver, facts_state, plan_join,
    route_for,
};
use id_sync::discovery_resolver::{
    Layer, Offer, Outcome, arbitrate, registry_offer, search, search_filtered,
};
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

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn make_announcement(
    world_seed: [u8; 32],
    node_id: [u8; 32],
    name: &str,
    seq: u64,
    visibility: Visibility,
    occupancy: Occupancy,
    relay: Option<&str>,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&world_seed);
    let world_id = key.verifying_key().to_bytes();
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id,
            name: name.to_owned(),
            description: format!("world {name} description"),
            subject: Subject::Endpoint {
                node_id,
                relay: relay.map(str::to_owned),
            },
            occupancy,
            tags: vec!["xmod".to_owned()],
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq,
            facts_hash,
        },
    )
    .unwrap()
}

fn make_facts(op_seed: [u8; 32], world: &str, epoch: u64) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&op_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset: "audit-rules".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW - 60,
            expires_at: None,
        },
        &key,
    )
}

fn make_registry(reg_seed: [u8; 32], listed: Vec<SignedAnnouncement>) -> SignedRegistryList {
    let mut registry = Registry::new(SigningKey::from_bytes(&reg_seed), "audit-reg").unwrap();
    for ann in listed {
        registry.include(ann, NOW - 30).unwrap();
    }
    registry.publish(NOW - 10).unwrap()
}

proptest! {
    #[test]
    fn client_config_subscriptions_filter_and_order_resolver_registries(
        reg_a_seed in prop::array::uniform32(any::<u8>()),
        reg_b_seed in prop::array::uniform32(any::<u8>()),
        reg_c_seed in prop::array::uniform32(any::<u8>()),
        relay_required in any::<bool>(),
    ) {
        prop_assume!(reg_a_seed != reg_b_seed && reg_b_seed != reg_c_seed && reg_a_seed != reg_c_seed);

        let list_a = make_registry(reg_a_seed, Vec::new());
        let list_b = make_registry(reg_b_seed, Vec::new());
        let list_c = make_registry(reg_c_seed, Vec::new());

        let key_a = list_a.list.registry_key;
        let key_b = list_b.list.registry_key;
        let key_c = list_c.list.registry_key;

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.relay_required = relay_required;
        prop_assert_eq!(direct_connections_allowed(cfg.relay_required), !relay_required);
        prop_assert!(!pkarr_publishable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));
        prop_assert!(!registry_listable(None));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));

        cfg.subscribe(key_b);
        cfg.subscribe(key_a);
        cfg.subscribe(key_b); // duplicate ignored
        prop_assert_eq!(cfg.subscribed_registries.len(), 2);
        prop_assert!(cfg.is_subscribed(&key_a));
        prop_assert!(cfg.is_subscribed(&key_b));
        prop_assert!(!cfg.is_subscribed(&key_c));

        // Fetched in reverse/mixed order plus an unsubscribed registry C.
        let resolver = client_resolver(&cfg, None, vec![list_c, list_a, list_b]);
        let kept_keys: Vec<[u8; 32]> = resolver
            .registries()
            .iter()
            .map(|r| r.list.registry_key)
            .collect();
        prop_assert_eq!(kept_keys, vec![key_b, key_a]);

        cfg.unsubscribe(&key_b);
        prop_assert!(!cfg.is_subscribed(&key_b));
        prop_assert_eq!(cfg.subscribed_registries, vec![key_a]);
    }

    #[test]
    fn arbitrate_prefers_highest_seq_and_breaks_ties_by_layer_order(
        world_seed in prop::array::uniform32(any::<u8>()),
        node_a in prop::array::uniform32(any::<u8>()),
        node_b in prop::array::uniform32(any::<u8>()),
        reg_key in prop::array::uniform32(any::<u8>()),
        invite_seq in 1_u64..100,
        pkarr_seq in 1_u64..100,
        reg_seq in 1_u64..100,
    ) {
        let ann_invite = make_announcement(
            world_seed,
            node_a,
            "Alpha",
            invite_seq,
            Visibility::Listed,
            Occupancy::HasRoom,
            Some("https://relay-a.example"),
            None,
        );
        let ann_pkarr = make_announcement(
            world_seed,
            node_b,
            "Alpha",
            pkarr_seq,
            Visibility::Listed,
            Occupancy::HasRoom,
            Some("https://relay-b.example"),
            None,
        );
        let ann_reg = make_announcement(
            world_seed,
            node_a,
            "Alpha",
            reg_seq,
            Visibility::Listed,
            Occupancy::HasRoom,
            Some("https://relay-c.example"),
            None,
        );
        let world_id = ann_invite.announcement.world_id;

        // Deliberately pass offers out of Layer order.
        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(ann_reg)),
                (Layer::Pkarr, Offer::Announcement(ann_pkarr)),
                (Layer::Invite, Offer::Announcement(ann_invite)),
            ],
            NOW,
        )
        .unwrap();

        let max_seq = invite_seq.max(pkarr_seq).max(reg_seq);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if invite_seq == max_seq {
            Layer::Invite
        } else if pkarr_seq == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);

        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, outcome)| matches!(outcome, Outcome::Chosen))
            .count();
        prop_assert_eq!(chosen_count, 1);

        // Unlisted announcement served by a registry must be refused.
        let unlisted = make_announcement(
            world_seed,
            node_a,
            "Privateish",
            max_seq + 10,
            Visibility::Unlisted,
            Occupancy::HasRoom,
            None,
            None,
        );
        let err = arbitrate(
            &world_id,
            vec![(Layer::Registry(reg_key), Offer::Announcement(unlisted))],
            NOW,
        );
        prop_assert!(err.is_err());
    }

    #[test]
    fn plan_join_enforces_route_and_facts_policy_across_settings(
        world_seed in prop::array::uniform32(any::<u8>()),
        op_seed in prop::array::uniform32(any::<u8>()),
        node_id in prop::array::uniform32(any::<u8>()),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        has_relay in any::<bool>(),
        bind_matching_facts in any::<bool>(),
        supply_facts in any::<bool>(),
        epoch in 1_u64..1_000,
    ) {
        let relay = if has_relay {
            Some("https://relay.audit.example")
        } else {
            None
        };
        let facts = make_facts(op_seed, "harbor", epoch);
        let facts_hash = if bind_matching_facts {
            Some(facts.facts.digest_bytes())
        } else {
            Some([0xAA; 32])
        };

        let invite = make_announcement(
            world_seed,
            node_id,
            "Harbor",
            7,
            Visibility::Unlisted,
            Occupancy::HasRoom,
            relay,
            facts_hash,
        );
        let world_id = invite.announcement.world_id;

        let expected_facts = facts_state(
            &invite.announcement,
            if supply_facts { Some(&facts) } else { None },
        );
        match &expected_facts {
            FactsState::Verified(_) => {
                prop_assert!(expected_facts.is_verified());
                prop_assert_eq!(expected_facts.disclosure(), FACTS_VERIFIED_DISCLOSURE);
            }
            FactsState::Mismatched(_) => {
                prop_assert!(!expected_facts.is_verified());
                prop_assert_eq!(expected_facts.disclosure(), FACTS_MISMATCH_DISCLOSURE);
            }
            FactsState::Absent => {
                prop_assert!(!expected_facts.is_verified());
                prop_assert_eq!(expected_facts.disclosure(), FACTS_ABSENT_DISCLOSURE);
            }
        }

        let cfg = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required,
        };
        let route_res = route_for(&cfg, relay);
        let mut http = EmptyRelays;
        let plan_res = block_on(plan_join(
            &cfg,
            None,
            Vec::new(),
            &mut http,
            &world_id,
            Some(invite),
            if supply_facts { Some(facts) } else { None },
            NOW,
        ));

        let should_succeed = (!relay_required || has_relay)
            && (!facts_required || (supply_facts && bind_matching_facts));
        prop_assert_eq!(plan_res.is_ok(), should_succeed);

        if let Ok(plan) = plan_res {
            prop_assert_eq!(plan.node_id, node_id);
            prop_assert_eq!(plan.facts, expected_facts);
            let route = route_res.unwrap();
            prop_assert_eq!(&plan.route, &route);
            match &plan.route {
                JoinRoute::RelayOnly { .. } => {
                    prop_assert!(!plan.route.opens_direct());
                    prop_assert_eq!(plan.route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                }
                JoinRoute::DirectAllowed { .. } => {
                    prop_assert!(plan.route.opens_direct());
                    prop_assert_eq!(plan.route.disclosure(), DIRECT_DISCLOSURE);
                }
            }
        }
    }

    #[test]
    fn search_filtered_merges_highest_seq_and_respects_occupancy(
        reg1_seed in prop::array::uniform32(any::<u8>()),
        reg2_seed in prop::array::uniform32(any::<u8>()),
        world_seed in prop::array::uniform32(any::<u8>()),
        node_id in prop::array::uniform32(any::<u8>()),
        seq_low in 1_u64..50,
        seq_delta in 1_u64..50,
        occ in arb_occupancy(),
    ) {
        prop_assume!(reg1_seed != reg2_seed);
        let seq_high = seq_low + seq_delta;

        let ann_low = make_announcement(
            world_seed,
            node_id,
            "Beacon",
            seq_low,
            Visibility::Listed,
            occ,
            None,
            None,
        );
        let ann_high = make_announcement(
            world_seed,
            node_id,
            "Beacon",
            seq_high,
            Visibility::Listed,
            occ,
            None,
            None,
        );
        let world_id = ann_low.announcement.world_id;

        let r1 = make_registry(reg1_seed, vec![ann_low]);
        let r2 = make_registry(reg2_seed, vec![ann_high]);

        prop_assert!(matches!(registry_offer(&r1, &world_id), Offer::Announcement(_)));
        prop_assert!(matches!(registry_offer(&r1, &[0xFF; 32]), Offer::Absent));

        let lists = vec![r1, r2];
        let all = search(&lists, "BEACON", NOW);
        prop_assert_eq!(all.len(), 1);
        prop_assert_eq!(all[0].announcement.announcement.seq, seq_high);

        let matched = search_filtered(&lists, "xmod", Some(occ), NOW);
        prop_assert_eq!(matched.len(), 1);
        prop_assert_eq!(matched[0].announcement.announcement.world_id, world_id);

        let other_occ = match occ {
            Occupancy::HasRoom => Occupancy::Full,
            Occupancy::NearFull | Occupancy::Full => Occupancy::HasRoom,
        };
        let empty = search_filtered(&lists, "beacon", Some(other_occ), NOW);
        prop_assert!(empty.is_empty());
    }
}
