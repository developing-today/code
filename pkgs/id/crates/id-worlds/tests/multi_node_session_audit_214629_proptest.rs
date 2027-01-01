//! Property-based and boundary audit tests for [`id_worlds::multi_node_session`].
//!
//! Covers:
//! - [`HostAttestation`] signing, verification, TTL/expiry/clock-skew bounds,
//!   and per-`(host_key, world_id)` monotonic epoch enforcement;
//! - [`CrossWorldFrame`] atomic verification, replay nonce protection, and
//!   source/target cross-world write policy checks;
//! - [`MultiNodeSessionRouter`] per-world authority isolation, carrier
//!   non-downgrade, and sibling-world preservation across disconnect/resume;
//! - JSON round-trip and `deny_unknown_fields` enforcement for
//!   [`HostAttestation`] and [`CrossWorldFrame`];
//! - Boundary rejections for empty identifiers, zero TTL, weak/zero Ed25519
//!   keys, host authority impersonation, and unregistered target worlds.

use ed25519_dalek::SigningKey;
use id_worlds::multi_node_session::trust::{
    DEFAULT_MAX_ATTESTATION_TTL_MS, DEFAULT_MAX_CLOCK_SKEW_MS,
};
use id_worlds::multi_node_session::{
    CrossHostTrustError, CrossHostTrustPolicy, CrossHostTrustStore, CrossWorldFrame,
    HostAttestation, MultiNodeSessionError, MultiNodeSessionRouter,
};
use id_worlds::multi_transport::{AsymmetricRoutePolicy, CarrierKind, TransportError};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn https_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::Https,
        read_carrier: CarrierKind::Https,
        write_carrier: CarrierKind::Https,
    }
}

fn quic_policy() -> AsymmetricRoutePolicy {
    AsymmetricRoutePolicy {
        min_carrier: CarrierKind::IrohQuic,
        read_carrier: CarrierKind::IrohQuic,
        write_carrier: CarrierKind::IrohQuic,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_host_attestation_sign_verify_expiry_and_epoch_monotonicity(
        key_seed in any::<[u8; 32]>(),
        world_id in arb_id(),
        epoch1 in 1_u64..=100_000_u64,
        epoch_delta in 1_u64..=10_000_u64,
        policy_digest in any::<[u8; 32]>(),
        cross_write in any::<bool>(),
        issued_at_ms in 100_000_u64..=1_000_000_000_u64,
        ttl_ms in 1_u64..=DEFAULT_MAX_ATTESTATION_TTL_MS,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let host_key = signing_key.verifying_key().to_bytes();

        let att1_res = HostAttestation::sign(
            &signing_key,
            &world_id,
            epoch1,
            policy_digest,
            cross_write,
            issued_at_ms,
            ttl_ms,
        );
        prop_assert!(att1_res.is_ok());
        if let Ok(att1) = att1_res {
            prop_assert!(att1.verify_signature().is_ok());
            prop_assert_eq!(att1.expires_at_ms(), issued_at_ms.saturating_add(ttl_ms));

            // Unpinned host must fail closed before mutating store state.
            let mut store = CrossHostTrustStore::new(CrossHostTrustPolicy::default());
            prop_assert_eq!(
                store.verify_attestation(&att1, issued_at_ms),
                Err(CrossHostTrustError::UnpinnedHost)
            );
            prop_assert_eq!(store.highest_epoch(&host_key, &world_id), None);

            prop_assert!(store.policy_mut().pin_host(host_key, "host-1").is_ok());
            prop_assert!(store.policy().is_pinned(&host_key));

            // Expired at exact expires_at_ms boundary.
            let matched_1 = matches!(
                store.verify_attestation(&att1, att1.expires_at_ms()),
                Err(CrossHostTrustError::Expired { .. })
            );
            prop_assert!(matched_1);

            // Issued too far in the future beyond clock-skew tolerance.
            let too_early_now = issued_at_ms.saturating_sub(DEFAULT_MAX_CLOCK_SKEW_MS.saturating_add(1));
            if issued_at_ms > too_early_now.saturating_add(DEFAULT_MAX_CLOCK_SKEW_MS) {
                let matched_2 = matches!(
                    store.verify_attestation(&att1, too_early_now),
                    Err(CrossHostTrustError::IssuedInFuture { .. })
                );
                prop_assert!(matched_2);
            }

            // Valid at issued_at_ms advances highest_epoch.
            prop_assert!(store.verify_attestation(&att1, issued_at_ms).is_ok());
            prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch1));

            // Advancing to epoch2 succeeds; regressing back to epoch1 fails closed.
            let epoch2 = epoch1.saturating_add(epoch_delta);
            let att2_res = HostAttestation::sign(
                &signing_key,
                &world_id,
                epoch2,
                policy_digest,
                cross_write,
                issued_at_ms,
                ttl_ms,
            );
            prop_assert!(att2_res.is_ok());
            if let Ok(att2) = att2_res {
                prop_assert!(store.verify_attestation(&att2, issued_at_ms).is_ok());
                prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch2));
                let matched_3 = matches!(
                    store.verify_attestation(&att1, issued_at_ms),
                    Err(CrossHostTrustError::EpochRegression {
                        observed,
                        min_expected,
                        ..
                    }) if observed == epoch1 && min_expected == epoch2
                );
                prop_assert!(matched_3);
                prop_assert_eq!(store.highest_epoch(&host_key, &world_id), Some(epoch2));
            }
        }
    }

    #[test]
    fn prop_cross_world_frame_atomic_verification_and_replay_protection(
        key_seed in any::<[u8; 32]>(),
        suffix_a in "[a-z0-9]{1,10}",
        suffix_b in "[a-z0-9]{1,10}",
        participant in arb_id(),
        nonce1 in 1_u64..=100_000_u64,
        nonce_delta in 1_u64..=10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let world_a = format!("world-a-{suffix_a}");
        let world_b = format!("world-b-{suffix_b}");
        let signing_key = SigningKey::from_bytes(&key_seed);
        let host_key = signing_key.verifying_key().to_bytes();

        let mut policy = CrossHostTrustPolicy::default();
        prop_assert!(policy.pin_host(host_key, "host-a").is_ok());
        let mut store = CrossHostTrustStore::new(policy);

        let att_res = HostAttestation::sign(
            &signing_key,
            &world_a,
            1,
            [9_u8; 32],
            true,
            10_000,
            60_000,
        );
        prop_assert!(att_res.is_ok());
        if let Ok(att) = att_res {
            // Same-world target must fail closed without mutating nonces.
            let same_frame = CrossWorldFrame::sign(
                &signing_key,
                att.clone(),
                &world_a,
                &participant,
                nonce1,
                payload.clone(),
            );
            prop_assert!(same_frame.is_ok());
            if let Ok(sf) = same_frame {
                let matched_4 = matches!(
                    store.verify_cross_world_frame(&sf, true, CarrierKind::Https, &https_policy(), 10_000),
                    Err(CrossHostTrustError::SameWorldCrossFrame { .. })
                );
                prop_assert!(matched_4);
            }

            let frame1_res = CrossWorldFrame::sign(
                &signing_key,
                att.clone(),
                &world_b,
                &participant,
                nonce1,
                payload.clone(),
            );
            prop_assert!(frame1_res.is_ok());
            if let Ok(frame1) = frame1_res {
                // Target disallowing cross-world writes fails atomically (no nonce/epoch mutation).
                let matched_5 = matches!(
                    store.verify_cross_world_frame(&frame1, false, CarrierKind::Https, &https_policy(), 10_000),
                    Err(CrossHostTrustError::CrossWorldWriteForbidden { .. })
                );
                prop_assert!(matched_5);
                prop_assert_eq!(store.last_nonce(&host_key, &world_a, &world_b), None);

                // Admitted once when target allows writes.
                prop_assert!(
                    store
                        .verify_cross_world_frame(&frame1, true, CarrierKind::Https, &https_policy(), 10_000)
                        .is_ok()
                );
                prop_assert_eq!(store.last_nonce(&host_key, &world_a, &world_b), Some(nonce1));

                // Replaying nonce1 must fail closed.
                prop_assert_eq!(
                    store.verify_cross_world_frame(&frame1, true, CarrierKind::Https, &https_policy(), 10_000),
                    Err(CrossHostTrustError::ReplayNonce {
                        nonce: nonce1,
                        last_seen: nonce1,
                    })
                );

                // Strictly greater nonce2 succeeds and advances last_nonce.
                let nonce2 = nonce1.saturating_add(nonce_delta);
                let frame2_res = CrossWorldFrame::sign(
                    &signing_key,
                    att,
                    &world_b,
                    &participant,
                    nonce2,
                    payload,
                );
                prop_assert!(frame2_res.is_ok());
                if let Ok(frame2) = frame2_res {
                    prop_assert!(
                        store
                            .verify_cross_world_frame(&frame2, true, CarrierKind::Https, &https_policy(), 10_000)
                            .is_ok()
                    );
                    prop_assert_eq!(store.last_nonce(&host_key, &world_a, &world_b), Some(nonce2));
                }
            }
        }
    }

    #[test]
    fn prop_router_world_isolation_and_carrier_non_downgrade(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        cap_a in any::<[u8; 32]>(),
        cap_b in any::<[u8; 32]>(),
        suffix_a in "[a-z0-9]{1,10}",
        suffix_b in "[a-z0-9]{1,10}",
        participant in arb_id(),
        tok_suffix_a in "[a-z0-9]{6,14}",
        tok_suffix_b in "[a-z0-9]{6,14}",
    ) {
        prop_assume!(cap_a != cap_b);
        let world_a = format!("wa-{suffix_a}");
        let world_b = format!("wb-{suffix_b}");
        let tok_a = format!("tok-a-{tok_suffix_a}");
        let tok_b = format!("tok-b-{tok_suffix_b}");

        let key_a = SigningKey::from_bytes(&seed_a).verifying_key().to_bytes();
        let key_b = SigningKey::from_bytes(&seed_b).verifying_key().to_bytes();

        let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(
            CrossHostTrustPolicy::default(),
        ));
        prop_assert!(router.register_world_authority(&world_a, key_a, true, quic_policy()).is_ok());
        prop_assert!(router.register_world_authority(&world_b, key_b, true, https_policy()).is_ok());
        prop_assert!(router.mint_world_join_cap(&world_a, cap_a).is_ok());
        prop_assert!(router.mint_world_join_cap(&world_b, cap_b).is_ok());

        prop_assert!(
            router
                .attach_participant(&participant, &world_a, cap_a, CarrierKind::IrohQuic, &tok_a)
                .is_ok()
        );
        prop_assert!(
            router
                .attach_participant(&participant, &world_b, cap_b, CarrierKind::Https, &tok_b)
                .is_ok()
        );

        // Downgrading world_a from IrohQuic to Https must fail closed.
        let matched_6 = matches!(
            router.update_link_carrier(&participant, &world_a, CarrierKind::Https),
            Err(MultiNodeSessionError::Transport(TransportError::CarrierDowngrade { .. }))
        );
        prop_assert!(matched_6);

        // Disconnecting world_a leaves world_b connected.
        prop_assert!(router.disconnect_world_link(&participant, &world_a).is_ok());
        if let Some(la) = router.link(&participant, &world_a) {
            prop_assert!(!la.connected);
        } else {
            prop_assert!(false, "expected link for world_a");
        }
        if let Some(lb) = router.link(&participant, &world_b) {
            prop_assert!(lb.connected);
        } else {
            prop_assert!(false, "expected link for world_b");
        }

        // Cross-world resume token reuse must fail closed.
        prop_assert_eq!(
            router.resume_world_link(&participant, &world_a, &tok_b, CarrierKind::IrohQuic),
            Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
                presented_for: world_a.clone(),
                minted_for: world_b,
            })
        );

        // Own resume token reconnects world_a and increments resume_count.
        let resumed = router.resume_world_link(&participant, &world_a, &tok_a, CarrierKind::IrohQuic);
        prop_assert!(resumed.is_ok());
        if let Ok(link) = resumed {
            prop_assert!(link.connected);
            prop_assert_eq!(link.resume_count, 1);
        }
    }

    #[test]
    fn prop_attestation_and_frame_json_roundtrip_and_unknown_field_rejection(
        key_seed in any::<[u8; 32]>(),
        world_a in arb_id(),
        world_b in arb_id(),
        participant in arb_id(),
        epoch in any::<u64>(),
        nonce in 1_u64..=100_000_u64,
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let att_res = HostAttestation::sign(
            &signing_key,
            &world_a,
            epoch,
            [3_u8; 32],
            true,
            5_000,
            60_000,
        );
        prop_assert!(att_res.is_ok());
        if let Ok(att) = att_res {
            let att_json = serde_json::to_string(&att);
            prop_assert!(att_json.is_ok());
            if let Ok(json_str) = att_json {
                let decoded = serde_json::from_str::<HostAttestation>(&json_str);
                prop_assert!(decoded.is_ok());
                if let Ok(parsed) = decoded {
                    prop_assert_eq!(parsed, att.clone());
                }
                let extra = format!("{},\"unexpected\":true}}", json_str.trim_end_matches('}'));
                prop_assert!(serde_json::from_str::<HostAttestation>(&extra).is_err());
            }

            let frame_res = CrossWorldFrame::sign(
                &signing_key,
                att,
                &world_b,
                &participant,
                nonce,
                payload,
            );
            prop_assert!(frame_res.is_ok());
            if let Ok(frame) = frame_res {
                let frame_json = serde_json::to_string(&frame);
                prop_assert!(frame_json.is_ok());
                if let Ok(json_str) = frame_json {
                    let decoded = serde_json::from_str::<CrossWorldFrame>(&json_str);
                    prop_assert!(decoded.is_ok());
                    if let Ok(parsed) = decoded {
                        prop_assert_eq!(parsed, frame);
                    }
                    let extra = format!("{},\"unexpected\":1}}", json_str.trim_end_matches('}'));
                    prop_assert!(serde_json::from_str::<CrossWorldFrame>(&extra).is_err());
                }
            }
        }
    }
}

#[test]
fn trust_store_rejects_empty_fields_zero_ttl_and_zero_key() {
    let signing_key = SigningKey::from_bytes(&[11_u8; 32]);

    assert_eq!(
        HostAttestation::sign(&signing_key, "   ", 1, [0_u8; 32], true, 1_000, 60_000),
        Err(CrossHostTrustError::EmptyField { field: "world_id" })
    );
    assert!(matches!(
        HostAttestation::sign(&signing_key, "world-a", 1, [0_u8; 32], true, 1_000, 0),
        Err(CrossHostTrustError::InvalidTtl { ttl_ms: 0, .. })
    ));

    let mut policy = CrossHostTrustPolicy::default();
    assert!(matches!(
        policy.pin_host([0_u8; 32], "zero-key"),
        Err(CrossHostTrustError::InvalidPublicKey(_))
    ));

    let valid_att =
        HostAttestation::sign(&signing_key, "world-a", 1, [1_u8; 32], true, 1_000, 60_000);
    assert!(valid_att.is_ok());
    if let Ok(att) = valid_att {
        assert_eq!(
            CrossWorldFrame::sign(&signing_key, att.clone(), "  ", "p1", 1, vec![1]),
            Err(CrossHostTrustError::EmptyField {
                field: "target_world_id"
            })
        );
        assert_eq!(
            CrossWorldFrame::sign(&signing_key, att, "world-b", "\t", 1, vec![1]),
            Err(CrossHostTrustError::EmptyField {
                field: "source_participant_id"
            })
        );
    }
}

#[test]
fn router_dispatch_rejects_host_authority_impersonation_and_unregistered_target() {
    let key_a_signer = SigningKey::from_bytes(&[21_u8; 32]);
    let key_b_signer = SigningKey::from_bytes(&[22_u8; 32]);
    let key_a = key_a_signer.verifying_key().to_bytes();
    let key_b = key_b_signer.verifying_key().to_bytes();

    let mut policy = CrossHostTrustPolicy::default();
    assert!(policy.pin_host(key_a, "host-a").is_ok());
    assert!(policy.pin_host(key_b, "host-b").is_ok());

    let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy));
    assert!(
        router
            .register_world_authority("world-a", key_a, true, https_policy())
            .is_ok()
    );
    assert!(
        router
            .register_world_authority("world-b", key_b, true, https_policy())
            .is_ok()
    );

    // Host B signs an attestation claiming authority over world-a (registered to Host A).
    let spoofed_att = HostAttestation::sign(
        &key_b_signer,
        "world-a",
        1,
        [5_u8; 32],
        true,
        10_000,
        60_000,
    );
    assert!(spoofed_att.is_ok());
    if let Ok(att) = spoofed_att {
        let spoofed_frame =
            CrossWorldFrame::sign(&key_b_signer, att, "world-b", "alice", 1, vec![42]);
        assert!(spoofed_frame.is_ok());
        if let Ok(frame) = spoofed_frame {
            assert_eq!(
                router.dispatch_cross_world_frame(&frame, CarrierKind::Https, 10_000),
                Err(MultiNodeSessionError::HostAuthorityMismatch {
                    world_id: "world-a".to_owned(),
                })
            );
            assert!(router.delivered_effects().is_empty());
        }
    }

    // Valid source host A targeting an unregistered world fails closed with WorldNotFound.
    let legit_att = HostAttestation::sign(
        &key_a_signer,
        "world-a",
        1,
        [5_u8; 32],
        true,
        10_000,
        60_000,
    );
    assert!(legit_att.is_ok());
    if let Ok(att) = legit_att {
        let unknown_target_frame =
            CrossWorldFrame::sign(&key_a_signer, att, "world-missing", "alice", 1, vec![7]);
        assert!(unknown_target_frame.is_ok());
        if let Ok(frame) = unknown_target_frame {
            assert_eq!(
                router.dispatch_cross_world_frame(&frame, CarrierKind::Https, 10_000),
                Err(MultiNodeSessionError::WorldNotFound(
                    "world-missing".to_owned()
                ))
            );
            assert!(router.delivered_effects().is_empty());
        }
    }
}
