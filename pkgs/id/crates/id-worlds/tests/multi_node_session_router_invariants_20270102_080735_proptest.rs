//! Property-based integration invariants for `id_worlds::multi_node_session::router`.
//!
//! Verifies per-world link isolation across disconnect and F12.11 resume,
//! cross-world join-capability and resume-token reuse rejection, strict
//! `AsymmetricRoutePolicy` carrier non-downgrade enforcement, and canonical
//! Ed25519 host authority registration invariants.

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::{
    CrossHostTrustPolicy, CrossHostTrustStore, MultiNodeSessionError, MultiNodeSessionRouter,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

fn strict_quic_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::IrohQuic,
        read_carrier: CarrierKind::IrohQuic,
        write_carrier: CarrierKind::IrohQuic,
    }
}

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn arb_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{8,24}"
}

fn key_from_seed(seed: [u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(&seed).verifying_key().to_bytes()
}

proptest! {
    #[test]
    fn prop_disconnect_and_resume_isolates_sibling_world_and_increments_resume_count(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        world_a in arb_id(),
        world_b in arb_id(),
        participant in arb_id(),
        token_a in arb_token(),
        token_b in arb_token(),
        wrong_token in arb_token(),
        resume_cycles in 1usize..=5usize,
    ) {
        prop_assume!(world_a != world_b);
        prop_assume!(cap_a != cap_b);
        prop_assume!(token_a != token_b);
        prop_assume!(wrong_token != token_a && wrong_token != token_b);

        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
            CrossHostTrustPolicy::default(),
        ));
        prop_assert!(
            router
                .register_world_authority(&world_a, key_from_seed(seed_a), true, strict_quic_policy())
                .is_ok()
        );
        prop_assert!(
            router
                .register_world_authority(&world_b, key_from_seed(seed_b), true, strict_quic_policy())
                .is_ok()
        );
        prop_assert!(router.mint_world_join_cap(&world_a, cap_a).is_ok());
        prop_assert!(router.mint_world_join_cap(&world_b, cap_b).is_ok());

        let attach_a = router.attach_participant(
            &participant,
            &world_a,
            cap_a,
            CarrierKind::IrohQuic,
            &token_a,
        );
        let attach_b = router.attach_participant(
            &participant,
            &world_b,
            cap_b,
            CarrierKind::IrohQuic,
            &token_b,
        );
        prop_assert!(attach_a.is_ok());
        prop_assert!(attach_b.is_ok());
        prop_assert_eq!(router.links_for_participant(&participant).len(), 2);

        prop_assert!(router.disconnect_world_link(&participant, &world_a).is_ok());
        let Some(link_a_after_drop) = router.link(&participant, &world_a) else {
            return Err(TestCaseError::fail("world_a link missing after disconnect"));
        };
        let Some(link_b_after_drop) = router.link(&participant, &world_b) else {
            return Err(TestCaseError::fail("world_b link missing after disconnect"));
        };
        prop_assert!(!link_a_after_drop.connected);
        prop_assert!(link_b_after_drop.connected);
        prop_assert_eq!(link_b_after_drop.resume_count, 0);

        let cross_resume = router.resume_world_link(
            &participant,
            &world_a,
            &token_b,
            CarrierKind::IrohQuic,
        );
        prop_assert_eq!(
            cross_resume,
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_a.clone(),
                minted_for: world_b.clone(),
            })
        );

        let invalid_resume = router.resume_world_link(
            &participant,
            &world_a,
            &wrong_token,
            CarrierKind::IrohQuic,
        );
        prop_assert_eq!(
            invalid_resume,
            Err(MultiNodeSessionError::InvalidResumeToken {
                world_id: world_a.clone(),
            })
        );

        for expected_count in 1..=resume_cycles {
            prop_assert!(router.disconnect_world_link(&participant, &world_a).is_ok());
            let resumed = router.resume_world_link(
                &participant,
                &world_a,
                &token_a,
                CarrierKind::IrohQuic,
            );
            let Ok(link) = resumed else {
                return Err(TestCaseError::fail("valid resume_world_link unexpectedly failed"));
            };
            let Ok(expected_u64) = u64::try_from(expected_count) else {
                return Err(TestCaseError::fail("resume count conversion failed"));
            };
            prop_assert!(link.connected);
            prop_assert_eq!(link.resume_count, expected_u64);
        }

        let Some(link_b_final) = router.link(&participant, &world_b) else {
            return Err(TestCaseError::fail("world_b link missing at end"));
        };
        prop_assert!(link_b_final.connected);
        prop_assert_eq!(link_b_final.resume_count, 0);
    }

    #[test]
    fn prop_cross_world_cap_reuse_and_unknown_world_are_rejected(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        unminted_cap in any::<[u8; 32]>(),
        world_a in arb_id(),
        world_b in arb_id(),
        unknown_world in arb_id(),
        participant in arb_id(),
        token in arb_token(),
    ) {
        prop_assume!(world_a != world_b);
        prop_assume!(unknown_world != world_a && unknown_world != world_b);
        prop_assume!(cap_a != unminted_cap);

        let mut router = MultiNodeSessionRouter::default();
        prop_assert!(
            router
                .register_world_authority(&world_a, key_from_seed(seed_a), true, strict_quic_policy())
                .is_ok()
        );
        prop_assert!(
            router
                .register_world_authority(&world_b, key_from_seed(seed_b), true, strict_quic_policy())
                .is_ok()
        );
        prop_assert!(router.mint_world_join_cap(&world_a, cap_a).is_ok());

        prop_assert_eq!(
            router.mint_world_join_cap(&world_b, cap_a),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_b.clone(),
                minted_for: world_a.clone(),
            })
        );
        prop_assert_eq!(
            router.attach_participant(&participant, &world_b, cap_a, CarrierKind::IrohQuic, &token),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_b.clone(),
                minted_for: world_a.clone(),
            })
        );
        prop_assert_eq!(
            router.attach_participant(
                &participant,
                &world_a,
                unminted_cap,
                CarrierKind::IrohQuic,
                &token,
            ),
            Err(MultiNodeSessionError::InvalidJoinCapability {
                world_id: world_a.clone(),
            })
        );
        prop_assert_eq!(
            router.mint_world_join_cap(&unknown_world, unminted_cap),
            Err(MultiNodeSessionError::WorldNotFound(unknown_world))
        );
    }

    #[test]
    fn prop_carrier_non_downgrade_enforced_on_attach_update_and_resume(
        seed in any::<[u8; 32]>(),
        cap in any::<[u8; 32]>(),
        world_id in arb_id(),
        participant in arb_id(),
        token in arb_token(),
    ) {
        let mut router = MultiNodeSessionRouter::default();
        prop_assert!(
            router
                .register_world_authority(&world_id, key_from_seed(seed), true, strict_quic_policy())
                .is_ok()
        );
        prop_assert!(router.mint_world_join_cap(&world_id, cap).is_ok());

        let downgraded_attach = router.attach_participant(
            &participant,
            &world_id,
            cap,
            CarrierKind::Https,
            &token,
        );
        prop_assert!(matches!(downgraded_attach, Err(MultiNodeSessionError::Transport(_))));

        prop_assert!(
            router
                .attach_participant(&participant, &world_id, cap, CarrierKind::IrohQuic, &token)
                .is_ok()
        );

        let downgraded_update =
            router.update_link_carrier(&participant, &world_id, CarrierKind::Https);
        prop_assert!(matches!(downgraded_update, Err(MultiNodeSessionError::Transport(_))));
        let Some(after_failed_update) = router.link(&participant, &world_id) else {
            return Err(TestCaseError::fail("link missing after rejected carrier update"));
        };
        prop_assert_eq!(after_failed_update.carrier, CarrierKind::IrohQuic);

        prop_assert!(router.disconnect_world_link(&participant, &world_id).is_ok());
        let downgraded_resume =
            router.resume_world_link(&participant, &world_id, &token, CarrierKind::Https);
        prop_assert!(matches!(downgraded_resume, Err(MultiNodeSessionError::Transport(_))));
        let Some(after_failed_resume) = router.link(&participant, &world_id) else {
            return Err(TestCaseError::fail("link missing after rejected resume"));
        };
        prop_assert!(!after_failed_resume.connected);
        prop_assert_eq!(after_failed_resume.resume_count, 0);
    }

    #[test]
    fn prop_register_world_authority_rejects_all_zero_key_and_tracks_worlds(
        seeds in proptest::collection::vec(any::<[u8; 32]>(), 1..=6),
    ) {
        let mut router = MultiNodeSessionRouter::default();
        let zero_res = router.register_world_authority(
            "world-zero",
            [0u8; 32],
            true,
            strict_quic_policy(),
        );
        prop_assert!(matches!(zero_res, Err(MultiNodeSessionError::Trust(_))));
        prop_assert!(router.worlds().is_empty());

        for (idx, seed) in seeds.iter().enumerate() {
            let wid = format!("world-{idx}");
            prop_assert!(
                router
                    .register_world_authority(wid, key_from_seed(*seed), true, strict_quic_policy())
                    .is_ok()
            );
        }
        prop_assert_eq!(router.worlds().len(), seeds.len());
        prop_assert!(router.delivered_effects().is_empty());
    }
}
