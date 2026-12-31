//! Property-based edge-case tests for [`id_worlds::multi_node_session::router`].

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::router::{MultiNodeSessionError, MultiNodeSessionRouter};
use id_worlds::multi_node_session::{CrossHostTrustPolicy, CrossHostTrustStore};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z][a-z0-9_-]{1,14}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("w1".to_owned()).boxed())
}

fn token_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-zA-Z0-9_-]{8,24}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("resume-tok-1".to_owned()).boxed())
}

fn quic_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::IrohQuic,
        read_carrier: CarrierKind::IrohQuic,
        write_carrier: CarrierKind::IrohQuic,
    }
}

fn https_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::Https,
    }
}

fn new_router() -> MultiNodeSessionRouter {
    MultiNodeSessionRouter::new(CrossHostTrustStore::new(CrossHostTrustPolicy::default()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn duplicate_world_registration_and_blank_world_id_fail_closed(
        seed in any::<[u8; 32]>(),
        world_id in ident_strategy(),
        blank in "[ \t]{0,6}",
    ) {
        let key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let mut router = new_router();

        prop_assert!(router.register_world_authority(blank, key, true, quic_policy()).is_err());

        router
            .register_world_authority(&world_id, key, true, quic_policy())
            .map_err(|err| TestCaseError::fail(format!("first register failed: {err}")))?;
        let dup = router.register_world_authority(&world_id, key, false, quic_policy());
        prop_assert_eq!(dup, Err(MultiNodeSessionError::WorldAlreadyRegistered(world_id)));
    }

    #[test]
    fn unminted_join_cap_is_rejected_with_invalid_join_capability(
        seed in any::<[u8; 32]>(),
        world_id in ident_strategy(),
        participant in ident_strategy(),
        cap_digest in any::<[u8; 32]>(),
        token in token_strategy(),
    ) {
        let key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let mut router = new_router();
        router
            .register_world_authority(&world_id, key, true, quic_policy())
            .map_err(|err| TestCaseError::fail(format!("register failed: {err}")))?;

        let res = router.attach_participant(
            &participant,
            &world_id,
            cap_digest,
            CarrierKind::IrohQuic,
            token,
        );
        prop_assert_eq!(
            res,
            Err(MultiNodeSessionError::InvalidJoinCapability { world_id })
        );
    }

    #[test]
    fn disconnect_and_resume_on_world_a_never_disturbs_sibling_world_b(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        world_base in ident_strategy(),
        participant in ident_strategy(),
        token_a in token_strategy(),
        token_b in token_strategy(),
    ) {
        prop_assume!(cap_a != cap_b);
        prop_assume!(token_a != token_b);
        let world_a = format!("{world_base}-a");
        let world_b = format!("{world_base}-b");
        let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut router = new_router();
        router
            .register_world_authority(&world_a, key_a, true, quic_policy())
            .map_err(|err| TestCaseError::fail(format!("reg a: {err}")))?;
        router
            .register_world_authority(&world_b, key_b, true, quic_policy())
            .map_err(|err| TestCaseError::fail(format!("reg b: {err}")))?;
        router
            .mint_world_join_cap(&world_a, cap_a)
            .map_err(|err| TestCaseError::fail(format!("mint a: {err}")))?;
        router
            .mint_world_join_cap(&world_b, cap_b)
            .map_err(|err| TestCaseError::fail(format!("mint b: {err}")))?;

        router
            .attach_participant(&participant, &world_a, cap_a, CarrierKind::IrohQuic, &token_a)
            .map_err(|err| TestCaseError::fail(format!("attach a: {err}")))?;
        router
            .attach_participant(&participant, &world_b, cap_b, CarrierKind::IrohQuic, &token_b)
            .map_err(|err| TestCaseError::fail(format!("attach b: {err}")))?;

        router
            .disconnect_world_link(&participant, &world_a)
            .map_err(|err| TestCaseError::fail(format!("disconnect a: {err}")))?;

        let link_a_down = router
            .link(&participant, &world_a)
            .ok_or_else(|| TestCaseError::fail("missing link a"))?;
        let link_b_untouched = router
            .link(&participant, &world_b)
            .ok_or_else(|| TestCaseError::fail("missing link b"))?;
        prop_assert!(!link_a_down.connected);
        prop_assert!(link_b_untouched.connected);
        prop_assert_eq!(link_b_untouched.resume_count, 0);

        let resumed_a = router
            .resume_world_link(&participant, &world_a, &token_a, CarrierKind::IrohQuic)
            .map_err(|err| TestCaseError::fail(format!("resume a: {err}")))?;
        prop_assert!(resumed_a.connected);
        prop_assert_eq!(resumed_a.resume_count, 1);

        let link_b_after = router
            .link(&participant, &world_b)
            .ok_or_else(|| TestCaseError::fail("missing link b after"))?;
        prop_assert!(link_b_after.connected);
        prop_assert_eq!(link_b_after.resume_count, 0);
    }

    #[test]
    fn cross_world_resume_token_reuse_is_refused(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        world_base in ident_strategy(),
        participant in ident_strategy(),
        token_a in token_strategy(),
        token_b in token_strategy(),
    ) {
        prop_assume!(cap_a != cap_b);
        prop_assume!(token_a != token_b);
        let world_a = format!("{world_base}-a");
        let world_b = format!("{world_base}-b");
        let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut router = new_router();
        router
            .register_world_authority(&world_a, key_a, true, quic_policy())
            .map_err(|err| TestCaseError::fail(format!("reg a: {err}")))?;
        router
            .register_world_authority(&world_b, key_b, true, quic_policy())
            .map_err(|err| TestCaseError::fail(format!("reg b: {err}")))?;
        router
            .mint_world_join_cap(&world_a, cap_a)
            .map_err(|err| TestCaseError::fail(format!("mint a: {err}")))?;
        router
            .mint_world_join_cap(&world_b, cap_b)
            .map_err(|err| TestCaseError::fail(format!("mint b: {err}")))?;
        router
            .attach_participant(&participant, &world_a, cap_a, CarrierKind::IrohQuic, &token_a)
            .map_err(|err| TestCaseError::fail(format!("attach a: {err}")))?;
        router
            .attach_participant(&participant, &world_b, cap_b, CarrierKind::IrohQuic, &token_b)
            .map_err(|err| TestCaseError::fail(format!("attach b: {err}")))?;

        let err = router.resume_world_link(&participant, &world_b, &token_a, CarrierKind::IrohQuic);
        prop_assert_eq!(
            err,
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_b,
                minted_for: world_a,
            })
        );
    }

    #[test]
    fn update_link_carrier_enforces_route_policy_and_rejects_missing_link(
        seed in any::<[u8; 32]>(),
        world_id in ident_strategy(),
        participant in ident_strategy(),
        cap_digest in any::<[u8; 32]>(),
        token in token_strategy(),
    ) {
        let key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let mut router = new_router();
        router
            .register_world_authority(&world_id, key, true, https_policy())
            .map_err(|err| TestCaseError::fail(format!("register: {err}")))?;
        router
            .mint_world_join_cap(&world_id, cap_digest)
            .map_err(|err| TestCaseError::fail(format!("mint: {err}")))?;

        let missing = router.update_link_carrier(&participant, &world_id, CarrierKind::Https);
        prop_assert_eq!(
            missing,
            Err(MultiNodeSessionError::LinkNotFound {
                participant_id: participant.clone(),
                world_id: world_id.clone(),
            })
        );

        router
            .attach_participant(&participant, &world_id, cap_digest, CarrierKind::Https, token)
            .map_err(|err| TestCaseError::fail(format!("attach: {err}")))?;
        router
            .update_link_carrier(&participant, &world_id, CarrierKind::IrohQuic)
            .map_err(|err| TestCaseError::fail(format!("upgrade carrier: {err}")))?;
        let link = router
            .link(&participant, &world_id)
            .ok_or_else(|| TestCaseError::fail("missing link"))?;
        prop_assert_eq!(link.carrier, CarrierKind::IrohQuic);
    }
}
