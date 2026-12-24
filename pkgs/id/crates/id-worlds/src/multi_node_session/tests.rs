#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;

use crate::multi_transport::{AsymmetricRoutePolicy, CarrierKind, TransportError};

use super::*;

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

#[test]
fn two_host_attestation_and_cross_world_frame_verify_and_refuse_forgeries_and_replays() {
    let host_a = SigningKey::from_bytes(&[1u8; 32]);
    let host_b = SigningKey::from_bytes(&[2u8; 32]);
    let rogue_host = SigningKey::from_bytes(&[99u8; 32]);

    let mut policy = CrossHostTrustPolicy::default();
    policy
        .pin_host(host_a.verifying_key().to_bytes(), "host-a")
        .unwrap();
    policy
        .pin_host(host_b.verifying_key().to_bytes(), "host-b")
        .unwrap();

    let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy));
    router
        .register_world_authority(
            "world-a",
            host_a.verifying_key().to_bytes(),
            true,
            strict_quic_policy(),
        )
        .unwrap();
    router
        .register_world_authority(
            "world-b",
            host_b.verifying_key().to_bytes(),
            true,
            https_policy(),
        )
        .unwrap();

    let att_a = HostAttestation::sign(
        &host_a,
        "world-a",
        1,
        *blake3::hash(b"policy-a").as_bytes(),
        true,
        10_000,
        60_000,
    )
    .unwrap();

    // Valid cross-world frame from world-a -> world-b succeeds.
    let frame1 = CrossWorldFrame::sign(
        &host_a,
        att_a.clone(),
        "world-b",
        "alice",
        1,
        b"award-trophy:chess".to_vec(),
    )
    .unwrap();
    let delivered = router
        .dispatch_cross_world_frame(&frame1, CarrierKind::IrohQuic, 12_000)
        .unwrap();
    assert_eq!(delivered.source_world_id, "world-a");
    assert_eq!(delivered.target_world_id, "world-b");
    assert_eq!(delivered.nonce, 1);

    // Replay of nonce 1 is refused fail-closed.
    assert!(matches!(
        router.dispatch_cross_world_frame(&frame1, CarrierKind::IrohQuic, 12_500),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::ReplayNonce {
                nonce: 1,
                last_seen: 1
            }
        ))
    ));

    // Carrier downgrade (plaintext Telnet) is refused fail-closed.
    let frame2 = CrossWorldFrame::sign(
        &host_a,
        att_a,
        "world-b",
        "alice",
        2,
        b"downgraded".to_vec(),
    )
    .unwrap();
    assert!(matches!(
        router.dispatch_cross_world_frame(&frame2, CarrierKind::Telnet, 12_600),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::RoutePolicyViolation(TransportError::CarrierDowngrade { .. })
        ))
    ));

    // Forged frame signature is refused.
    let mut forged = frame2.clone();
    forged.frame_signature[0] ^= 0xff;
    assert!(matches!(
        router.dispatch_cross_world_frame(&forged, CarrierKind::IrohQuic, 12_700),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::InvalidSignature
        ))
    ));

    // Expired attestation is refused.
    assert!(matches!(
        router.dispatch_cross_world_frame(&frame2, CarrierKind::IrohQuic, 80_000),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::Expired { .. }
        ))
    ));

    // Unpinned rogue host attestation is refused.
    let rogue_att = HostAttestation::sign(
        &rogue_host,
        "world-rogue",
        1,
        [0u8; 32],
        true,
        10_000,
        60_000,
    )
    .unwrap();
    let rogue_frame =
        CrossWorldFrame::sign(&rogue_host, rogue_att, "world-b", "mallory", 1, vec![]).unwrap();
    assert!(matches!(
        router.dispatch_cross_world_frame(&rogue_frame, CarrierKind::IrohQuic, 12_800),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::UnpinnedHost
        ))
    ));

    // Epoch regression on host_a/world-a is refused once epoch 5 is seen.
    let att_a_epoch5 = HostAttestation::sign(
        &host_a,
        "world-a",
        5,
        *blake3::hash(b"policy-a").as_bytes(),
        true,
        13_000,
        60_000,
    )
    .unwrap();
    let frame_e5 =
        CrossWorldFrame::sign(&host_a, att_a_epoch5, "world-b", "alice", 2, vec![1]).unwrap();
    router
        .dispatch_cross_world_frame(&frame_e5, CarrierKind::IrohQuic, 14_000)
        .unwrap();

    let att_a_regressed = HostAttestation::sign(
        &host_a,
        "world-a",
        4,
        *blake3::hash(b"policy-a").as_bytes(),
        true,
        14_100,
        60_000,
    )
    .unwrap();
    let frame_regressed =
        CrossWorldFrame::sign(&host_a, att_a_regressed, "world-b", "alice", 3, vec![2]).unwrap();
    assert!(matches!(
        router.dispatch_cross_world_frame(&frame_regressed, CarrierKind::IrohQuic, 14_200),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::EpochRegression {
                observed: 4,
                min_expected: 5,
                ..
            }
        ))
    ));
}

#[test]
fn three_host_session_enforces_per_world_caps_cross_write_gate_and_drop_resume_isolation() {
    let host_a = SigningKey::from_bytes(&[10u8; 32]);
    let host_b = SigningKey::from_bytes(&[20u8; 32]);
    let host_c = SigningKey::from_bytes(&[30u8; 32]);

    let mut policy = CrossHostTrustPolicy::default();
    policy
        .pin_host(host_a.verifying_key().to_bytes(), "host-a")
        .unwrap();
    policy
        .pin_host(host_b.verifying_key().to_bytes(), "host-b")
        .unwrap();
    policy
        .pin_host(host_c.verifying_key().to_bytes(), "host-c")
        .unwrap();

    let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy));
    router
        .register_world_authority(
            "world-a",
            host_a.verifying_key().to_bytes(),
            true,
            strict_quic_policy(),
        )
        .unwrap();
    router
        .register_world_authority(
            "world-b",
            host_b.verifying_key().to_bytes(),
            false, // Cross-world writes forbidden!
            https_policy(),
        )
        .unwrap();
    router
        .register_world_authority(
            "world-c",
            host_c.verifying_key().to_bytes(),
            true,
            https_policy(),
        )
        .unwrap();

    let cap_a = *blake3::hash(b"cap-world-a").as_bytes();
    let cap_b = *blake3::hash(b"cap-world-b").as_bytes();
    let cap_c = *blake3::hash(b"cap-world-c").as_bytes();
    router.mint_world_join_cap("world-a", cap_a).unwrap();
    router.mint_world_join_cap("world-b", cap_b).unwrap();
    router.mint_world_join_cap("world-c", cap_c).unwrap();

    // Presenting World A's join capability to World B fails closed.
    assert!(matches!(
        router.attach_participant("alice", "world-b", cap_a, CarrierKind::Https, "res-b"),
        Err(MultiNodeSessionError::CrossWorldCapabilityReuse {
            presented_for,
            minted_for,
        }) if presented_for == "world-b" && minted_for == "world-a"
    ));

    // Attach Alice independently to all 3 worlds across 3 hosts.
    router
        .attach_participant("alice", "world-a", cap_a, CarrierKind::IrohQuic, "res-a")
        .unwrap();
    router
        .attach_participant("alice", "world-b", cap_b, CarrierKind::Https, "res-b")
        .unwrap();
    router
        .attach_participant("alice", "world-c", cap_c, CarrierKind::IrohQuic, "res-c")
        .unwrap();

    // Carrier downgrade on world-a link is refused.
    assert!(matches!(
        router.update_link_carrier("alice", "world-a", CarrierKind::Https),
        Err(MultiNodeSessionError::Transport(
            TransportError::CarrierDowngrade { .. }
        ))
    ));

    // Drop World A: World B and World C remain connected and unaffected!
    router.disconnect_world_link("alice", "world-a").unwrap();
    assert!(!router.link("alice", "world-a").unwrap().connected);
    assert!(router.link("alice", "world-b").unwrap().connected);
    assert!(router.link("alice", "world-c").unwrap().connected);

    // Trying to resume World A with World B's F12.11 resume token fails closed.
    assert!(matches!(
        router.resume_world_link("alice", "world-a", "res-b", CarrierKind::IrohQuic),
        Err(MultiNodeSessionError::CrossWorldCapabilityReuse { .. })
    ));

    // Resuming World A with its own F12.11 token restores connectivity cleanly.
    let resumed = router
        .resume_world_link("alice", "world-a", "res-a", CarrierKind::IrohQuic)
        .unwrap();
    assert!(resumed.connected);
    assert_eq!(resumed.resume_count, 1);
    assert!(router.link("alice", "world-b").unwrap().connected);
    assert!(router.link("alice", "world-c").unwrap().connected);

    // Cross-world write into World B (cross_world_write_allowed=false) is refused.
    let att_a =
        HostAttestation::sign(&host_a, "world-a", 1, [1u8; 32], true, 1000, 60_000).unwrap();
    let blocked_frame =
        CrossWorldFrame::sign(&host_a, att_a, "world-b", "alice", 1, b"mutate".to_vec()).unwrap();
    assert!(matches!(
        router.dispatch_cross_world_frame(&blocked_frame, CarrierKind::IrohQuic, 2000),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::CrossWorldWriteForbidden { world_id }
        )) if world_id == "world-b"
    ));
}

#[test]
fn router_rejects_weak_authority_registration_impersonation_and_source_policy_bypass() {
    let host_a = SigningKey::from_bytes(&[41u8; 32]);
    let host_b = SigningKey::from_bytes(&[42u8; 32]);
    let host_c = SigningKey::from_bytes(&[43u8; 32]);

    let mut policy = CrossHostTrustPolicy::default();
    policy
        .pin_host(host_a.verifying_key().to_bytes(), "host-a")
        .unwrap();
    policy
        .pin_host(host_b.verifying_key().to_bytes(), "host-b")
        .unwrap();
    policy
        .pin_host(host_c.verifying_key().to_bytes(), "host-c")
        .unwrap();

    let mut router = MultiNodeSessionRouter::new(CrossHostTrustStore::new(policy));

    // Empty world_id and weak all-zero Ed25519 host key are refused fail-closed.
    assert!(matches!(
        router.register_world_authority(
            "",
            host_a.verifying_key().to_bytes(),
            true,
            https_policy()
        ),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::EmptyField { field: "world_id" }
        ))
    ));
    assert!(matches!(
        router.register_world_authority("world-weak", [0u8; 32], true, https_policy()),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::InvalidPublicKey(_)
        ))
    ));

    // Register world-a under host_a with cross_world_write_allowed = false.
    router
        .register_world_authority(
            "world-a",
            host_a.verifying_key().to_bytes(),
            false,
            https_policy(),
        )
        .unwrap();
    router
        .register_world_authority(
            "world-b",
            host_b.verifying_key().to_bytes(),
            true,
            https_policy(),
        )
        .unwrap();

    // Pinned host_c forging an attestation claiming world-a (owned by host_a) is refused!
    let spoofed_att =
        HostAttestation::sign(&host_c, "world-a", 1, [7u8; 32], true, 10_000, 60_000).unwrap();
    let spoofed_frame = CrossWorldFrame::sign(
        &host_c,
        spoofed_att,
        "world-b",
        "mallory",
        1,
        b"impersonation".to_vec(),
    )
    .unwrap();
    assert!(matches!(
        router.dispatch_cross_world_frame(&spoofed_frame, CarrierKind::Https, 12_000),
        Err(MultiNodeSessionError::HostAuthorityMismatch { world_id }) if world_id == "world-a"
    ));

    // Authoritative host_a claiming cross_world_write_allowed=true in attestation is STILL refused
    // when registered world-a forbids cross-world writes.
    let overclaim_att =
        HostAttestation::sign(&host_a, "world-a", 1, [8u8; 32], true, 10_000, 60_000).unwrap();
    let overclaim_frame = CrossWorldFrame::sign(
        &host_a,
        overclaim_att,
        "world-b",
        "alice",
        1,
        b"bypass-attempt".to_vec(),
    )
    .unwrap();
    assert!(matches!(
        router.dispatch_cross_world_frame(&overclaim_frame, CarrierKind::Https, 12_000),
        Err(MultiNodeSessionError::Trust(
            CrossHostTrustError::CrossWorldWriteForbidden { world_id }
        )) if world_id == "world-a"
    ));
}

#[test]
fn trust_store_enforces_skew_ttl_same_world_nonce_zero_source_flag_and_atomic_epoch() {
    let host_a = SigningKey::from_bytes(&[51u8; 32]);
    let host_a_key = host_a.verifying_key().to_bytes();
    let mut policy = CrossHostTrustPolicy {
        max_ttl_ms: 60_000,
        max_clock_skew_ms: 5_000,
        min_carrier: CarrierKind::Https,
        ..CrossHostTrustPolicy::default()
    };
    policy.pin_host(host_a_key, "host-a").unwrap();
    let mut store = CrossHostTrustStore::new(policy);

    // Exact forward clock-skew boundary: now + max_skew OK; now + max_skew + 1 -> IssuedInFuture!
    let now = 20_000u64;
    let boundary_ok =
        HostAttestation::sign(&host_a, "world-a", 1, [1u8; 32], true, now + 5_000, 30_000).unwrap();
    assert!(store.verify_attestation(&boundary_ok, now).is_ok());
    assert_eq!(store.highest_epoch(&host_a_key, "world-a"), Some(1));

    let too_future =
        HostAttestation::sign(&host_a, "world-a", 2, [1u8; 32], true, now + 5_001, 30_000).unwrap();
    assert!(matches!(
        store.verify_attestation(&too_future, now),
        Err(CrossHostTrustError::IssuedInFuture {
            issued_at_ms: 25_001,
            now_ms: 20_000,
            max_skew_ms: 5_000,
        })
    ));
    assert_eq!(store.highest_epoch(&host_a_key, "world-a"), Some(1));

    // ttl_ms > max_ttl_ms -> InvalidTtl.
    let over_ttl =
        HostAttestation::sign(&host_a, "world-a", 2, [1u8; 32], true, now, 60_001).unwrap();
    assert_eq!(
        store.verify_attestation(&over_ttl, now),
        Err(CrossHostTrustError::InvalidTtl {
            ttl_ms: 60_001,
            max_ttl_ms: 60_000,
        })
    );

    // SameWorldCrossFrame refused.
    let att_e2 =
        HostAttestation::sign(&host_a, "world-a", 2, [2u8; 32], true, now, 30_000).unwrap();
    let same_world =
        CrossWorldFrame::sign(&host_a, att_e2.clone(), "world-a", "alice", 1, vec![1]).unwrap();
    assert_eq!(
        store.verify_cross_world_frame(&same_world, true, CarrierKind::Https, &https_policy(), now),
        Err(CrossHostTrustError::SameWorldCrossFrame {
            world_id: "world-a".to_owned()
        })
    );

    // nonce == 0 refused AND highest_epochs stays unchanged at 1 (atomic!).
    let zero_nonce =
        CrossWorldFrame::sign(&host_a, att_e2.clone(), "world-b", "alice", 0, vec![1]).unwrap();
    assert_eq!(
        store.verify_cross_world_frame(&zero_nonce, true, CarrierKind::Https, &https_policy(), now),
        Err(CrossHostTrustError::ReplayNonce {
            nonce: 0,
            last_seen: 0
        })
    );
    assert_eq!(store.highest_epoch(&host_a_key, "world-a"), Some(1));

    // target cross_world_write_allowed == false refused AND highest_epochs stays at 1!
    let target_blocked =
        CrossWorldFrame::sign(&host_a, att_e2, "world-b", "alice", 1, vec![1]).unwrap();
    assert_eq!(
        store.verify_cross_world_frame(
            &target_blocked,
            false,
            CarrierKind::Https,
            &https_policy(),
            now
        ),
        Err(CrossHostTrustError::CrossWorldWriteForbidden {
            world_id: "world-b".to_owned()
        })
    );
    assert_eq!(store.highest_epoch(&host_a_key, "world-a"), Some(1));

    // source_attestation.cross_world_write_allowed == false refused AND highest_epochs stays at 1!
    let att_no_write =
        HostAttestation::sign(&host_a, "world-a", 3, [3u8; 32], false, now, 30_000).unwrap();
    let src_blocked =
        CrossWorldFrame::sign(&host_a, att_no_write, "world-b", "alice", 1, vec![1]).unwrap();
    assert_eq!(
        store.verify_cross_world_frame(
            &src_blocked,
            true,
            CarrierKind::Https,
            &https_policy(),
            now
        ),
        Err(CrossHostTrustError::CrossWorldWriteForbidden {
            world_id: "world-a".to_owned()
        })
    );
    assert_eq!(store.highest_epoch(&host_a_key, "world-a"), Some(1));
}
