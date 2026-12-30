//! Property-based tests for `id_sync::discovery_join` (Refs #15646).
//!
//! Covers `route_for`, `JoinRoute` disclosures, `facts_state` classification,
//! `plan_join` relay-required and facts-required enforcement, program subject
//! refusal, and subscription filtering in `client_resolver`.

use std::future::Future;

use anyhow::Result;
use ed25519_dalek::SigningKey;
use futures_lite::future::block_on;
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
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, plan_join, route_for,
};
use id_sync::registry::Registry;
use proptest::prelude::*;

struct EmptyHttp;

impl BridgeHttp for EmptyHttp {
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

fn make_facts(operator: &SigningKey, issued_at: u64, epoch: u64) -> SignedWorldFacts {
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at,
            expires_at: None,
        },
        operator,
    )
}

fn make_announcement(
    world_key: &SigningKey,
    subject: Subject,
    now: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    Announcement {
        world_id: world_key.verifying_key().to_bytes(),
        name: "Harbor".to_owned(),
        description: "a quiet world".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: now - 60,
        expires_at: now + 3_600,
        seq: 1,
        facts_hash,
    }
}

proptest! {
    #[test]
    fn route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay in prop::option::of("https://[a-z]{3,12}\\.example"),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required,
        };
        let res = route_for(&config, relay.as_deref());
        match (relay_required, relay) {
            (false, r) => {
                let Ok(route) = res else {
                    return Err(TestCaseError::fail("direct-allowed route should succeed"));
                };
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(r)) => {
                let Ok(route) = res else {
                    return Err(TestCaseError::fail("relay-only with relay should succeed"));
                };
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(res.is_err());
            }
        }
    }

    #[test]
    fn facts_state_classifies_absent_verified_mismatch_and_bad_signature(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        alt_op_seed in any::<[u8; 32]>(),
        epoch in 1u64..10_000,
        now in 10_000u64..1_000_000_000,
    ) {
        prop_assume!(op_seed != alt_op_seed);

        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let alt_op_key = SigningKey::from_bytes(&alt_op_seed);

        let record = make_facts(&op_key, now, epoch);
        let other = make_facts(&op_key, now, epoch + 1);
        let mut bad_sig = record.clone();
        bad_sig.signature = SignedWorldFacts::sign(record.facts.clone(), &alt_op_key).signature;

        let bound = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            now,
            Some(record.facts.digest_bytes()),
        );
        let unbound = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id: [8; 32],
                relay: None,
            },
            now,
            None,
        );

        let absent = facts_state(&bound, None);
        prop_assert_eq!(&absent, &FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        let verified = facts_state(&bound, Some(&record));
        prop_assert_eq!(&verified, &FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        let unsolicited = facts_state(&unbound, Some(&record));
        prop_assert_eq!(&unsolicited, &FactsState::Mismatched(record));
        prop_assert!(!unsolicited.is_verified());
        prop_assert_eq!(unsolicited.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        let wrong_digest = facts_state(&bound, Some(&other));
        prop_assert_eq!(&wrong_digest, &FactsState::Mismatched(other));
        prop_assert!(!wrong_digest.is_verified());

        let wrong_sig = facts_state(&bound, Some(&bad_sig));
        prop_assert_eq!(&wrong_sig, &FactsState::Mismatched(bad_sig));
        prop_assert!(!wrong_sig.is_verified());
    }

    #[test]
    fn plan_join_with_invite_enforces_relay_required_and_preserves_node_id(
        world_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000_000,
        relay_required in any::<bool>(),
        has_relay in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let relay = has_relay.then(|| "https://relay.example".to_owned());
        let body = make_announcement(
            &world_key,
            Subject::Endpoint { node_id, relay },
            now,
            None,
        );
        let Ok(invite) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing invite failed"));
        };
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        let mut http = EmptyHttp;
        let res = block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut http,
            &world_id,
            Some(invite),
            None,
            now,
        ));
        if relay_required && !has_relay {
            prop_assert!(res.is_err());
        } else {
            let Ok(plan) = res else {
                return Err(TestCaseError::fail("expected valid join plan"));
            };
            prop_assert_eq!(plan.node_id, node_id);
            prop_assert_eq!(plan.route.opens_direct(), !relay_required);
            prop_assert_eq!(plan.facts, FactsState::Absent);
        }
    }

    #[test]
    fn plan_join_enforces_facts_required_policy(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000_000,
        facts_required in any::<bool>(),
        supply_valid_facts in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let op_key = SigningKey::from_bytes(&op_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let record = make_facts(&op_key, now, 1);
        let body = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: Some("https://relay.example".to_owned()),
            },
            now,
            Some(record.facts.digest_bytes()),
        );
        let Ok(invite) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing invite failed"));
        };
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required: false,
            facts_required,
        };
        let mut http = EmptyHttp;
        let supplied = supply_valid_facts.then_some(record);
        let res = block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut http,
            &world_id,
            Some(invite),
            supplied,
            now,
        ));
        if facts_required && !supply_valid_facts {
            prop_assert!(res.is_err());
        } else {
            let Ok(plan) = res else {
                return Err(TestCaseError::fail("expected valid join plan"));
            };
            prop_assert_eq!(plan.facts.is_verified(), supply_valid_facts);
        }
    }

    #[test]
    fn plan_join_refuses_program_subject_announcements(
        world_seed in any::<[u8; 32]>(),
        content_hash in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000_000,
        relay_required in any::<bool>(),
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let body = make_announcement(
            &world_key,
            Subject::Program { content_hash },
            now,
            None,
        );
        let Ok(invite) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing program announcement failed"));
        };
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        let mut http = EmptyHttp;
        let res = block_on(plan_join(
            &config,
            None,
            Vec::new(),
            &mut http,
            &world_id,
            Some(invite),
            None,
            now,
        ));
        prop_assert!(res.is_err());
    }

    #[test]
    fn client_resolver_and_plan_join_ignore_unsubscribed_registries(
        world_seed in any::<[u8; 32]>(),
        sub_reg_seed in any::<[u8; 32]>(),
        other_reg_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        now in 10_000u64..1_000_000_000,
    ) {
        prop_assume!(sub_reg_seed != other_reg_seed);

        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let sub_key = SigningKey::from_bytes(&sub_reg_seed);
        let other_key = SigningKey::from_bytes(&other_reg_seed);

        let body = make_announcement(
            &world_key,
            Subject::Endpoint {
                node_id,
                relay: Some("https://relay.example".to_owned()),
            },
            now,
            None,
        );
        let Ok(ann) = SignedAnnouncement::sign(&world_key, body) else {
            return Err(TestCaseError::fail("signing announcement failed"));
        };
        let Ok(mut other_reg) = Registry::new(other_key.clone(), "other policy") else {
            return Err(TestCaseError::fail("creating registry failed"));
        };
        if other_reg.include(ann, now - 30).is_err() {
            return Err(TestCaseError::fail("including announcement failed"));
        }
        let Ok(other_list) = other_reg.publish(now - 10) else {
            return Err(TestCaseError::fail("publishing registry list failed"));
        };

        let mut config = ClientDiscoveryConfig::hosted_with_curated(
            sub_key.verifying_key().to_bytes(),
        );
        let mut http = EmptyHttp;
        let unsub_res = block_on(plan_join(
            &config,
            None,
            vec![other_list.clone()],
            &mut http,
            &world_id,
            None,
            None,
            now,
        ));
        prop_assert!(unsub_res.is_err());

        config.subscribe(other_key.verifying_key().to_bytes());
        let sub_res = block_on(plan_join(
            &config,
            None,
            vec![other_list],
            &mut http,
            &world_id,
            None,
            None,
            now,
        ));
        let Ok(plan) = sub_res else {
            return Err(TestCaseError::fail("subscribed registry should resolve join"));
        };
        prop_assert_eq!(plan.node_id, node_id);
    }
}
