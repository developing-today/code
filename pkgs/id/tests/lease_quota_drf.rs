//! Cross-crate black-box integration suite for `IDEA-0542` (Jini distributed
//! leasing + local-first non-expiring ownership policy) and `IDEA-0639`
//! (six-vector attenuatable `QuotaCapToken` + exact `DrfScheduler`).
//!
//! Exercises all 9 end-to-end scenarios combining `id_core::jini_lease`,
//! `id_caps::lease_policy`, and `id_caps::quota_cap`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::lease_policy::{
    LeaseCheckContext, LeasePolicyError, LeasePolicyTable, OwnershipScope,
};
use id_caps::quota_cap::{
    DrfScheduler, ExactShare, MAX_QUOTA_CHAIN_DEPTH, QuotaCapError, QuotaCapToken, ReclaimReason,
    ResourceDimension, ResourceVector, verify_chain,
};
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};
use id_core::jini_lease::{
    LeaseDomain, LeaseFence, LeaseId, LeaseMap, LeaseNegotiationPolicy, LeaseRenewalDelegate,
    LeaseRequest, LeaseToken, RenewBatchRequest, RenewEntryRequest, RenewOutcome, RenewalAuthority,
    negotiate_lease, scope_digest_for,
};
use proptest::prelude::*;

/// All 8 canonical compressed Ed25519 small-order torsion keys (`E[8]`).
const EIGHT_TORSION_KEYS: [[u8; 32]; 8] = [
    [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x05,
    ],
    [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00,
    ],
    [
        0xc7, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0x7a,
    ],
    [
        0xec, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0x7f,
    ],
    [
        0xc7, 0x17, 0x6a, 0x70, 0x3d, 0x4d, 0xd8, 0x4f, 0xba, 0x3c, 0x0b, 0x76, 0x0d, 0x10, 0x67,
        0x0f, 0x2a, 0x20, 0x53, 0xfa, 0x2c, 0x39, 0xcc, 0xc6, 0x4e, 0xc7, 0xfd, 0x77, 0x92, 0xac,
        0x03, 0xfa,
    ],
    [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x80,
    ],
    [
        0x26, 0xe8, 0x95, 0x8f, 0xc2, 0xb2, 0x27, 0xb0, 0x45, 0xc3, 0xf4, 0x89, 0xf2, 0xef, 0x98,
        0xf0, 0xd5, 0xdf, 0xac, 0x05, 0xd3, 0xc6, 0x33, 0x39, 0xb1, 0x38, 0x02, 0x88, 0x6d, 0x53,
        0xfc, 0x85,
    ],
];

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

const fn vec6(
    compute_fuel: u64,
    memory_bytes: u64,
    storage_bytes: u64,
    ingress_bandwidth_bps: u64,
    egress_bandwidth_bps: u64,
    concurrent_slots: u64,
) -> ResourceVector {
    ResourceVector {
        compute_fuel,
        memory_bytes,
        storage_bytes,
        ingress_bandwidth_bps,
        egress_bandwidth_bps,
        concurrent_slots,
    }
}

fn issue_policy_lease(
    table: &LeasePolicyTable,
    scope: OwnershipScope,
    grantor: &SigningKey,
    holder_pk: [u8; 32],
    requested_ttl_ms: Option<u64>,
    nonce: u64,
    delegate_pk: Option<[u8; 32]>,
    fence: &mut LeaseFence,
) -> LeaseToken {
    let terms = table
        .negotiate_for_scope(scope, requested_ttl_ms, true)
        .unwrap();
    let grantor_pk = grantor.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&grantor_pk, terms.domain, "hub-alpha", nonce);
    let req = LeaseRequest {
        lease_id,
        domain: terms.domain,
        resource_id: "hub-alpha".to_owned(),
        scope_id: format!("tenant/{nonce}"),
        scope_digest: scope_digest_for(
            terms.domain,
            "hub-alpha",
            &format!("tenant/{nonce}"),
            b"v1",
        ),
        holder_pk,
        requested_ttl_ms: terms.granted_ttl_ms,
        renewable: terms.renewable,
        renewer_delegate_pk: delegate_pk,
    };
    let grant = negotiate_lease(
        &req,
        grantor_pk,
        fence,
        LeaseNegotiationPolicy {
            max_ttl_ms: terms.max_renew_ttl_ms.max(terms.granted_ttl_ms),
            max_renew_ttl_ms: terms.max_renew_ttl_ms,
            allow_renewal: terms.renewable,
            allow_delegated_renewal: true,
            rtt_safety_margin_ms: 0,
        },
    )
    .unwrap();
    LeaseToken::sign(grant, grantor).unwrap()
}

// ---------------------------------------------------------------------------
// Scenario 1: End-to-End Happy Path
// ---------------------------------------------------------------------------

#[test]
fn scenario_1_end_to_end_happy_path() {
    let table = LeasePolicyTable::default_policy();
    let grantor = key(1);
    let root_issuer = key(2);
    let org = key(3);
    let team = key(4);
    let worker = key(5);
    let tenant_b = key(6);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let root_pk = root_issuer.verifying_key().to_bytes();

    let mut fence_a = LeaseFence::new(0);
    let mut fence_b = LeaseFence::new(0);
    let lease_a = issue_policy_lease(
        &table,
        OwnershipScope::DelegatedCapability,
        &grantor,
        org.verifying_key().to_bytes(),
        Some(120_000),
        1,
        None,
        &mut fence_a,
    );
    let lease_b = issue_policy_lease(
        &table,
        OwnershipScope::DelegatedCapability,
        &grantor,
        tenant_b.verifying_key().to_bytes(),
        Some(120_000),
        2,
        None,
        &mut fence_b,
    );

    // 3-hop monotonic attenuation: root -> team -> worker.
    let pool = vec6(100, 100, 100, 100, 100, 20);
    let root_a = QuotaCapToken::issue_root(
        "root-a",
        "org-a",
        vec6(80, 80, 80, 80, 80, 16),
        &lease_a,
        &grantor_pk,
        120_000,
        &root_issuer,
        org.verifying_key().to_bytes(),
    )
    .unwrap();
    let team_a = root_a
        .attenuate(
            "team-a",
            "org-a/team1",
            vec6(60, 60, 60, 60, 60, 12),
            90_000,
            &org,
            team.verifying_key().to_bytes(),
        )
        .unwrap();
    let worker_a = team_a
        .attenuate(
            "worker-a",
            "org-a/team1:w1",
            vec6(40, 40, 40, 40, 40, 8),
            60_000,
            &team,
            worker.verifying_key().to_bytes(),
        )
        .unwrap();

    // Canonical CBOR wire round-trip on every hop + lease token.
    let lease_a_rt = LeaseToken::decode_and_verify(&lease_a.to_canonical_cbor().unwrap()).unwrap();
    let chain_a: Vec<QuotaCapToken> = [root_a, team_a, worker_a]
        .iter()
        .map(|tok| {
            QuotaCapToken::decode_canonical_cbor(&tok.encode_canonical_cbor().unwrap()).unwrap()
        })
        .collect();

    let root_b = QuotaCapToken::issue_root(
        "root-b",
        "org-b",
        vec6(80, 80, 80, 80, 80, 16),
        &lease_b,
        &grantor_pk,
        120_000,
        &root_issuer,
        tenant_b.verifying_key().to_bytes(),
    )
    .unwrap();

    let mut sched = DrfScheduler::new(pool).unwrap();
    sched
        .register_tenant(
            "worker-a",
            &chain_a,
            &root_pk,
            &lease_a_rt,
            &grantor_pk,
            lease_a_rt.anchor_local(10_000).unwrap(),
            fence_a,
            vec6(10, 5, 5, 5, 5, 1),
            10_000,
        )
        .unwrap();
    sched
        .register_tenant(
            "tenant-b",
            &[root_b],
            &root_pk,
            &lease_b,
            &grantor_pk,
            lease_b.anchor_local(10_000).unwrap(),
            fence_b,
            vec6(5, 15, 5, 5, 5, 1),
            10_000,
        )
        .unwrap();

    let grants = sched.schedule_round(12_000, 64);
    assert_ne!(grants.len(), 0);
    assert!(sched.conservation_invariant_holds());
    // Worker-a ceiling (40 fuel) strictly honored!
    assert!(
        sched
            .tenant_allocated("worker-a")
            .unwrap()
            .is_dominated_by(&vec6(40, 40, 40, 40, 40, 8))
    );

    // Partial release preserves exact conservation.
    let before = sched.tenant_allocated("worker-a").unwrap();
    let after = sched
        .release_allocation("worker-a", vec6(10, 5, 5, 5, 5, 1))
        .unwrap();
    assert_eq!(after, before.checked_sub(vec6(10, 5, 5, 5, 5, 1)).unwrap());
    assert!(sched.conservation_invariant_holds());
}

// ---------------------------------------------------------------------------
// Scenario 2: Hard Local-First Non-Expiring Ownership Invariant + Guest DRF
// ---------------------------------------------------------------------------

#[test]
fn scenario_2_local_first_non_expiring_ownership_and_guest_drf() {
    let table = LeasePolicyTable::default_policy();
    for local_scope in [OwnershipScope::LocalOwner, OwnershipScope::LocalPetname] {
        assert_eq!(
            table.negotiate_for_scope(local_scope, Some(60_000), true),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope: local_scope })
        );
        assert_eq!(
            table.negotiate_for_scope(local_scope, Some(u64::MAX), false),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope: local_scope })
        );
    }

    // Simultaneously, remote guest capabilities lease & schedule cleanly in DrfScheduler.
    let grantor = key(10);
    let guest = key(11);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let mut fence = LeaseFence::new(0);
    let lease = issue_policy_lease(
        &table,
        OwnershipScope::DelegatedCapability,
        &grantor,
        guest.verifying_key().to_bytes(),
        Some(120_000),
        1,
        None,
        &mut fence,
    );
    let win = lease.anchor_local(1_000).unwrap();
    assert!(
        table
            .verify_token_for_scope(
                OwnershipScope::DelegatedCapability,
                &lease,
                &LeaseCheckContext {
                    window: &win,
                    fence: &fence,
                    now_mono_ms: 2_000,
                    is_revoked: false,
                    expected_grantor: Some(grantor_pk),
                    expected_holder: Some(guest.verifying_key().to_bytes()),
                    expected_scope_digest: None,
                },
            )
            .is_ok()
    );

    let pool = ResourceVector::laptop_default();
    let cap = QuotaCapToken::issue_root(
        "guest-cap",
        "guest-1",
        pool,
        &lease,
        &grantor_pk,
        120_000,
        &grantor,
        guest.verifying_key().to_bytes(),
    )
    .unwrap();
    let mut sched = DrfScheduler::new(pool).unwrap();
    sched
        .register_tenant(
            "guest-1",
            &[cap],
            &grantor_pk,
            &lease,
            &grantor_pk,
            win,
            fence,
            vec6(1_000_000, 1024 * 1024, 1024 * 1024, 1024, 1024, 1),
            2_000,
        )
        .unwrap();
    assert!(sched.schedule_next(2_000).is_some());
    assert!(sched.conservation_invariant_holds());
}

// ---------------------------------------------------------------------------
// Scenario 3: Clock-Skew Immunity (Lease.DURATION)
// ---------------------------------------------------------------------------

#[test]
fn scenario_3_clock_skew_immunity_across_hosts() {
    let table = LeasePolicyTable::default_policy();
    let grantor = key(20);
    let holder = key(21);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let mut fence = LeaseFence::new(0);
    let lease = issue_policy_lease(
        &table,
        OwnershipScope::DelegatedCapability,
        &grantor,
        holder.verifying_key().to_bytes(),
        Some(60_000),
        1,
        None,
        &mut fence,
    );
    let pool = vec6(100, 100, 100, 100, 100, 10);
    let cap = QuotaCapToken::issue_root(
        "skew-cap",
        "skew",
        pool,
        &lease,
        &grantor_pk,
        60_000,
        &grantor,
        holder.verifying_key().to_bytes(),
    )
    .unwrap();

    // Host A monotonic clock starts at 1_000_000 ms; Host B starts at 500 ms.
    let wire_lease = lease.to_canonical_cbor().unwrap();
    let wire_cap = cap.encode_canonical_cbor().unwrap();

    for host_start in [1_000_000_u64, 500_u64] {
        let l = LeaseToken::decode_and_verify(&wire_lease).unwrap();
        let c = QuotaCapToken::decode_canonical_cbor(&wire_cap).unwrap();
        let w = l.anchor_local(host_start).unwrap();

        let mut sched = DrfScheduler::new(pool).unwrap();
        sched
            .register_tenant(
                "skew",
                &[c],
                &grantor_pk,
                &l,
                &grantor_pk,
                w,
                fence,
                vec6(10, 10, 10, 10, 10, 1),
                host_start,
            )
            .unwrap();
        assert!(sched.schedule_next(host_start + 59_999).is_some());
        assert!(sched.schedule_next(host_start + 60_000).is_none());
        let reclaimed = sched.reclaim_expired(host_start + 60_000);
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].reason, ReclaimReason::LeaseExpired);
        assert_eq!(sched.pool_remaining(), pool);
    }
}

// ---------------------------------------------------------------------------
// Scenario 4: Attenuated Child TTL Shorter Than Parent Lease TTL
// ---------------------------------------------------------------------------

#[test]
fn scenario_4_attenuated_child_ttl_shorter_than_parent_lease() {
    let table = LeasePolicyTable::default_policy();
    let grantor = key(30);
    let parent_holder = key(31);
    let child_holder = key(32);
    let grantor_pk = grantor.verifying_key().to_bytes();

    let mut fence = LeaseFence::new(0);
    let lease = issue_policy_lease(
        &table,
        OwnershipScope::DelegatedCapability,
        &grantor,
        parent_holder.verifying_key().to_bytes(),
        Some(60_000),
        1,
        None,
        &mut fence,
    );
    let pool = vec6(100, 100, 100, 100, 100, 10);
    let root = QuotaCapToken::issue_root(
        "parent-60s",
        "tenant-x",
        pool,
        &lease,
        &grantor_pk,
        60_000,
        &grantor,
        parent_holder.verifying_key().to_bytes(),
    )
    .unwrap();
    let child = root
        .attenuate(
            "child-15s",
            "tenant-x/short",
            vec6(50, 50, 50, 50, 50, 5),
            15_000,
            &parent_holder,
            child_holder.verifying_key().to_bytes(),
        )
        .unwrap();

    // Anchor parent lease at t = 0 (parent deadline = 60_000, child effective deadline = 15_000).
    let win = lease.anchor_local(0).unwrap();
    let mut sched = DrfScheduler::new(pool).unwrap();
    sched
        .register_tenant(
            "child",
            &[root, child],
            &grantor_pk,
            &lease,
            &grantor_pk,
            win,
            fence,
            vec6(10, 10, 10, 10, 10, 1),
            0,
        )
        .unwrap();

    assert!(sched.schedule_next(14_999).is_some());
    assert!(!win.is_expired(15_000)); // Parent lease window is STILL active!
    assert_eq!(
        sched.allocate_for_demand("child", vec6(10, 10, 10, 10, 10, 1), 15_000),
        Err(QuotaCapError::LeaseExpired {
            now_mono_ms: 15_000,
            deadline_mono_ms: 15_000,
        })
    );
    assert_eq!(sched.schedule_next(15_000), None);
    let reclaimed = sched.reclaim_expired(15_000);
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].reclaimed, vec6(10, 10, 10, 10, 10, 1));
    assert_eq!(sched.pool_remaining(), pool);
    assert!(sched.conservation_invariant_holds());
    assert_eq!(sched.is_tenant_active("child", 5_000), Ok(false));
    assert_eq!(sched.schedule_next(5_000), None);
    assert_eq!(
        sched.allocate_for_demand("child", vec6(10, 10, 10, 10, 10, 1), 5_000),
        Err(QuotaCapError::LeaseExpired {
            now_mono_ms: 5_000,
            deadline_mono_ms: 15_000,
        })
    );
    assert_eq!(sched.pool_remaining(), pool);
}

// ---------------------------------------------------------------------------
// Scenario 5: Batched LeaseMap Renewal + Epoch Fencing Kills Stale QuotaCaps
// ---------------------------------------------------------------------------

#[test]
fn scenario_5_lease_map_renewal_and_epoch_fencing_kills_stale_quotacaps() {
    let grantor = key(40);
    let holder = key(41);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();

    let mut lease_map = LeaseMap::new(grantor_pk).unwrap();
    let lease_id = LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "hub", 1);
    let req = LeaseRequest {
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: "tenant-renew".to_owned(),
        scope_digest: scope_digest_for(LeaseDomain::Capability, "hub", "tenant-renew", b"v1"),
        holder_pk,
        requested_ttl_ms: 60_000,
        renewable: true,
        renewer_delegate_pk: None,
    };
    let (tok_e1, win_e1) = lease_map
        .issue(
            &req,
            LeaseNegotiationPolicy::simple(60_000),
            1,
            1_000,
            &grantor,
        )
        .unwrap();

    let pool = vec6(100, 100, 100, 100, 100, 10);
    let cap_e1 = QuotaCapToken::issue_root(
        "cap-e1",
        "tenant-renew",
        pool,
        &tok_e1,
        &grantor_pk,
        60_000,
        &grantor,
        holder_pk,
    )
    .unwrap();

    let mut sched = DrfScheduler::new(pool).unwrap();
    sched
        .register_tenant(
            "t",
            std::slice::from_ref(&cap_e1),
            &grantor_pk,
            &tok_e1,
            &grantor_pk,
            win_e1,
            lease_map.active_fence(lease_id).unwrap(),
            vec6(20, 20, 20, 20, 20, 2),
            1_500,
        )
        .unwrap();
    assert!(sched.schedule_next(2_000).is_some());

    // Batch renew in LeaseMap (epoch 1 -> 2).
    let resp = lease_map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id,
                    requested_ttl_ms: 60_000,
                    authority: RenewalAuthority::Direct {
                        requester_pk: holder_pk,
                    },
                }],
            },
            30_000,
            &grantor,
        )
        .unwrap();
    let (tok_e2, win_e2) = match &resp.outcomes[0] {
        RenewOutcome::Renewed { token, window, .. } => ((**token).clone(), *window),
        other @ RenewOutcome::Rejected { .. } => panic!("expected Renewed, got {other:?}"),
    };
    assert_eq!(tok_e2.epoch(), 2);

    // Advance fence on DrfScheduler -> immediately halts & reclaims stale epoch-1 QuotaCap!
    let reclaimed = sched.advance_fence_epoch(&lease_id, 2).unwrap();
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].reason, ReclaimReason::StaleLeaseEpoch);
    assert_eq!(sched.pool_remaining(), pool);
    assert_eq!(sched.schedule_next(30_500), None);
    assert_eq!(
        sched.register_tenant(
            "stale-downgrade",
            &[cap_e1],
            &grantor_pk,
            &tok_e1,
            &grantor_pk,
            win_e1,
            LeaseFence::new(1),
            vec6(20, 20, 20, 20, 20, 2),
            30_500,
        ),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 2,
        })
    );
    assert_eq!(
        sched.allocate_for_demand("t", vec6(10, 10, 10, 10, 10, 1), 30_500),
        Err(QuotaCapError::StaleLeaseEpoch {
            presented: 1,
            active: 2,
        })
    );

    // Unregister + re-register with fresh epoch-2 QuotaCap resumes cleanly.
    sched.unregister_tenant("t").unwrap();
    let cap_e2 = QuotaCapToken::issue_root(
        "cap-e2",
        "tenant-renew",
        pool,
        &tok_e2,
        &grantor_pk,
        60_000,
        &grantor,
        holder_pk,
    )
    .unwrap();
    sched
        .register_tenant(
            "t",
            &[cap_e2],
            &grantor_pk,
            &tok_e2,
            &grantor_pk,
            win_e2,
            lease_map.active_fence(lease_id).unwrap(),
            vec6(20, 20, 20, 20, 20, 2),
            31_000,
        )
        .unwrap();
    assert!(sched.schedule_next(31_000).is_some());
    assert!(sched.conservation_invariant_holds());
}

// ---------------------------------------------------------------------------
// Scenario 6: Delegated LeaseRenewalDelegate Privilege Separation
// ---------------------------------------------------------------------------

#[test]
fn scenario_6_delegated_renewal_privilege_separation() {
    let grantor = key(50);
    let holder = key(51);
    let relay = key(52);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let relay_pk = relay.verifying_key().to_bytes();

    let mut lease_map = LeaseMap::new(grantor_pk).unwrap();
    let lease_id = LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "hub", 6);
    let req = LeaseRequest {
        lease_id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: "tenant-del".to_owned(),
        scope_digest: scope_digest_for(LeaseDomain::Capability, "hub", "tenant-del", b"v1"),
        holder_pk,
        requested_ttl_ms: 60_000,
        renewable: true,
        renewer_delegate_pk: Some(relay_pk),
    };
    let (tok, win) = lease_map
        .issue(
            &req,
            LeaseNegotiationPolicy::simple(60_000),
            1,
            1_000,
            &grantor,
        )
        .unwrap();

    // Relay gets narrow renewal-only delegate (max 20s renew, 120s outer delegate TTL).
    let del = LeaseRenewalDelegate::sign_root(&tok, relay_pk, 20_000, 120_000, &holder).unwrap();
    assert!(!del.capabilities_exercisable());

    // Relay successfully renews lease (clamped strictly to 20s!).
    let resp = lease_map
        .renew_batch(
            &RenewBatchRequest {
                entries: vec![RenewEntryRequest {
                    lease_id,
                    requested_ttl_ms: 60_000,
                    authority: RenewalAuthority::Delegated {
                        requester_pk: relay_pk,
                        chain: vec![del],
                    },
                }],
            },
            5_000,
            &grantor,
        )
        .unwrap();
    match &resp.outcomes[0] {
        RenewOutcome::Renewed { token, .. } => {
            assert_eq!(token.granted_ttl_ms(), 20_000);
            assert_eq!(token.epoch(), 2);
        }
        other @ RenewOutcome::Rejected { .. } => {
            panic!("expected delegated renewal, got {other:?}")
        }
    }

    // Relay CANNOT forge a trusted root QuotaCapToken or attenuate the holder's QuotaCapToken!
    let pool = vec6(100, 100, 100, 100, 100, 10);
    let forged_root = QuotaCapToken::issue_root(
        "relay-forged",
        "tenant-del",
        pool,
        &tok,
        &grantor_pk,
        20_000,
        &relay, // signed by relay, NOT trusted root grantor!
        relay_pk,
    )
    .unwrap();
    assert_eq!(
        verify_chain(
            &[forged_root],
            &grantor_pk,
            &tok,
            &grantor_pk,
            &win,
            &LeaseFence::new(1),
            |_| false,
            2_000,
        ),
        Err(QuotaCapError::UntrustedRootIssuer)
    );

    let legit_root = QuotaCapToken::issue_root(
        "legit-root",
        "tenant-del",
        pool,
        &tok,
        &grantor_pk,
        60_000,
        &grantor,
        holder_pk,
    )
    .unwrap();
    assert_eq!(
        legit_root.attenuate(
            "relay-child",
            "tenant-del/sub",
            vec6(10, 10, 10, 10, 10, 1),
            10_000,
            &relay,
            relay_pk
        ),
        Err(QuotaCapError::SignerNotParentHolder)
    );
}

// ---------------------------------------------------------------------------
// Scenario 7: Idempotent Cancel -> Immediate Revocation & Pool Reclamation
// ---------------------------------------------------------------------------

#[test]
fn scenario_7_idempotent_cancel_revocation_and_reclamation() {
    let grantor = key(60);
    let holder_a = key(61);
    let holder_b = key(62);
    let grantor_pk = grantor.verifying_key().to_bytes();

    let mut lease_map = LeaseMap::new(grantor_pk).unwrap();
    let id_a = LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "hub", 71);
    let id_b = LeaseId::derive_deterministic(&grantor_pk, LeaseDomain::Capability, "hub", 72);
    let mk_req = |id, hpk| LeaseRequest {
        lease_id: id,
        domain: LeaseDomain::Capability,
        resource_id: "hub".to_owned(),
        scope_id: "t".to_owned(),
        scope_digest: [0x12; 32],
        holder_pk: hpk,
        requested_ttl_ms: 60_000,
        renewable: true,
        renewer_delegate_pk: None,
    };
    let (tok_a, win_a) = lease_map
        .issue(
            &mk_req(id_a, holder_a.verifying_key().to_bytes()),
            LeaseNegotiationPolicy::simple(60_000),
            1,
            1_000,
            &grantor,
        )
        .unwrap();
    let (tok_b, win_b) = lease_map
        .issue(
            &mk_req(id_b, holder_b.verifying_key().to_bytes()),
            LeaseNegotiationPolicy::simple(60_000),
            1,
            1_000,
            &grantor,
        )
        .unwrap();

    let pool = vec6(10, 10, 10, 10, 10, 10);
    let cap_a = QuotaCapToken::issue_root(
        "ca",
        "ta",
        pool,
        &tok_a,
        &grantor_pk,
        60_000,
        &grantor,
        holder_a.verifying_key().to_bytes(),
    )
    .unwrap();
    let cap_b = QuotaCapToken::issue_root(
        "cb",
        "tb",
        pool,
        &tok_b,
        &grantor_pk,
        60_000,
        &grantor,
        holder_b.verifying_key().to_bytes(),
    )
    .unwrap();

    let mut sched = DrfScheduler::new(pool).unwrap();
    sched
        .register_tenant(
            "a",
            std::slice::from_ref(&cap_a),
            &grantor_pk,
            &tok_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            vec6(5, 5, 5, 5, 5, 5),
            1_000,
        )
        .unwrap();
    sched
        .register_tenant(
            "b",
            &[cap_b],
            &grantor_pk,
            &tok_b,
            &grantor_pk,
            win_b,
            LeaseFence::new(1),
            vec6(5, 5, 5, 5, 5, 5),
            1_000,
        )
        .unwrap();

    // Saturate pool: a gets 1 task (5), b gets 1 task (5), pool_remaining == 0.
    let initial = sched.schedule_round(2_000, 10);
    assert_eq!(initial.len(), 2);
    assert_eq!(sched.pool_remaining(), ResourceVector::ZERO);

    // Cancel lease_a twice (idempotent signed LeaseCancelled).
    let c1 = lease_map
        .cancel(
            id_a,
            holder_a.verifying_key().to_bytes(),
            Some("done".to_owned()),
            &grantor,
        )
        .unwrap();
    let c2 = lease_map.cancel(id_a, grantor_pk, None, &grantor).unwrap();
    assert_eq!(c1, c2);
    assert!(c1.verify_for_lease(&tok_a).is_ok());

    // Propagate revocation to DrfScheduler -> returns exact 5 units to pool_remaining!
    let reclaimed = sched.revoke_lease(&id_a);
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].reclaimed, vec6(5, 5, 5, 5, 5, 5));
    assert_eq!(sched.pool_remaining(), vec6(5, 5, 5, 5, 5, 5));

    // Remaining honest tenant `b` immediately schedules into reclaimed capacity!
    let next = sched.schedule_next(2_500).unwrap();
    assert_eq!(next.tenant_id, "b");
    assert_eq!(sched.tenant_tasks_allocated("b"), Some(2));
    assert_eq!(
        sched.allocate_for_demand("a", vec6(1, 1, 1, 1, 1, 1), 2_500),
        Err(QuotaCapError::LeaseRevoked { lease_id: id_a })
    );
    assert_eq!(
        sched.register_tenant(
            "a-rereg",
            &[cap_a],
            &grantor_pk,
            &tok_a,
            &grantor_pk,
            win_a,
            LeaseFence::new(1),
            vec6(5, 5, 5, 5, 5, 5),
            2_500,
        ),
        Err(QuotaCapError::LeaseRevoked { lease_id: id_a })
    );
    assert!(sched.conservation_invariant_holds());
}

// ---------------------------------------------------------------------------
// Scenario 8: Adversarial Tamper & Fail-Closed Security Matrix
// ---------------------------------------------------------------------------

#[test]
fn scenario_8_adversarial_tamper_and_fail_closed_security_matrix() {
    let grantor = key(80);
    let holder = key(81);
    let sub_holder = key(82);
    let grantor_pk = grantor.verifying_key().to_bytes();
    let mut fence = LeaseFence::new(0);
    let table = LeasePolicyTable::default_policy();
    let lease = issue_policy_lease(
        &table,
        OwnershipScope::DelegatedCapability,
        &grantor,
        holder.verifying_key().to_bytes(),
        Some(60_000),
        8,
        None,
        &mut fence,
    );
    let win = lease.anchor_local(1_000).unwrap();
    let base_limits = vec6(100, 100, 100, 100, 100, 10);

    // 1. All 8 weak/torsion keys rejected.
    for weak in EIGHT_TORSION_KEYS {
        assert_eq!(
            QuotaCapToken::issue_root(
                "w",
                "s",
                base_limits,
                &lease,
                &grantor_pk,
                60_000,
                &grantor,
                weak,
            ),
            Err(QuotaCapError::WeakPublicKey { field: "holder_pk" })
        );
    }

    let root = QuotaCapToken::issue_root(
        "r",
        "tenant-a",
        base_limits,
        &lease,
        &grantor_pk,
        60_000,
        &grantor,
        holder.verifying_key().to_bytes(),
    )
    .unwrap();

    // 2. Non-canonical CBOR rejections (trailing bytes, non-shortest, unsorted, unknown key, parent_digest: null).
    let wire = root.encode_canonical_cbor().unwrap();
    let mut with_tail = wire.clone();
    with_tail.push(0xff);
    assert!(QuotaCapToken::decode_canonical_cbor(&with_tail).is_err());
    assert!(QuotaCapToken::decode_canonical_cbor(&[0xa1, 0x61, b'a', 0x18, 0x05]).is_err());
    assert!(
        QuotaCapToken::decode_canonical_cbor(&[0xa2, 0x61, b'z', 0x01, 0x61, b'a', 0x02]).is_err()
    );

    let Value::Map(mut m) = decode_canonical(&wire).unwrap() else {
        panic!("expected map");
    };
    m.push((Value::Text("parent_digest".to_owned()), Value::Null));
    assert!(
        QuotaCapToken::decode_canonical_cbor(&encode_canonical(&Value::Map(m)).unwrap()).is_err()
    );

    // 3. Single-dim widening on all 6 dims, TTL widening, scope escape, depth > 8, tampered parent_digest, over-release.
    for (idx, dim) in ResourceDimension::ALL.into_iter().enumerate() {
        let mut arr = base_limits.as_array();
        arr[idx] += 1;
        assert!(matches!(
            root.attenuate(
                "w",
                "tenant-a/x",
                ResourceVector::from_array(arr),
                30_000,
                &holder,
                sub_holder.verifying_key().to_bytes(),
            ),
            Err(QuotaCapError::LimitWidening { dimension, .. }) if dimension == dim
        ));
    }
    assert!(matches!(
        root.attenuate(
            "w",
            "tenant-a/x",
            base_limits,
            60_001,
            &holder,
            sub_holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::TtlWidening { .. })
    ));
    assert!(matches!(
        root.attenuate(
            "w",
            "tenant-admin",
            base_limits,
            30_000,
            &holder,
            sub_holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::ScopeWidening { .. })
    ));

    // Depth > 8 rejected.
    let mut cur = root.clone();
    let mut cur_k = holder;
    let mut cur_scope = "tenant-a".to_owned();
    for hop in 1..=MAX_QUOTA_CHAIN_DEPTH {
        let nk = key(120 + hop);
        cur_scope = format!("{cur_scope}/h{hop}");
        cur = cur
            .attenuate(
                format!("h{hop}"),
                cur_scope.clone(),
                base_limits,
                60_000,
                &cur_k,
                nk.verifying_key().to_bytes(),
            )
            .unwrap();
        cur_k = nk;
    }
    assert!(matches!(
        cur.attenuate(
            "too-deep",
            format!("{cur_scope}/extra"),
            base_limits,
            60_000,
            &cur_k,
            sub_holder.verifying_key().to_bytes(),
        ),
        Err(QuotaCapError::ChainDepthExceeded { .. })
    ));

    // Tampered parent_digest rejected by verify_chain.
    let mut tampered_child = root
        .attenuate(
            "c1",
            "tenant-a/c1",
            base_limits,
            30_000,
            &key(81),
            sub_holder.verifying_key().to_bytes(),
        )
        .unwrap();
    tampered_child.parent_digest = Some([0xff; 32]);
    // Re-signing won't even be needed; first invalid sig or mismatch rejects fail-closed.
    assert!(
        verify_chain(
            &[root.clone(), tampered_child],
            &grantor_pk,
            &lease,
            &grantor_pk,
            &win,
            &fence,
            |_| false,
            2_000,
        )
        .is_err()
    );

    // Over-release rejected fail-closed.
    let mut sched = DrfScheduler::new(base_limits).unwrap();
    sched
        .register_tenant(
            "t",
            &[root],
            &grantor_pk,
            &lease,
            &grantor_pk,
            win,
            fence,
            vec6(10, 10, 10, 10, 10, 1),
            2_000,
        )
        .unwrap();
    let _ = sched.schedule_next(2_000).unwrap();
    assert_eq!(
        sched.release_allocation("t", vec6(11, 0, 0, 0, 0, 0)),
        Err(QuotaCapError::OverRelease {
            dimension: ResourceDimension::ComputeFuel,
            allocated: 10,
            released: 11,
        })
    );
    assert!(sched.conservation_invariant_holds());
}

// ---------------------------------------------------------------------------
// Scenario 9: Cross-Crate Proptest
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn scenario_9_cross_crate_randomized_leases_attenuation_and_drf(
        pool_arr in prop::array::uniform6(30_u64..150),
        d1_arr in prop::array::uniform6(1_u64..12),
        d2_arr in prop::array::uniform6(1_u64..12),
        child_ttl_ms in 60_000_u64..=120_000,
    ) {
        let table = LeasePolicyTable::default_policy();
        let grantor = key(90);
        let h1 = key(91);
        let h1_leaf = key(92);
        let h2 = key(93);
        let grantor_pk = grantor.verifying_key().to_bytes();

        let pool = ResourceVector::from_array(pool_arr);
        let d1 = ResourceVector::from_array(d1_arr);
        let d2 = ResourceVector::from_array(d2_arr);

        let mut f1 = LeaseFence::new(0);
        let mut f2 = LeaseFence::new(0);
        let l1 = issue_policy_lease(
            &table,
            OwnershipScope::DelegatedCapability,
            &grantor,
            h1.verifying_key().to_bytes(),
            Some(120_000),
            1,
            None,
            &mut f1,
        );
        let l2 = issue_policy_lease(
            &table,
            OwnershipScope::DelegatedCapability,
            &grantor,
            h2.verifying_key().to_bytes(),
            Some(120_000),
            2,
            None,
            &mut f2,
        );

        let r1 = QuotaCapToken::issue_root(
            "r1",
            "t1",
            pool,
            &l1,
            &grantor_pk,
            120_000,
            &grantor,
            h1.verifying_key().to_bytes(),
        )
        .unwrap();
        let c1 = r1
            .attenuate(
                "c1",
                "t1/leaf",
                pool,
                child_ttl_ms,
                &h1,
                h1_leaf.verifying_key().to_bytes(),
            )
            .unwrap();
        let r2 = QuotaCapToken::issue_root(
            "r2",
            "t2",
            pool,
            &l2,
            &grantor_pk,
            120_000,
            &grantor,
            h2.verifying_key().to_bytes(),
        )
        .unwrap();

        let mut sched = DrfScheduler::new(pool).unwrap();
        sched
            .register_tenant(
                "t1",
                &[r1, c1],
                &grantor_pk,
                &l1,
                &grantor_pk,
                l1.anchor_local(1_000).unwrap(),
                f1,
                d1,
                1_000,
            )
            .unwrap();
        sched
            .register_tenant(
                "t2",
                &[r2],
                &grantor_pk,
                &l2,
                &grantor_pk,
                l2.anchor_local(1_000).unwrap(),
                f2,
                d2,
                1_000,
            )
            .unwrap();

        let _ = sched.schedule_round(2_000, 512);
        prop_assert!(sched.conservation_invariant_holds());

        // PE at saturation.
        let rem = sched.pool_remaining();
        prop_assert!(!d1.is_dominated_by(&rem));
        prop_assert!(!d2.is_dominated_by(&rem));

        // EF1 across both tenants.
        let k1 = sched.tenant_tasks_allocated("t1").unwrap();
        let k2 = sched.tenant_tasks_allocated("t2").unwrap();
        if k2 >= 1 {
            let u2m = sched.tenant_allocated("t2").unwrap().checked_sub(d2).unwrap();
            prop_assert!(u2m.max_tasks_fitting(&d1).unwrap() <= k1);
        }
        if k1 >= 1 {
            let u1m = sched.tenant_allocated("t1").unwrap().checked_sub(d1).unwrap();
            prop_assert!(u1m.max_tasks_fitting(&d2).unwrap() <= k2);
        }

        // Exact effective deadline reclamation at `1_000 + child_ttl_ms`.
        let reclaimed = sched.reclaim_expired(1_000 + child_ttl_ms);
        prop_assert!(!reclaimed.is_empty());
        prop_assert!(sched.conservation_invariant_holds());

        // Revoke remaining lease -> 100% pool returned cleanly.
        let _ = sched.revoke_lease(&l2.lease_id());
        let _ = sched.revoke_lease(&l1.lease_id());
        prop_assert_eq!(sched.pool_remaining(), pool);
        prop_assert!(sched.conservation_invariant_holds());
        // ExactShare sanity check.
        prop_assert!(ExactShare::new(u64::MAX - 1, u64::MAX).unwrap() < ExactShare::ONE);
    }
}
