//! Property-based tests for `id_worlds::multi_node_session::router` (`#20785`).
//!
//! Exercises complementary cross-world routing invariants beyond the inline
//! capability-reuse tests: authority registration validation, per-world link
//! isolation across disconnect/resume cycles, carrier policy non-downgrade,
//! cross-world frame host impersonation & nonce replay protection, and serde
//! round-trip fidelity for router state records.

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    DeliveredCrossWorldEffect, HostAttestation, MultiNodeSessionError, MultiNodeSessionRouter,
    ParticipantWorldLink, WorldAuthorityRecord,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind, TransportError};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn arb_token() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{8,24}"
}

fn strict_quic_policy() -> AsymmetricRoutePolicy {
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

proptest! {
    /// Blank/whitespace `world_id` is rejected with `EmptyField`, and registering
    /// the same `world_id` twice is rejected with `WorldAlreadyRegistered`.
    #[test]
    fn register_world_authority_rejects_blank_and_duplicate_ids(
        seed in any::<[u8; 32]>(),
        world_id in arb_id(),
        spaces in "[ \t\r\n]{0,8}",
    ) {
        let host_key = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
            CrossHostTrustPolicy::default(),
        ));

        let blank_res = router.register_world_authority(spaces, host_key, true, https_policy());
        prop_assert_eq!(
            blank_res,
            Err(MultiNodeSessionError::Trust(
                CrossHostTrustError::EmptyField { field: "world_id" }
            ))
        );

        let Ok(()) = router.register_world_authority(&world_id, host_key, true, https_policy()) else {
            return Err(TestCaseError::fail("first register_world_authority failed"));
        };
        let dup_res = router.register_world_authority(&world_id, host_key, false, strict_quic_policy());
        prop_assert_eq!(dup_res, Err(MultiNodeSessionError::WorldAlreadyRegistered(world_id)));
    }

    /// Disconnecting and resuming one world link preserves sibling world links,
    /// monotonically increments `resume_count`, rejects mismatched resume tokens,
    /// and enforces carrier non-downgrade on `update_link_carrier`.
    #[test]
    fn sibling_world_isolation_resume_count_and_carrier_non_downgrade(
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
        resumes in 1_u64..6,
    ) {
        prop_assume!(world_a != world_b);
        prop_assume!(cap_a != cap_b);
        prop_assume!(token_a != token_b);
        prop_assume!(wrong_token != token_a && wrong_token != token_b);

        let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
            CrossHostTrustPolicy::default(),
        ));
        let Ok(()) = router.register_world_authority(&world_a, key_a, true, strict_quic_policy()) else {
            return Err(TestCaseError::fail("register world_a failed"));
        };
        let Ok(()) = router.register_world_authority(&world_b, key_b, true, https_policy()) else {
            return Err(TestCaseError::fail("register world_b failed"));
        };
        let Ok(()) = router.mint_world_join_cap(&world_a, cap_a) else {
            return Err(TestCaseError::fail("mint cap_a failed"));
        };
        let Ok(()) = router.mint_world_join_cap(&world_b, cap_b) else {
            return Err(TestCaseError::fail("mint cap_b failed"));
        };

        let Ok(link_a) = router.attach_participant(
            &participant,
            &world_a,
            cap_a,
            CarrierKind::IrohQuic,
            &token_a,
        ) else {
            return Err(TestCaseError::fail("attach world_a failed"));
        };
        let Ok(link_b) = router.attach_participant(
            &participant,
            &world_b,
            cap_b,
            CarrierKind::Https,
            &token_b,
        ) else {
            return Err(TestCaseError::fail("attach world_b failed"));
        };
        prop_assert_eq!(router.links_for_participant(&participant).len(), 2);

        // Serde round-trip check on ParticipantWorldLink and WorldAuthorityRecord.
        let Ok(link_json) = serde_json::to_string(&link_a) else {
            return Err(TestCaseError::fail("serialize ParticipantWorldLink failed"));
        };
        let Ok(link_back) = serde_json::from_str::<ParticipantWorldLink>(&link_json) else {
            return Err(TestCaseError::fail("deserialize ParticipantWorldLink failed"));
        };
        prop_assert_eq!(link_back, link_a);

        for rec in router.worlds() {
            let Ok(rec_json) = serde_json::to_string(rec) else {
                return Err(TestCaseError::fail("serialize WorldAuthorityRecord failed"));
            };
            let Ok(rec_back) = serde_json::from_str::<WorldAuthorityRecord>(&rec_json) else {
                return Err(TestCaseError::fail("deserialize WorldAuthorityRecord failed"));
            };
            prop_assert_eq!(&rec_back, rec);
        }

        // Strict QUIC link refuses downgrade to HTTPS; HTTPS link permits upgrade to QUIC.
        let downgrade = router.update_link_carrier(&participant, &world_a, CarrierKind::Https);
        prop_assert!(matches!(
            downgrade,
            Err(MultiNodeSessionError::Transport(TransportError::CarrierDowngrade { .. }))
        ), "expected variant match");
        let Ok(()) = router.update_link_carrier(&participant, &world_b, CarrierKind::IrohQuic) else {
            return Err(TestCaseError::fail("upgrade world_b to QUIC failed"));
        };
        prop_assert_eq!(
            router.link(&participant, &world_b).map(|l| l.carrier),
            Some(CarrierKind::IrohQuic)
        );

        // Repeated disconnect/resume on world_a never disconnects world_b.
        for step in 1..=resumes {
            let Ok(()) = router.disconnect_world_link(&participant, &world_a) else {
                return Err(TestCaseError::fail("disconnect world_a failed"));
            };
            prop_assert_eq!(router.link(&participant, &world_a).map(|l| l.connected), Some(false));
            prop_assert_eq!(router.link(&participant, &world_b).map(|l| l.connected), Some(true));

            // Wrong token rejected; cross-world token rejected.
            prop_assert_eq!(
                router.resume_world_link(&participant, &world_a, &wrong_token, CarrierKind::IrohQuic),
                Err(MultiNodeSessionError::InvalidResumeToken {
                    world_id: world_a.clone(),
                })
            );
            prop_assert_eq!(
                router.resume_world_link(&participant, &world_a, &token_b, CarrierKind::IrohQuic),
                Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                    presented_for: world_a.clone(),
                    minted_for: world_b.clone(),
                })
            );

            let Ok(resumed) =
                router.resume_world_link(&participant, &world_a, &token_a, CarrierKind::IrohQuic)
            else {
                return Err(TestCaseError::fail("resume world_a failed"));
            };
            prop_assert!(resumed.connected);
            prop_assert_eq!(resumed.resume_count, step);
        }
        prop_assert_eq!(link_b.resume_count, 0);
    }

    /// `dispatch_cross_world_frame` enforces host-authority key binding,
    /// `cross_world_write_allowed` policy, monotonic nonce replay protection,
    /// and append-only `delivered_effects` growth with serde round-trip fidelity.
    #[test]
    fn cross_world_frame_dispatch_enforces_authority_policy_and_nonce_monotonicity(
        seed_src in any::<[u8; 32]>(),
        seed_impostor in any::<[u8; 32]>(),
        seed_dst in any::<[u8; 32]>(),
        policy_digest in any::<[u8; 32]>(),
        src_world in arb_id(),
        dst_world in arb_id(),
        participant in arb_id(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        nonce1 in 1_u64..1_000_000,
        nonce_step in 1_u64..1_000,
        now_ms in 10_000_u64..1_000_000,
    ) {
        prop_assume!(src_world != dst_world);
        let sk_src = SigningKey::from_bytes(&seed_src);
        let sk_impostor = SigningKey::from_bytes(&seed_impostor);
        let sk_dst = SigningKey::from_bytes(&seed_dst);
        let pk_src = sk_src.verifying_key().to_bytes();
        let pk_impostor = sk_impostor.verifying_key().to_bytes();
        let pk_dst = sk_dst.verifying_key().to_bytes();
        prop_assume!(pk_src != pk_impostor);

        // pin_host lives on the policy in the current API (as in
        // multi_node_session_proptest); the store is built from the policy.
        let mut policy = CrossHostTrustPolicy::default();
        let Ok(()) = policy.pin_host(pk_src, "src-host") else {
            return Err(TestCaseError::fail("pin src failed"));
        };
        let Ok(()) = policy.pin_host(pk_impostor, "impostor-host") else {
            return Err(TestCaseError::fail("pin impostor failed"));
        };
        let mut store = CrossHostTrustStore::new(policy);
        let mut router = MultiNodeSessionRouter::new(store);
        let Ok(()) = router.register_world_authority(&src_world, pk_src, true, https_policy()) else {
            return Err(TestCaseError::fail("register src_world failed"));
        };
        let Ok(()) = router.register_world_authority(&dst_world, pk_dst, true, strict_quic_policy()) else {
            return Err(TestCaseError::fail("register dst_world failed"));
        };

        // Impostor signing an attestation claiming `src_world` is rejected with HostAuthorityMismatch.
        let Ok(fake_att) = HostAttestation::sign(
            &sk_impostor,
            &src_world,
            1,
            policy_digest,
            true,
            now_ms,
            60_000,
        ) else {
            return Err(TestCaseError::fail("sign fake_att failed"));
        };
        let Ok(fake_frame) = CrossWorldFrame::sign(
            &sk_impostor,
            fake_att,
            &dst_world,
            &participant,
            nonce1,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("sign fake_frame failed"));
        };
        prop_assert_eq!(
            router.dispatch_cross_world_frame(&fake_frame, CarrierKind::IrohQuic, now_ms),
            Err(MultiNodeSessionError::HostAuthorityMismatch {
                world_id: src_world.clone(),
            })
        );
        prop_assert!(router.delivered_effects().is_empty());

        // Authentic frame succeeds on valid carrier and appends to delivered_effects.
        let Ok(att) = HostAttestation::sign(
            &sk_src,
            &src_world,
            1,
            policy_digest,
            true,
            now_ms,
            60_000,
        ) else {
            return Err(TestCaseError::fail("sign att failed"));
        };
        let Ok(frame1) = CrossWorldFrame::sign(
            &sk_src,
            att.clone(),
            &dst_world,
            &participant,
            nonce1,
            payload.clone(),
        ) else {
            return Err(TestCaseError::fail("sign frame1 failed"));
        };
        let Ok(effect1) =
            router.dispatch_cross_world_frame(&frame1, CarrierKind::IrohQuic, now_ms)
        else {
            return Err(TestCaseError::fail("dispatch frame1 failed"));
        };
        prop_assert_eq!(router.delivered_effects().len(), 1);
        prop_assert_eq!(&router.delivered_effects()[0], &effect1);

        // Serde round-trip check on DeliveredCrossWorldEffect.
        let Ok(eff_json) = serde_json::to_string(&effect1) else {
            return Err(TestCaseError::fail("serialize DeliveredCrossWorldEffect failed"));
        };
        let Ok(eff_back) = serde_json::from_str::<DeliveredCrossWorldEffect>(&eff_json) else {
            return Err(TestCaseError::fail("deserialize DeliveredCrossWorldEffect failed"));
        };
        prop_assert_eq!(eff_back, effect1);

        // Replaying the same nonce is rejected; strictly higher nonce succeeds.
        let replay = router.dispatch_cross_world_frame(&frame1, CarrierKind::IrohQuic, now_ms);
        prop_assert!(matches!(
            replay,
            Err(MultiNodeSessionError::Trust(CrossHostTrustError::ReplayNonce { .. }))
        ), "expected variant match");

        let nonce2 = nonce1.saturating_add(nonce_step);
        let Ok(frame2) = CrossWorldFrame::sign(
            &sk_src,
            att,
            &dst_world,
            &participant,
            nonce2,
            payload,
        ) else {
            return Err(TestCaseError::fail("sign frame2 failed"));
        };
        let Ok(effect2) =
            router.dispatch_cross_world_frame(&frame2, CarrierKind::IrohQuic, now_ms)
        else {
            return Err(TestCaseError::fail("dispatch frame2 failed"));
        };
        prop_assert_eq!(effect2.nonce, nonce2);
        prop_assert_eq!(router.delivered_effects().len(), 2);
    }
}
