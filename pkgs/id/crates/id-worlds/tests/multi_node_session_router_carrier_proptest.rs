//! Property-based tests for `id_worlds::multi_node_session::router` carrier
//! non-downgrade, cross-world credential isolation, and JSON round-trips.

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, MultiNodeSessionError,
    MultiNodeSessionRouter,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind, TransportError};
use proptest::prelude::*;

fn arb_carrier() -> impl Strategy<Value = CarrierKind> {
    prop_oneof![
        Just(CarrierKind::Gopher),
        Just(CarrierKind::Telnet),
        Just(CarrierKind::SneakernetBundle),
        Just(CarrierKind::GeminiTls),
        Just(CarrierKind::Https),
        Just(CarrierKind::Ssh),
        Just(CarrierKind::IrohQuic),
    ]
}

fn arb_valid_route_policy() -> impl Strategy<Value = AsymmetricRoutePolicy> {
    arb_carrier().prop_flat_map(|min_carrier| {
        let min_tier = min_carrier.security_tier();
        let all = [
            CarrierKind::Gopher,
            CarrierKind::Telnet,
            CarrierKind::SneakernetBundle,
            CarrierKind::GeminiTls,
            CarrierKind::Https,
            CarrierKind::Ssh,
            CarrierKind::IrohQuic,
        ];
        let valid_reads: Vec<CarrierKind> = all
            .into_iter()
            .filter(|c| c.security_tier() >= min_tier)
            .collect();
        let valid_writes: Vec<CarrierKind> = all
            .into_iter()
            .filter(|c| c.security_tier() >= min_tier && c.supports_writes())
            .collect();
        (
            Just(min_carrier),
            proptest::sample::select(valid_reads),
            proptest::sample::select(valid_writes),
        )
            .prop_map(|(min_c, read_c, write_c)| AsymmetricRoutePolicy {
                min_carrier: min_c,
                read_carrier: read_c,
                write_carrier: write_c,
            })
    })
}

fn host_key_from_seed(seed: [u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(&seed).verifying_key().to_bytes()
}

fn new_router() -> MultiNodeSessionRouter {
    MultiNodeSessionRouter::new(CrossHostTrustStore::new(CrossHostTrustPolicy::default()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn carrier_update_enforces_non_downgrade_and_read_only_refusal(
        seed in any::<[u8; 32]>(),
        cap_digest in any::<[u8; 32]>(),
        policy in arb_valid_route_policy(),
        new_carrier in arb_carrier(),
        world_suffix in "[a-z0-9]{1,12}",
        participant_suffix in "[a-z0-9]{1,12}",
    ) {
        let world_id = format!("world-{world_suffix}");
        let participant_id = format!("user-{participant_suffix}");
        let token = format!("resume-{world_suffix}-{participant_suffix}");
        let host_key = host_key_from_seed(seed);

        let mut router = new_router();
        prop_assert!(
            router
                .register_world_authority(&world_id, host_key, true, policy.clone())
                .is_ok()
        );
        prop_assert!(router.mint_world_join_cap(&world_id, cap_digest).is_ok());

        let attached = router.attach_participant(
            &participant_id,
            &world_id,
            cap_digest,
            policy.write_carrier,
            &token,
        );
        prop_assert!(attached.is_ok());

        let result = router.update_link_carrier(&participant_id, &world_id, new_carrier);
        let expected_read_only = !new_carrier.supports_writes();
        let expected_downgrade =
            new_carrier.supports_writes() && new_carrier.security_tier() < policy.min_carrier.security_tier();

        if expected_read_only {
            prop_assert_eq!(
                result,
                Err(MultiNodeSessionError::Transport(TransportError::ReadOnlyCarrier(
                    new_carrier
                )))
            );
            let link = router.link(&participant_id, &world_id);
            prop_assert_eq!(link.map(|l| l.carrier), Some(policy.write_carrier));
        } else if expected_downgrade {
            prop_assert_eq!(
                result,
                Err(MultiNodeSessionError::Transport(TransportError::CarrierDowngrade {
                    required: policy.min_carrier,
                    required_tier: policy.min_carrier.security_tier(),
                    proposed: new_carrier,
                    proposed_tier: new_carrier.security_tier(),
                }))
            );
            let link = router.link(&participant_id, &world_id);
            prop_assert_eq!(link.map(|l| l.carrier), Some(policy.write_carrier));
        } else {
            prop_assert!(result.is_ok());
            let link = router.link(&participant_id, &world_id);
            prop_assert_eq!(link.map(|l| l.carrier), Some(new_carrier));
        }
    }

    #[test]
    fn cross_world_cap_and_resume_token_isolation(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        policy_a in arb_valid_route_policy(),
        policy_b in arb_valid_route_policy(),
        resume_cycles in 1_u64..=5_u64,
    ) {
        prop_assume!(cap_a != cap_b);
        let host_a = host_key_from_seed(seed_a);
        let host_b = host_key_from_seed(seed_b);

        let mut router = new_router();
        prop_assert!(
            router
                .register_world_authority("world-alpha", host_a, true, policy_a.clone())
                .is_ok()
        );
        prop_assert!(
            router
                .register_world_authority("world-beta", host_b, true, policy_b.clone())
                .is_ok()
        );
        prop_assert!(router.mint_world_join_cap("world-alpha", cap_a).is_ok());
        prop_assert!(router.mint_world_join_cap("world-beta", cap_b).is_ok());

        // Minting world-alpha's capability on world-beta must be refused.
        prop_assert_eq!(
            router.mint_world_join_cap("world-beta", cap_a),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: "world-beta".to_owned(),
                minted_for: "world-alpha".to_owned(),
            })
        );

        // Attaching to world-beta with world-alpha's capability must be refused.
        prop_assert_eq!(
            router.attach_participant("alice", "world-beta", cap_a, policy_b.write_carrier, "tok-b"),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: "world-beta".to_owned(),
                minted_for: "world-alpha".to_owned(),
            })
        );

        prop_assert!(
            router
                .attach_participant("alice", "world-alpha", cap_a, policy_a.write_carrier, "tok-a")
                .is_ok()
        );
        // Reusing world-alpha's resume token on world-beta must be refused.
        prop_assert_eq!(
            router.attach_participant("alice", "world-beta", cap_b, policy_b.write_carrier, "tok-a"),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: "world-beta".to_owned(),
                minted_for: "world-alpha".to_owned(),
            })
        );

        prop_assert!(
            router
                .attach_participant("alice", "world-beta", cap_b, policy_b.write_carrier, "tok-b")
                .is_ok()
        );

        // Resuming world-beta with world-alpha's token must fail closed.
        prop_assert_eq!(
            router.resume_world_link("alice", "world-beta", "tok-a", policy_b.write_carrier),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: "world-beta".to_owned(),
                minted_for: "world-alpha".to_owned(),
            })
        );

        // Disconnect and resume world-alpha repeatedly; sibling world-beta stays untouched.
        for expected_count in 1..=resume_cycles {
            prop_assert!(router.disconnect_world_link("alice", "world-alpha").is_ok());
            prop_assert_eq!(
                router.link("alice", "world-alpha").map(|l| l.connected),
                Some(false)
            );
            prop_assert_eq!(
                router.link("alice", "world-beta").map(|l| l.connected),
                Some(true)
            );
            let resumed = router.resume_world_link(
                "alice",
                "world-alpha",
                "tok-a",
                policy_a.write_carrier,
            );
            prop_assert!(resumed.is_ok());
            prop_assert_eq!(
                router.link("alice", "world-alpha").map(|l| (l.connected, l.resume_count)),
                Some((true, expected_count))
            );
            prop_assert_eq!(
                router.link("alice", "world-beta").map(|l| (l.connected, l.resume_count)),
                Some((true, 0))
            );
        }
    }

    #[test]
    fn router_json_roundtrip_preserves_authority_and_links(
        seed in any::<[u8; 32]>(),
        cap_digest in any::<[u8; 32]>(),
        policy in arb_valid_route_policy(),
        allow_cross_write in any::<bool>(),
    ) {
        let host_key = host_key_from_seed(seed);
        let mut router = new_router();
        prop_assert!(
            router
                .register_world_authority("world-rt", host_key, allow_cross_write, policy.clone())
                .is_ok()
        );
        prop_assert!(router.mint_world_join_cap("world-rt", cap_digest).is_ok());
        prop_assert!(
            router
                .attach_participant("bob", "world-rt", cap_digest, policy.write_carrier, "tok-rt")
                .is_ok()
        );
        prop_assert!(router.disconnect_world_link("bob", "world-rt").is_ok());
        prop_assert!(
            router
                .resume_world_link("bob", "world-rt", "tok-rt", policy.write_carrier)
                .is_ok()
        );

        // A populated router is not JSON-round-trippable as a whole:
        // its links map is keyed by (participant, world) tuples and its
        // cap map by [u8; 32] digests, neither of which serde_json can
        // use as an object key. Production's own tests round-trip the
        // router as a whole only via postcard (router.rs, in-crate) and
        // round-trip the authority record and the link individually
        // through JSON (router.rs serde tests) -- the same split the
        // sibling multi_node_session_router_proptest uses. Mirror it:
        // JSON-round-trip the link and the authority record, and check
        // the router's own views of them are unchanged.
        let link_before = router.link("bob", "world-rt").cloned();
        prop_assert!(link_before.is_some());
        if let Some(link) = link_before {
            let link_json = serde_json::to_string(&link);
            prop_assert!(link_json.is_ok());
            if let Ok(json) = link_json {
                let decoded: Result<id_worlds::multi_node_session::ParticipantWorldLink, _> =
                    serde_json::from_str(&json);
                prop_assert_eq!(decoded.ok(), Some(link));
            }
        }
        let authority_before = router.worlds().first().map(|rec| (*rec).clone());
        prop_assert!(authority_before.is_some());
        if let Some(authority) = authority_before {
            let auth_json = serde_json::to_string(&authority);
            prop_assert!(auth_json.is_ok());
            if let Ok(json) = auth_json {
                let decoded: Result<id_worlds::multi_node_session::WorldAuthorityRecord, _> =
                    serde_json::from_str(&json);
                prop_assert_eq!(decoded.ok(), Some(authority));
            }
        }
        prop_assert_eq!(router.worlds().len(), 1);
        prop_assert_eq!(
            router.link("bob", "world-rt").map(|l| (l.connected, l.resume_count)),
            Some((true, 1))
        );
    }

    #[test]
    fn whitespace_world_id_and_duplicate_registration_fail_closed(
        seed_1 in any::<[u8; 32]>(),
        seed_2 in any::<[u8; 32]>(),
        policy in arb_valid_route_policy(),
        spaces in "[ \t\n\r]{0,8}",
        world_id in "[a-z][a-z0-9_-]{1,12}",
    ) {
        let host_1 = host_key_from_seed(seed_1);
        let host_2 = host_key_from_seed(seed_2);
        let mut router = new_router();

        prop_assert_eq!(
            router.register_world_authority(spaces, host_1, false, policy.clone()),
            Err(MultiNodeSessionError::Trust(
                CrossHostTrustError::EmptyField { field: "world_id" }
            ))
        );
        prop_assert!(router.worlds().is_empty());

        prop_assert!(
            router
                .register_world_authority(&world_id, host_1, false, policy.clone())
                .is_ok()
        );
        prop_assert_eq!(
            router.register_world_authority(&world_id, host_2, true, policy),
            Err(MultiNodeSessionError::WorldAlreadyRegistered(world_id.clone()))
        );
        prop_assert_eq!(router.worlds().len(), 1);
        prop_assert_eq!(router.worlds().first().map(|w| w.host_key), Some(host_1));
    }
}
