//! Property-based and boundary audit tests for `id_worlds::multi_node_session::router`
//! (`pkgs/id/crates/id-worlds/src/multi_node_session/router.rs`).
//!
//! Refs #20629, Refs #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    HostAttestation, MultiNodeSessionError, MultiNodeSessionRouter,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

const fn https_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::Https,
    }
}

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #[test]
    fn dispatch_cross_world_frame_enforces_monotonic_nonces_and_appends_exact_effects(
        src_seed in any::<[u8; 32]>(),
        dst_seed in any::<[u8; 32]>(),
        src_world in arb_id(),
        dst_world in arb_id(),
        participant in arb_id(),
        policy_digest in any::<[u8; 32]>(),
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=64), 1..=5),
        base_nonce in 1u64..=100_000u64,
        issued_at_ms in 1_000u64..=1_000_000_000u64,
    ) {
        prop_assume!(src_world != dst_world);

        let src_sk = SigningKey::from_bytes(&src_seed);
        let src_key = src_sk.verifying_key().to_bytes();
        let dst_key = SigningKey::from_bytes(&dst_seed).verifying_key().to_bytes();

        let mut trust_policy = CrossHostTrustPolicy::default();
        trust_policy.pin_host(src_key, "src-host").unwrap();

        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(trust_policy));
        router
            .register_world_authority(&src_world, src_key, true, https_policy())
            .unwrap();
        router
            .register_world_authority(&dst_world, dst_key, true, https_policy())
            .unwrap();

        let attestation = HostAttestation::sign(
            &src_sk,
            &src_world,
            1,
            policy_digest,
            true,
            issued_at_ms,
            60_000,
        )
        .unwrap();
        let now_ms = issued_at_ms.saturating_add(100);

        let mut last_nonce = 0u64;
        for (idx, payload) in payloads.iter().enumerate() {
            let nonce = base_nonce.saturating_add(u64::try_from(idx).unwrap());
            let frame = CrossWorldFrame::sign(
                &src_sk,
                attestation.clone(),
                &dst_world,
                &participant,
                nonce,
                payload.clone(),
            )
            .unwrap();

            let effect = router
                .dispatch_cross_world_frame(&frame, CarrierKind::IrohQuic, now_ms)
                .unwrap();
            prop_assert_eq!(&effect.source_world_id, &src_world);
            prop_assert_eq!(&effect.target_world_id, &dst_world);
            prop_assert_eq!(effect.source_host_key, src_key);
            prop_assert_eq!(&effect.source_participant_id, &participant);
            prop_assert_eq!(effect.nonce, nonce);
            prop_assert_eq!(&effect.payload, payload);
            prop_assert_eq!(effect.delivered_at_ms, now_ms);

            // Replaying the same nonce must fail without appending to delivered_effects.
            let count_before = router.delivered_effects().len();
            let replay = router.dispatch_cross_world_frame(&frame, CarrierKind::IrohQuic, now_ms);
            // Bind first: `prop_assert!` stringifies its expression into a
            // format string, where the `{ .. }` pattern is invalid.
            let is_replay_nonce = matches!(
                &replay,
                Err(MultiNodeSessionError::Trust(
                    CrossHostTrustError::ReplayNonce { .. }
                ))
            );
            prop_assert!(is_replay_nonce, "expected ReplayNonce, got {replay:?}");
            prop_assert_eq!(router.delivered_effects().len(), count_before);

            last_nonce = nonce;
        }

        prop_assert_eq!(router.delivered_effects().len(), payloads.len());
        prop_assert_eq!(
            router.trust_store().last_nonce(&src_key, &src_world, &dst_world),
            Some(last_nonce)
        );
    }

    #[test]
    fn dispatch_refuses_host_impersonation_and_write_disabled_worlds_without_delivery(
        src_seed in any::<[u8; 32]>(),
        impostor_seed in any::<[u8; 32]>(),
        dst_seed in any::<[u8; 32]>(),
        src_world in arb_id(),
        dst_world in arb_id(),
        participant in arb_id(),
        policy_digest in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        disable_source in any::<bool>(),
        disable_target in any::<bool>(),
    ) {
        prop_assume!(src_world != dst_world);
        let src_sk = SigningKey::from_bytes(&src_seed);
        let src_key = src_sk.verifying_key().to_bytes();
        let impostor_sk = SigningKey::from_bytes(&impostor_seed);
        let impostor_key = impostor_sk.verifying_key().to_bytes();
        let dst_key = SigningKey::from_bytes(&dst_seed).verifying_key().to_bytes();
        prop_assume!(src_key != impostor_key);

        // Case A: Impostor host key claiming registered `src_world` fails with HostAuthorityMismatch.
        let mut policy_a = CrossHostTrustPolicy::default();
        policy_a.pin_host(src_key, "src").unwrap();
        policy_a.pin_host(impostor_key, "impostor").unwrap();
        let mut router_a = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy_a));
        router_a
            .register_world_authority(&src_world, src_key, true, https_policy())
            .unwrap();
        router_a
            .register_world_authority(&dst_world, dst_key, true, https_policy())
            .unwrap();

        let fake_att = HostAttestation::sign(
            &impostor_sk,
            &src_world,
            1,
            policy_digest,
            true,
            10_000,
            60_000,
        )
        .unwrap();
        let fake_frame = CrossWorldFrame::sign(
            &impostor_sk,
            fake_att,
            &dst_world,
            &participant,
            1,
            payload.clone(),
        )
        .unwrap();
        let res_a = router_a.dispatch_cross_world_frame(&fake_frame, CarrierKind::Https, 10_100);
        prop_assert_eq!(
            res_a,
            Err(MultiNodeSessionError::HostAuthorityMismatch {
                world_id: src_world.clone(),
            })
        );
        prop_assert!(router_a.delivered_effects().is_empty());

        // Case B: Disabling cross-world writes on source or target forbids delivery.
        if disable_source || disable_target {
            let mut policy_b = CrossHostTrustPolicy::default();
            policy_b.pin_host(src_key, "src").unwrap();
            let mut router_b = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy_b));
            router_b
                .register_world_authority(&src_world, src_key, !disable_source, https_policy())
                .unwrap();
            router_b
                .register_world_authority(&dst_world, dst_key, !disable_target, https_policy())
                .unwrap();

            let att = HostAttestation::sign(
                &src_sk,
                &src_world,
                1,
                policy_digest,
                true,
                10_000,
                60_000,
            )
            .unwrap();
            let frame = CrossWorldFrame::sign(
                &src_sk,
                att,
                &dst_world,
                &participant,
                1,
                payload,
            )
            .unwrap();
            let res_b = router_b.dispatch_cross_world_frame(&frame, CarrierKind::Https, 10_100);
            // Bind first: `prop_assert!` stringifies its expression into a
            // format string, where the `{ .. }` pattern is invalid.
            let is_write_forbidden = matches!(
                &res_b,
                Err(MultiNodeSessionError::Trust(
                    CrossHostTrustError::CrossWorldWriteForbidden { .. }
                ))
            );
            prop_assert!(
                is_write_forbidden,
                "expected CrossWorldWriteForbidden, got {res_b:?}"
            );
            prop_assert!(router_b.delivered_effects().is_empty());
        }
    }

    #[test]
    fn same_world_multi_participant_isolation_and_link_partitioning(
        seed in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        world in arb_id(),
        alice in arb_id(),
        bob in arb_id(),
        token_a in "[a-zA-Z0-9]{8,20}",
        token_b in "[a-zA-Z0-9]{8,20}",
    ) {
        prop_assume!(alice != bob);
        prop_assume!(token_a != token_b);

        let key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
            CrossHostTrustPolicy::default(),
        ));
        router
            .register_world_authority(&world, key, true, https_policy())
            .unwrap();
        router.mint_world_join_cap(&world, cap_a).unwrap();
        router.mint_world_join_cap(&world, cap_b).unwrap();

        router
            .attach_participant(&alice, &world, cap_a, CarrierKind::Https, &token_a)
            .unwrap();
        router
            .attach_participant(&bob, &world, cap_b, CarrierKind::Https, &token_b)
            .unwrap();

        prop_assert_eq!(router.links_for_participant(&alice).len(), 1);
        prop_assert_eq!(router.links_for_participant(&bob).len(), 1);

        // Another participant cannot attach using Alice's resume token.
        let stolen_attach = router.attach_participant(
            "charlie_impostor_00",
            &world,
            cap_a,
            CarrierKind::Https,
            &token_a,
        );
        prop_assert_eq!(
            stolen_attach,
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world.clone(),
                minted_for: world.clone(),
            })
        );

        // Disconnecting Alice does not disturb Bob.
        router.disconnect_world_link(&alice, &world).unwrap();
        prop_assert!(!router.link(&alice, &world).unwrap().connected);
        prop_assert!(router.link(&bob, &world).unwrap().connected);

        // Bob presenting Alice's token on the same world fails with InvalidResumeToken.
        let wrong_tok = router.resume_world_link(&bob, &world, &token_a, CarrierKind::Https);
        prop_assert_eq!(
            wrong_tok,
            Err(MultiNodeSessionError::InvalidResumeToken {
                world_id: world,
            })
        );
    }
}

#[test]
fn registration_and_lookup_error_boundaries() {
    let sk = SigningKey::from_bytes(&[7u8; 32]);
    let key = sk.verifying_key().to_bytes();
    let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
        CrossHostTrustPolicy::default(),
    ));

    for bad_world in ["", "   "] {
        assert_eq!(
            router.register_world_authority(bad_world, key, true, https_policy()),
            Err(MultiNodeSessionError::Trust(
                CrossHostTrustError::EmptyField { field: "world_id" }
            ))
        );
    }

    assert!(matches!(
        router.register_world_authority("world-a", [0u8; 32], true, https_policy()),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::InvalidPublicKey(_)
        ))
    ));

    router
        .register_world_authority("world-a", key, true, https_policy())
        .unwrap();
    assert_eq!(
        router.register_world_authority("world-a", key, true, https_policy()),
        Err(MultiNodeSessionError::WorldAlreadyRegistered(
            "world-a".to_owned()
        ))
    );

    assert_eq!(
        router.mint_world_join_cap("missing", [1u8; 32]),
        Err(MultiNodeSessionError::WorldNotFound("missing".to_owned()))
    );
    assert_eq!(
        router.attach_participant("alice", "missing", [1u8; 32], CarrierKind::Https, "tok-1"),
        Err(MultiNodeSessionError::WorldNotFound("missing".to_owned()))
    );
    assert_eq!(
        router.attach_participant("alice", "world-a", [9u8; 32], CarrierKind::Https, "tok-1"),
        Err(MultiNodeSessionError::InvalidJoinCapability {
            world_id: "world-a".to_owned(),
        })
    );
    assert_eq!(
        router.update_link_carrier("alice", "world-a", CarrierKind::IrohQuic),
        Err(MultiNodeSessionError::LinkNotFound {
            participant_id: "alice".to_owned(),
            world_id: "world-a".to_owned(),
        })
    );
    assert_eq!(
        router.disconnect_world_link("alice", "world-a"),
        Err(MultiNodeSessionError::LinkNotFound {
            participant_id: "alice".to_owned(),
            world_id: "world-a".to_owned(),
        })
    );
    assert_eq!(
        router.resume_world_link("alice", "world-a", "tok-1", CarrierKind::Https),
        Err(MultiNodeSessionError::LinkNotFound {
            participant_id: "alice".to_owned(),
            world_id: "world-a".to_owned(),
        })
    );
}

#[test]
fn reattach_new_token_retains_prior_token_ownership_and_resets_resume_count() {
    let sk = SigningKey::from_bytes(&[11u8; 32]);
    let key = sk.verifying_key().to_bytes();
    let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
        CrossHostTrustPolicy::default(),
    ));
    router
        .register_world_authority("world-a", key, true, https_policy())
        .unwrap();
    router.mint_world_join_cap("world-a", [3u8; 32]).unwrap();

    router
        .attach_participant("alice", "world-a", [3u8; 32], CarrierKind::Https, "tok-old")
        .unwrap();
    router.disconnect_world_link("alice", "world-a").unwrap();
    let resumed = router
        .resume_world_link("alice", "world-a", "tok-old", CarrierKind::IrohQuic)
        .unwrap();
    assert_eq!(resumed.resume_count, 1);

    // Re-attaching the same (participant, world) with a new token updates the link and resets resume_count.
    let reattached = router
        .attach_participant("alice", "world-a", [3u8; 32], CarrierKind::Https, "tok-new")
        .unwrap();
    assert_eq!(reattached.resume_token, "tok-new");
    assert_eq!(reattached.resume_count, 0);

    // Document current behavior: `tok-old` remains retained in `resume_token_owner` (see PROPOSED_ISSUES.md).
    let reuse_old =
        router.attach_participant("bob", "world-a", [3u8; 32], CarrierKind::Https, "tok-old");
    assert_eq!(
        reuse_old,
        Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
            presented_for: "world-a".to_owned(),
            minted_for: "world-a".to_owned(),
        })
    );
}
