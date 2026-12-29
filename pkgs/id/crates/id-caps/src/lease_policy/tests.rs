//! Comprehensive unit, bridge, adversarial, and `proptest!` suites for [`super`].
//!
//! Covers all 12 unit tests (`U-1..U-12`), all 5 property tests (`P-1..P-5`),
//! and kills all 12 targeted mutants (`M-LP-1..M-LP-12`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseError, LeaseFence, LeaseGrant, LeaseId,
    LeaseNegotiationPolicy, LeaseRenewalDelegate, LeaseRequest, LeaseToken, LocalLeaseWindow,
    negotiate_lease,
};
use proptest::prelude::*;

use crate::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, Delegation, DelegationRefusal, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding,
};
use crate::cap_agreement::{
    AgreementVerificationError, InspectionError, SessionCapInspection, SessionCapabilityAgreement,
};
use crate::cap_expr::{EvalOutcome, NarrowedCapGrant};
use crate::world_scopes::WorldScopes;

use super::*;

/// Small-order identity point (`EIGHT_TORSION[0]`), rejected by weak-key guard.
const WEAK_IDENTITY_KEY: [u8; 32] = {
    let mut k = [0_u8; 32];
    k[0] = 1;
    k
};

fn key_from_seed(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn mint_token(
    issuer: &SigningKey,
    holder_pk: [u8; 32],
    domain: LeaseDomain,
    ttl_ms: u64,
    renewable: bool,
    max_renew_ttl_ms: u64,
    renewer_delegate_pk: Option<[u8; 32]>,
    scope_digest: [u8; 32],
    epoch: u64,
) -> LeaseToken {
    let issuer_pk = issuer.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, domain, "res://test", epoch);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain,
        resource_id: "res://test".to_owned(),
        scope_id: "scope://test".to_owned(),
        scope_digest,
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable,
        max_renew_ttl_ms,
        renewer_delegate_pk,
    };
    LeaseToken::sign(grant, issuer).unwrap()
}

fn sample_agreement(world_id: &str, agreed_at_seq: u64, cap: &str) -> SessionCapabilityAgreement {
    let mut granted = BTreeMap::new();
    granted.insert(
        cap.to_owned(),
        NarrowedCapGrant {
            cap: cap.to_owned(),
            params: BTreeMap::new(),
        },
    );
    let outcome = EvalOutcome::Satisfied {
        granted,
        optional_status: Vec::new(),
        agreement_digest: *blake3::hash(format!("{world_id}:{agreed_at_seq}:{cap}").as_bytes())
            .as_bytes(),
    };
    SessionCapabilityAgreement::from_outcome(
        world_id,
        "release-digest-v1",
        "web",
        &outcome,
        vec!["spec.web".to_owned()],
        None,
        agreed_at_seq,
    )
    .unwrap()
}

// ---------------------------------------------------------------------------
// U-1: Default policy validates & matches Track A §4.6 bounds
// ---------------------------------------------------------------------------

#[test]
fn default_policy_validates_and_matches_track_a_bounds() {
    let table = LeasePolicyTable::default_policy();
    assert_eq!(table, LeasePolicyTable::default());
    assert_eq!(table.validate(), Ok(()));

    assert_eq!(table.capability.min_ttl_ms, 60_000);
    assert_eq!(table.capability.default_ttl_ms, 3_600_000);
    assert_eq!(table.capability.max_ttl_ms, 14_400_000);
    assert_eq!(table.capability.max_renewal_delegation_depth, 1);

    // GrantHold and WriteEpoch MUST forbid delegated renewal by default.
    assert_eq!(table.grant_hold.max_renewal_delegation_depth, 0);
    assert!(!table.grant_hold.allows_renewal_delegation());
    assert_eq!(table.write_epoch.max_renewal_delegation_depth, 0);
    assert!(!table.write_epoch.allows_renewal_delegation());

    assert!(table.world_session.allows_renewal_delegation());
    assert!(table.namespace_reg.allows_renewal_delegation());
    assert_eq!(table.namespace_reg.default_ttl_ms, 86_400_000);
    assert_eq!(table.namespace_reg.max_ttl_ms, 2_592_000_000);
}

// ---------------------------------------------------------------------------
// U-2: OwnershipScope bijection & local classification
// ---------------------------------------------------------------------------

#[test]
fn ownership_scope_bijection_and_local_classification() {
    assert_eq!(OwnershipScope::ALL.len(), 7);
    assert!(OwnershipScope::LocalOwner.is_local_non_expiring());
    assert!(OwnershipScope::LocalPetname.is_local_non_expiring());
    assert!(!OwnershipScope::LocalOwner.is_lease_eligible());
    assert!(!OwnershipScope::LocalPetname.is_lease_eligible());
    assert_eq!(OwnershipScope::LocalOwner.lease_domain(), None);
    assert_eq!(OwnershipScope::LocalPetname.lease_domain(), None);

    let mut lease_eligible_count = 0_usize;
    for scope in OwnershipScope::ALL {
        assert_eq!(format!("{scope}"), scope.as_str());
        if scope.is_local_non_expiring() {
            assert_eq!(
                scope.require_lease_domain(),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );
        } else {
            lease_eligible_count += 1;
            let domain = scope.lease_domain().unwrap();
            assert_eq!(scope.require_lease_domain(), Ok(domain));
            assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
        }
    }
    assert_eq!(lease_eligible_count, 5);
}

// ---------------------------------------------------------------------------
// U-3: Hard Local-First Non-Expiring Invariant across EVERY scope-taking API
// ---------------------------------------------------------------------------

#[test]
fn local_owner_and_local_petname_fail_closed_across_all_apis() {
    let table = LeasePolicyTable::default_policy();
    // Also test with a broken policy table to prove local-first runs FIRST (kills M-LP-3).
    let mut broken_table = LeasePolicyTable::default_policy();
    broken_table.capability.min_ttl_ms = 0;

    let issuer = key_from_seed(1);
    let holder = key_from_seed(2);
    let relay = key_from_seed(3);
    let tok = mint_token(
        &issuer,
        holder.verifying_key().to_bytes(),
        LeaseDomain::Capability,
        120_000,
        true,
        120_000,
        Some(relay.verifying_key().to_bytes()),
        [0x11; 32],
        1,
    );
    let del = LeaseRenewalDelegate::sign_root(
        &tok,
        relay.verifying_key().to_bytes(),
        120_000,
        300_000,
        &holder,
    )
    .unwrap();
    let win = tok.anchor_local(1_000).unwrap();
    let del_win = LocalLeaseWindow::new(1_000, 300_000).unwrap();
    let fence = LeaseFence::new(1);
    let ctx = LeaseCheckContext {
        window: &win,
        fence: &fence,
        now_mono_ms: 2_000,
        is_revoked: false,
        expected_grantor: None,
        expected_holder: None,
        expected_scope_digest: None,
    };

    for scope in [OwnershipScope::LocalOwner, OwnershipScope::LocalPetname] {
        let expected_err = LeasePolicyError::LocalOwnershipCannotExpire { scope };
        assert_eq!(expected_err.code(), "local_ownership_cannot_expire");

        assert_eq!(table.policy_for_scope(scope), Err(expected_err.clone()));
        assert_eq!(
            broken_table.policy_for_scope(scope),
            Err(expected_err.clone())
        );

        for req_ttl in [None, Some(0), Some(1), Some(60_000), Some(u64::MAX)] {
            assert_eq!(
                table.negotiate_for_scope(scope, req_ttl, true),
                Err(expected_err.clone())
            );
            assert_eq!(
                broken_table.negotiate_for_scope(scope, req_ttl, false),
                Err(expected_err.clone())
            );
        }

        assert_eq!(
            table.validate_batch_size(scope, 0),
            Err(expected_err.clone())
        );
        assert_eq!(
            table.validate_batch_size(scope, 1),
            Err(expected_err.clone())
        );
        assert_eq!(
            table.validate_renewal_request_for_scope(scope, &tok, Some(120_000)),
            Err(expected_err.clone())
        );
        assert_eq!(
            table.validate_renewal_delegate_for_scope(
                scope,
                &tok,
                &del,
                &del_win,
                Some(120_000),
                2_000,
            ),
            Err(expected_err.clone())
        );
        assert_eq!(
            table.verify_token_for_scope(scope, &tok, &ctx),
            Err(expected_err)
        );
    }
}

// ---------------------------------------------------------------------------
// U-4: Domain policy validation rejects every broken configuration atomically
// ---------------------------------------------------------------------------

#[test]
fn domain_policy_validation_rejects_every_broken_config() {
    let base = LeasePolicyTable::default_policy().capability;

    let cases: Vec<(DomainLeasePolicy, PolicyViolation)> = vec![
        (
            DomainLeasePolicy {
                min_ttl_ms: 0,
                ..base
            },
            PolicyViolation::ZeroMinTtl,
        ),
        (
            DomainLeasePolicy {
                max_ttl_ms: MAX_POLICY_TTL_MS + 1,
                ..base
            },
            PolicyViolation::MaxTtlExceedsCeiling {
                max_ttl_ms: MAX_POLICY_TTL_MS + 1,
                ceiling_ms: MAX_POLICY_TTL_MS,
            },
        ),
        (
            DomainLeasePolicy {
                min_ttl_ms: 100_000,
                default_ttl_ms: 99_999,
                ..base
            },
            PolicyViolation::DefaultBelowMin {
                min_ttl_ms: 100_000,
                default_ttl_ms: 99_999,
            },
        ),
        (
            DomainLeasePolicy {
                default_ttl_ms: base.max_ttl_ms + 1,
                ..base
            },
            PolicyViolation::DefaultExceedsMax {
                default_ttl_ms: base.max_ttl_ms + 1,
                max_ttl_ms: base.max_ttl_ms,
            },
        ),
        (
            DomainLeasePolicy {
                min_renewal_margin_ms: 0,
                ..base
            },
            PolicyViolation::ZeroRenewalMargin,
        ),
        (
            DomainLeasePolicy {
                min_renewal_margin_ms: base.max_ttl_ms,
                ..base
            },
            PolicyViolation::RenewalMarginExceedsMax {
                min_renewal_margin_ms: base.max_ttl_ms,
                max_ttl_ms: base.max_ttl_ms,
            },
        ),
        // Kills M-LP-5: min_renewal_margin_ms == min_ttl_ms MUST reject.
        (
            DomainLeasePolicy {
                min_renewal_margin_ms: base.min_ttl_ms,
                ..base
            },
            PolicyViolation::RenewalMarginExceedsMin {
                min_renewal_margin_ms: base.min_ttl_ms,
                min_ttl_ms: base.min_ttl_ms,
            },
        ),
        (
            DomainLeasePolicy {
                max_renewal_delegation_depth: MAX_POLICY_RENEWAL_DELEGATION_DEPTH + 1,
                ..base
            },
            PolicyViolation::DelegationDepthExceedsCeiling {
                depth: MAX_POLICY_RENEWAL_DELEGATION_DEPTH + 1,
                ceiling: MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
            },
        ),
        (
            DomainLeasePolicy {
                max_batch_size: 0,
                ..base
            },
            PolicyViolation::ZeroBatchSize,
        ),
        (
            DomainLeasePolicy {
                max_batch_size: MAX_POLICY_BATCH_SIZE + 1,
                ..base
            },
            PolicyViolation::BatchSizeExceedsCeiling {
                max_batch_size: MAX_POLICY_BATCH_SIZE + 1,
                ceiling: MAX_POLICY_BATCH_SIZE,
            },
        ),
    ];

    let mut table = LeasePolicyTable::default_policy();
    for (bad_policy, expected_violation) in cases {
        let before = table.clone();
        assert_eq!(
            table.set_domain_policy(LeaseDomain::Capability, bad_policy),
            Err(LeasePolicyError::InvalidPolicy {
                domain: LeaseDomain::Capability,
                violation: expected_violation,
            })
        );
        // Atomic: failed set_domain_policy must leave table completely unchanged.
        assert_eq!(table, before);
    }
}

// ---------------------------------------------------------------------------
// U-5: Single-round negotiation clamping & fail-closed rejections
// ---------------------------------------------------------------------------

#[test]
fn negotiate_for_scope_single_round_clamping_and_rejections() {
    let table = LeasePolicyTable::default_policy();
    let cap = table.capability;

    let def = table
        .negotiate_for_scope(OwnershipScope::DelegatedCapability, None, true)
        .unwrap();
    assert_eq!(def.domain, LeaseDomain::Capability);
    assert_eq!(def.granted_ttl_ms, cap.default_ttl_ms);
    assert_eq!(def.max_renew_ttl_ms, cap.max_ttl_ms);
    assert_eq!(
        def.recommended_renew_after_ms,
        cap.default_ttl_ms - cap.min_renewal_margin_ms
    );

    assert_eq!(
        table.negotiate_for_scope(OwnershipScope::DelegatedCapability, Some(0), true),
        Err(LeasePolicyError::ZeroRequestedTtl)
    );

    // Never clamp UP below min_ttl_ms (kills M-LP-4).
    assert_eq!(
        table.negotiate_for_scope(
            OwnershipScope::DelegatedCapability,
            Some(cap.min_ttl_ms - 1),
            true
        ),
        Err(LeasePolicyError::RequestedTtlBelowMin {
            domain: LeaseDomain::Capability,
            requested_ttl_ms: cap.min_ttl_ms - 1,
            min_ttl_ms: cap.min_ttl_ms,
        })
    );

    let at_min = table
        .negotiate_for_scope(
            OwnershipScope::DelegatedCapability,
            Some(cap.min_ttl_ms),
            false,
        )
        .unwrap();
    assert_eq!(at_min.granted_ttl_ms, cap.min_ttl_ms);
    assert_eq!(at_min.max_renew_ttl_ms, 0);
    assert!(!at_min.renewable);

    let at_max = table
        .negotiate_for_scope(
            OwnershipScope::DelegatedCapability,
            Some(cap.max_ttl_ms),
            true,
        )
        .unwrap();
    assert_eq!(at_max.granted_ttl_ms, cap.max_ttl_ms);

    let clamped = table
        .negotiate_for_scope(
            OwnershipScope::DelegatedCapability,
            Some(cap.max_ttl_ms + 1),
            true,
        )
        .unwrap();
    assert_eq!(clamped.granted_ttl_ms, cap.max_ttl_ms);

    let lease_any = table
        .negotiate_for_scope(OwnershipScope::DelegatedCapability, Some(u64::MAX), true)
        .unwrap();
    assert_eq!(lease_any.granted_ttl_ms, cap.max_ttl_ms);
}

// ---------------------------------------------------------------------------
// U-6: Cross-domain confusion rejected fail-closed
// ---------------------------------------------------------------------------

#[test]
fn verify_token_for_scope_rejects_cross_domain_confusion() {
    let table = LeasePolicyTable::default_policy();
    let issuer = key_from_seed(10);
    let holder = key_from_seed(11);
    let tok = mint_token(
        &issuer,
        holder.verifying_key().to_bytes(),
        LeaseDomain::NamespaceReg,
        86_400_000,
        true,
        86_400_000,
        None,
        [0xaa; 32],
        1,
    );
    let win = tok.anchor_local(10_000).unwrap();
    let fence = LeaseFence::new(1);
    let ctx = LeaseCheckContext {
        window: &win,
        fence: &fence,
        now_mono_ms: 15_000,
        is_revoked: false,
        expected_grantor: None,
        expected_holder: None,
        expected_scope_digest: None,
    };

    assert!(
        table
            .verify_token_for_scope(OwnershipScope::NamespaceRegistration, &tok, &ctx)
            .is_ok()
    );

    // Kills M-LP-6.
    for wrong_scope in [
        OwnershipScope::DelegatedCapability,
        OwnershipScope::GrantHold,
        OwnershipScope::WorldSession,
        OwnershipScope::WriteEpoch,
    ] {
        assert_eq!(
            table.verify_token_for_scope(wrong_scope, &tok, &ctx),
            Err(LeasePolicyError::DomainScopeMismatch {
                scope: wrong_scope,
                expected: wrong_scope.lease_domain().unwrap(),
                actual: LeaseDomain::NamespaceReg,
            })
        );
    }
}

// ---------------------------------------------------------------------------
// U-7: verify_token_for_scope enforces TTL, fence, revocation, window & pins
// ---------------------------------------------------------------------------

#[test]
fn verify_token_for_scope_enforces_ttl_fence_revocation_window_and_pins() {
    let table = LeasePolicyTable::default_policy();
    let issuer = key_from_seed(20);
    let holder = key_from_seed(21);
    let other = key_from_seed(22);
    let issuer_pk = issuer.verifying_key().to_bytes();
    let holder_pk = holder.verifying_key().to_bytes();
    let other_pk = other.verifying_key().to_bytes();
    let digest = [0x42; 32];

    let tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::WorldSession,
        60_000,
        true,
        60_000,
        None,
        digest,
        3,
    );
    let win = tok.anchor_local(10_000).unwrap();
    let fence = LeaseFence::new(3);

    // Happy path outside renewal window (remaining = 55_000 > margin 5_000).
    let ctx_early = LeaseCheckContext {
        window: &win,
        fence: &fence,
        now_mono_ms: 15_000,
        is_revoked: false,
        expected_grantor: Some(issuer_pk),
        expected_holder: Some(holder_pk),
        expected_scope_digest: Some(digest),
    };
    let ok_early = table
        .verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx_early)
        .unwrap();
    assert_eq!(ok_early.remaining_ms, 55_000);
    assert!(!ok_early.renewal_due);

    // Exact renewal window boundary (remaining == 5_000 == margin).
    let ctx_margin = LeaseCheckContext {
        now_mono_ms: 65_000,
        ..ctx_early
    };
    let ok_margin = table
        .verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx_margin)
        .unwrap();
    assert_eq!(ok_margin.remaining_ms, 5_000);
    assert!(ok_margin.renewal_due);

    // Revoked fails closed (kills M-LP-8).
    let ctx_revoked = LeaseCheckContext {
        is_revoked: true,
        ..ctx_early
    };
    assert_eq!(
        table.verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx_revoked),
        Err(LeasePolicyError::LeaseRevoked {
            lease_id: *tok.lease_id().as_bytes()
        })
    );

    // Stale fence epoch fails closed (kills M-LP-8).
    let higher_fence = LeaseFence::new(4);
    let ctx_stale = LeaseCheckContext {
        fence: &higher_fence,
        ..ctx_early
    };
    assert_eq!(
        table.verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx_stale),
        Err(LeasePolicyError::StaleLeaseEpoch {
            presented: 3,
            active: 4,
        })
    );

    // Exact deadline expiry (now == 70_000).
    let ctx_exp = LeaseCheckContext {
        now_mono_ms: 70_000,
        ..ctx_early
    };
    assert_eq!(
        table.verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx_exp),
        Err(LeasePolicyError::LeaseExpired {
            lease_id: *tok.lease_id().as_bytes(),
            deadline_mono_ms: 70_000,
            now_mono_ms: 70_000,
        })
    );

    // Backward clock before window anchor fails closed (kills M-LP-9).
    let ctx_back = LeaseCheckContext {
        now_mono_ms: 9_999,
        ..ctx_early
    };
    assert_eq!(
        table.verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx_back),
        Err(LeasePolicyError::ClockBeforeWindowAnchor {
            anchor_mono_ms: 10_000,
            now_mono_ms: 9_999,
        })
    );

    // Spoofed oversized window claiming 120_000 ms for a 60_000 ms token fails closed (kills M-LP-9).
    let oversized_win = LocalLeaseWindow::new(10_000, 120_000).unwrap();
    let ctx_big_win = LeaseCheckContext {
        window: &oversized_win,
        ..ctx_early
    };
    assert_eq!(
        table.verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx_big_win),
        Err(LeasePolicyError::WindowTokenMismatch)
    );

    // Structurally invalid LocalLeaseWindow with granted_ttl_ms <= token TTL but forged
    // deadline_mono_ms MUST fail closed (kills B5).
    let forged_deadline_win = LocalLeaseWindow {
        granted_at_mono_ms: 10_000,
        granted_ttl_ms: 60_000,
        deadline_mono_ms: u64::MAX,
    };
    let ctx_forged_win = LeaseCheckContext {
        window: &forged_deadline_win,
        ..ctx_early
    };
    assert_eq!(
        table.verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx_forged_win),
        Err(LeasePolicyError::WindowTokenMismatch)
    );

    // Pin mismatches.
    assert_eq!(
        table.verify_token_for_scope(
            OwnershipScope::WorldSession,
            &tok,
            &LeaseCheckContext {
                expected_grantor: Some(other_pk),
                ..ctx_early
            }
        ),
        Err(LeasePolicyError::GrantorMismatch)
    );
    assert_eq!(
        table.verify_token_for_scope(
            OwnershipScope::WorldSession,
            &tok,
            &LeaseCheckContext {
                expected_holder: Some(other_pk),
                ..ctx_early
            }
        ),
        Err(LeasePolicyError::HolderMismatch)
    );
    assert_eq!(
        table.verify_token_for_scope(
            OwnershipScope::WorldSession,
            &tok,
            &LeaseCheckContext {
                expected_scope_digest: Some([0x99; 32]),
                ..ctx_early
            }
        ),
        Err(LeasePolicyError::ScopeDigestMismatch)
    );

    // TTL < policy min and TTL > policy max fail closed (kills M-LP-7).
    let too_short = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::WorldSession,
        14_999,
        false,
        0,
        None,
        digest,
        3,
    );
    let short_win = too_short.anchor_local(10_000).unwrap();
    assert_eq!(
        table.verify_token_for_scope(
            OwnershipScope::WorldSession,
            &too_short,
            &LeaseCheckContext {
                window: &short_win,
                ..ctx_early
            }
        ),
        Err(LeasePolicyError::TtlBelowPolicyMin {
            domain: LeaseDomain::WorldSession,
            granted_ttl_ms: 14_999,
            min_ttl_ms: 15_000,
        })
    );

    let too_long = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::WorldSession,
        3_600_001,
        false,
        0,
        None,
        digest,
        3,
    );
    let long_win = too_long.anchor_local(10_000).unwrap();
    assert_eq!(
        table.verify_token_for_scope(
            OwnershipScope::WorldSession,
            &too_long,
            &LeaseCheckContext {
                window: &long_win,
                ..ctx_early
            }
        ),
        Err(LeasePolicyError::TtlExceedsPolicyMax {
            domain: LeaseDomain::WorldSession,
            granted_ttl_ms: 3_600_001,
            max_ttl_ms: 3_600_000,
        })
    );

    // WriteEpoch with renewer_delegate_pk = Some(_) fails closed because max_renewal_delegation_depth == 0.
    let write_tok_with_del = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::WriteEpoch,
        15_000,
        true,
        30_000,
        Some(other_pk),
        digest,
        3,
    );
    let write_win = write_tok_with_del.anchor_local(10_000).unwrap();
    assert_eq!(
        table.verify_token_for_scope(
            OwnershipScope::WriteEpoch,
            &write_tok_with_del,
            &LeaseCheckContext {
                window: &write_win,
                ..ctx_early
            }
        ),
        Err(LeasePolicyError::RenewalDelegationForbidden {
            domain: LeaseDomain::WriteEpoch,
        })
    );

    // Tampered signature fails closed.
    let mut bad_sig = tok.clone();
    bad_sig.signature[0] ^= 0xff;
    assert!(matches!(
        table.verify_token_for_scope(OwnershipScope::WorldSession, &bad_sig, &ctx_early),
        Err(LeasePolicyError::Core(_))
    ));

    // Weak torsion key fails closed.
    let mut weak_tok = tok;
    weak_tok.grant.holder_pk = WEAK_IDENTITY_KEY;
    assert!(matches!(
        table.verify_token_for_scope(OwnershipScope::WorldSession, &weak_tok, &ctx_early),
        Err(LeasePolicyError::Core(_))
    ));
}

// ---------------------------------------------------------------------------
// U-8: Renewal delegate enforcement (depth, domain, TTL, outer expiry)
// ---------------------------------------------------------------------------

#[test]
fn validate_renewal_delegate_enforces_depth_domain_ttl_and_outer_expiry() {
    let table = LeasePolicyTable::default_policy();
    let issuer = key_from_seed(30);
    let holder = key_from_seed(31);
    let relay1 = key_from_seed(32);
    let relay2 = key_from_seed(33);
    let holder_pk = holder.verifying_key().to_bytes();
    let relay1_pk = relay1.verifying_key().to_bytes();
    let relay2_pk = relay2.verifying_key().to_bytes();

    // Happy path for NamespaceRegistration at depth 1.
    let ns_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::NamespaceReg,
        86_400_000,
        true,
        86_400_000,
        Some(relay1_pk),
        [0x55; 32],
        1,
    );
    let ns_del =
        LeaseRenewalDelegate::sign_root(&ns_tok, relay1_pk, 3_600_000, 100_000, &holder).unwrap();
    let del_win = LocalLeaseWindow::new(1_000, 100_000).unwrap();

    // Requested 10_000_000 clamps down to delegate's max_renew_ttl_ms = 3_600_000.
    let granted = table
        .validate_renewal_delegate_for_scope(
            OwnershipScope::NamespaceRegistration,
            &ns_tok,
            &ns_del,
            &del_win,
            Some(10_000_000),
            50_000,
        )
        .unwrap();
    assert_eq!(granted, 3_600_000);

    // Expired outer delegate window rejected.
    assert_eq!(
        table.validate_renewal_delegate_for_scope(
            OwnershipScope::NamespaceRegistration,
            &ns_tok,
            &ns_del,
            &del_win,
            Some(3_600_000),
            101_000,
        ),
        Err(LeasePolicyError::DelegateExpired {
            deadline_mono_ms: 101_000,
            now_mono_ms: 101_000,
        })
    );

    // Depth 2 exceeds NamespaceReg default max_renewal_delegation_depth = 1.
    let ns_del2 = ns_del
        .attenuate(relay2_pk, 1_800_000, 50_000, 2, &relay1)
        .unwrap();
    let hop2_window = LocalLeaseWindow::new(1_000, 50_000).unwrap();
    assert_eq!(
        table.validate_renewal_delegate_chain_for_scope(
            OwnershipScope::NamespaceRegistration,
            &ns_tok,
            &[ns_del.clone(), ns_del2],
            &[del_win, hop2_window],
            Some(1_800_000),
            2_000,
        ),
        Err(LeasePolicyError::RenewalDelegationDepthExceeded {
            domain: LeaseDomain::NamespaceReg,
            depth: 2,
            max_depth: 1,
        })
    );

    // Empty chain (depth 0) rejected.
    assert_eq!(
        table.validate_renewal_delegate_chain_for_scope(
            OwnershipScope::NamespaceRegistration,
            &ns_tok,
            &[],
            &[],
            Some(3_600_000),
            2_000,
        ),
        Err(LeasePolicyError::RenewalDelegationDepthExceeded {
            domain: LeaseDomain::NamespaceReg,
            depth: 0,
            max_depth: 1,
        })
    );

    // WriteEpoch & GrantHold forbid renewal delegation (kills M-LP-10).
    for (scope, domain, ttl) in [
        (OwnershipScope::WriteEpoch, LeaseDomain::WriteEpoch, 15_000),
        (OwnershipScope::GrantHold, LeaseDomain::GrantHold, 60_000),
    ] {
        let tok = mint_token(
            &issuer, holder_pk, domain, ttl, true, ttl, None, [0x66; 32], 1,
        );
        let del = LeaseRenewalDelegate::sign_root(&tok, relay1_pk, ttl, 100_000, &holder).unwrap();
        assert_eq!(
            table.validate_renewal_delegate_for_scope(
                scope,
                &tok,
                &del,
                &del_win,
                Some(ttl),
                2_000,
            ),
            Err(LeasePolicyError::RenewalDelegationForbidden { domain })
        );
    }

    // Unauthorized delegate key (pinned relay1_pk, presented relay2_pk).
    let unpinned_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::NamespaceReg,
        86_400_000,
        true,
        86_400_000,
        None,
        [0x55; 32],
        1,
    );
    let del_relay2 =
        LeaseRenewalDelegate::sign_root(&unpinned_tok, relay2_pk, 3_600_000, 100_000, &holder)
            .unwrap();
    assert_eq!(
        table.validate_renewal_delegate_for_scope(
            OwnershipScope::NamespaceRegistration,
            &ns_tok,
            &del_relay2,
            &del_win,
            Some(3_600_000),
            2_000,
        ),
        Err(LeasePolicyError::DelegateNotAuthorized)
    );

    // Delegate claiming wider TTL than token/policy ceiling rejected (kills M-LP-10).
    let tight_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::NamespaceReg,
        86_400_000,
        true,
        1_000_000,
        Some(relay1_pk),
        [0x55; 32],
        1,
    );
    assert_eq!(
        table.validate_renewal_delegate_for_scope(
            OwnershipScope::NamespaceRegistration,
            &tight_tok,
            &ns_del,
            &del_win,
            Some(1_000_000),
            2_000,
        ),
        Err(LeasePolicyError::DelegateTtlWidening {
            delegate_max_ttl_ms: 3_600_000,
            effective_ceiling_ms: 1_000_000,
        })
    );

    // Polish #3: token with max_renew_ttl_ms outside [min_ttl_ms, max_ttl_ms] fails closed
    // with InvalidRenewCeiling even when the delegate itself requests a smaller TTL.
    let session_del_win = LocalLeaseWindow::new(1_000, 100_000).unwrap();
    let high_ceil_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::WorldSession,
        60_000,
        true,
        3_600_001, // > WorldSession max_ttl_ms (3_600_000)
        Some(relay1_pk),
        [0x56; 32],
        1,
    );
    let high_ceil_del =
        LeaseRenewalDelegate::sign_root(&high_ceil_tok, relay1_pk, 60_000, 100_000, &holder)
            .unwrap();
    assert_eq!(
        table.validate_renewal_delegate_for_scope(
            OwnershipScope::WorldSession,
            &high_ceil_tok,
            &high_ceil_del,
            &session_del_win,
            Some(60_000),
            2_000,
        ),
        Err(LeasePolicyError::InvalidRenewCeiling {
            domain: LeaseDomain::WorldSession,
            max_renew_ttl_ms: 3_600_001,
            min_ttl_ms: 15_000,
            max_ttl_ms: 3_600_000,
        })
    );

    let low_ceil_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::WorldSession,
        60_000,
        true,
        14_999, // < WorldSession min_ttl_ms (15_000)
        Some(relay1_pk),
        [0x57; 32],
        1,
    );
    let low_ceil_del =
        LeaseRenewalDelegate::sign_root(&low_ceil_tok, relay1_pk, 14_999, 100_000, &holder)
            .unwrap();
    assert_eq!(
        table.validate_renewal_delegate_for_scope(
            OwnershipScope::WorldSession,
            &low_ceil_tok,
            &low_ceil_del,
            &session_del_win,
            Some(15_000),
            2_000,
        ),
        Err(LeasePolicyError::InvalidRenewCeiling {
            domain: LeaseDomain::WorldSession,
            max_renew_ttl_ms: 14_999,
            min_ttl_ms: 15_000,
            max_ttl_ms: 3_600_000,
        })
    );
}

// ---------------------------------------------------------------------------
// U-9: Agent delegation bridge happy path & all failure modes
// ---------------------------------------------------------------------------

#[test]
fn agent_delegation_bridge_happy_path_and_all_failure_modes() {
    let table = LeasePolicyTable::default_policy();
    let owner = key_from_seed(40);
    let agent = key_from_seed(41);
    let relay = key_from_seed(42);
    let other = key_from_seed(43);
    let owner_pk = owner.verifying_key().to_bytes();
    let agent_id = AgentId(agent.verifying_key().to_bytes());
    let relay_pk = relay.verifying_key().to_bytes();

    let role = Role::new(
        "helper",
        WorldScopes::JOIN,
        vec!["world-1".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    let binding = RoleBinding::bind(&owner, "world-1", &role, agent_id).unwrap();
    let delegation = Delegation::issue(
        &owner,
        &binding,
        WorldScopes::JOIN,
        1_000,
        DEFAULT_LIFETIME_SECS,
    )
    .unwrap();
    let digest = agent_delegation_scope_digest(&binding, &delegation);

    let lease_tok = mint_token(
        &owner,
        agent_id.0,
        LeaseDomain::Capability,
        1_800_000, // 30m <= 1h delegation lifetime
        true,
        1_800_000,
        Some(relay_pk),
        digest,
        1,
    );
    let win = lease_tok.anchor_local(5_000).unwrap();
    let fence = LeaseFence::new(1);
    let ctx = LeaseCheckContext {
        window: &win,
        fence: &fence,
        now_mono_ms: 10_000,
        is_revoked: false,
        expected_grantor: None,
        expected_holder: None,
        expected_scope_digest: None,
    };

    // Happy path.
    let verified = verify_leased_agent_delegation(
        &table,
        &binding,
        &delegation,
        "world-1",
        1_500,
        &lease_tok,
        &ctx,
    )
    .unwrap();
    assert_eq!(verified.grant.agent, agent_id);
    assert_eq!(verified.lease.domain, LeaseDomain::Capability);

    // Caller-pinned mismatch MUST NOT be silently overwritten.
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_500,
            &lease_tok,
            &LeaseCheckContext {
                expected_grantor: Some(other.verifying_key().to_bytes()),
                ..ctx
            },
        ),
        Err(LeasePolicyError::GrantorMismatch)
    );

    // Matching caller-supplied pins succeed.
    assert!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_500,
            &lease_tok,
            &LeaseCheckContext {
                expected_grantor: Some(owner_pk),
                expected_holder: Some(agent_id.0),
                expected_scope_digest: Some(digest),
                ..ctx
            },
        )
        .is_ok()
    );

    // Caller-pinned expected_holder & expected_scope_digest mismatches MUST fail closed (kills B1).
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_500,
            &lease_tok,
            &LeaseCheckContext {
                expected_holder: Some(other.verifying_key().to_bytes()),
                ..ctx
            },
        ),
        Err(LeasePolicyError::HolderMismatch)
    );
    let mut wrong_digest = digest;
    wrong_digest[0] ^= 0xff;
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_500,
            &lease_tok,
            &LeaseCheckContext {
                expected_scope_digest: Some(wrong_digest),
                ..ctx
            },
        ),
        Err(LeasePolicyError::ScopeDigestMismatch)
    );

    // Lease TTL exceeding delegation lifetime rejected (kills M-LP-11).
    let too_long_tok = mint_token(
        &owner,
        agent_id.0,
        LeaseDomain::Capability,
        DEFAULT_LIFETIME_SECS * 1_000 + 1,
        false,
        0,
        None,
        digest,
        1,
    );
    let long_win = too_long_tok.anchor_local(5_000).unwrap();
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_500,
            &too_long_tok,
            &LeaseCheckContext {
                window: &long_win,
                ..ctx
            },
        ),
        Err(LeasePolicyError::LeaseExceedsDelegationLifetime {
            lease_ttl_ms: DEFAULT_LIFETIME_SECS * 1_000 + 1,
            delegation_lifetime_ms: DEFAULT_LIFETIME_SECS * 1_000,
        })
    );

    // Wrong holder rejected (kills M-LP-11).
    let wrong_holder_tok = mint_token(
        &owner,
        other.verifying_key().to_bytes(),
        LeaseDomain::Capability,
        1_800_000,
        false,
        0,
        None,
        digest,
        1,
    );
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_500,
            &wrong_holder_tok,
            &ctx,
        ),
        Err(LeasePolicyError::HolderMismatch)
    );

    // Expired delegation rejected.
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_000 + DEFAULT_LIFETIME_SECS,
            &lease_tok,
            &ctx,
        ),
        Err(LeasePolicyError::DelegationRefused(
            DelegationRefusal::Expired
        ))
    );

    // Weak torsion agent key rejected BEFORE verify_join.
    let mut weak_binding = binding.clone();
    weak_binding.agent = AgentId(WEAK_IDENTITY_KEY);
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &weak_binding,
            &delegation,
            "world-1",
            1_500,
            &lease_tok,
            &ctx,
        ),
        Err(LeasePolicyError::WeakPublicKey {
            field: "binding.agent"
        })
    );

    // Hand-forged out-of-bounds delegation lifetime (> MAX_LIFETIME_SECS) rejected.
    let mut forged_del = delegation.clone();
    forged_del.expires_at = forged_del.issued_at + MAX_LIFETIME_SECS + 100;
    forged_del.signature = {
        use ed25519_dalek::Signer as _;
        owner.sign(&forged_del.canonical_bytes()).to_bytes()
    };
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &forged_del,
            "world-1",
            1_500,
            &lease_tok,
            &ctx,
        ),
        Err(LeasePolicyError::DelegationRefused(
            DelegationRefusal::LifetimeOutOfBounds
        ))
    );

    // Renewal delegate bridge: owner-signed relay succeeds, agent self-renewal FAILS (§9.2).
    let owner_relay_del =
        LeaseRenewalDelegate::sign_root(&lease_tok, relay_pk, 900_000, 600_000, &owner).unwrap();
    let del_win = LocalLeaseWindow::new(5_000, 600_000).unwrap();
    let renewed_ttl = verify_leased_agent_renewal_delegate(
        &table,
        &binding,
        &delegation,
        "world-1",
        1_500,
        &lease_tok,
        &owner_relay_del,
        &del_win,
        Some(1_200_000),
        10_000,
    )
    .unwrap();
    assert_eq!(renewed_ttl, 900_000);

    // Self-delegation by agent (delegate == agent) MUST fail closed.
    let self_tok = mint_token(
        &owner,
        agent_id.0,
        LeaseDomain::Capability,
        1_800_000,
        true,
        1_800_000,
        Some(agent_id.0),
        digest,
        1,
    );
    let self_del =
        LeaseRenewalDelegate::sign_root(&self_tok, agent_id.0, 900_000, 600_000, &owner).unwrap();
    assert_eq!(
        verify_leased_agent_renewal_delegate(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_500,
            &self_tok,
            &self_del,
            &del_win,
            Some(900_000),
            10_000,
        ),
        Err(LeasePolicyError::DelegateNotAuthorized)
    );

    // Agent signing a delegate (grantor_pk == agent != owner) MUST fail closed too!
    let agent_signed_del =
        LeaseRenewalDelegate::sign_root(&lease_tok, relay_pk, 900_000, 600_000, &agent).unwrap();
    assert_eq!(
        verify_leased_agent_renewal_delegate(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_500,
            &lease_tok,
            &agent_signed_del,
            &del_win,
            Some(900_000),
            10_000,
        ),
        Err(LeasePolicyError::DelegateNotAuthorized)
    );

    // Renewal TTL exceeding underlying delegation lifetime MUST fail closed (kills B3).
    let short_role = Role::new(
        "short-helper",
        WorldScopes::JOIN,
        vec!["world-1".to_owned()],
        MIN_LIFETIME_SECS,
    )
    .unwrap();
    let short_binding = RoleBinding::bind(&owner, "world-1", &short_role, agent_id).unwrap();
    let short_delegation = Delegation::issue(
        &owner,
        &short_binding,
        WorldScopes::JOIN,
        1_000,
        MIN_LIFETIME_SECS,
    )
    .unwrap();
    let short_digest = agent_delegation_scope_digest(&short_binding, &short_delegation);
    let short_lease_tok = mint_token(
        &owner,
        agent_id.0,
        LeaseDomain::Capability,
        900_000,
        true,
        1_200_000,
        Some(relay_pk),
        short_digest,
        1,
    );
    let over_lifetime_del =
        LeaseRenewalDelegate::sign_root(&short_lease_tok, relay_pk, 1_200_000, 600_000, &owner)
            .unwrap();
    assert_eq!(
        verify_leased_agent_renewal_delegate(
            &table,
            &short_binding,
            &short_delegation,
            "world-1",
            1_500,
            &short_lease_tok,
            &over_lifetime_del,
            &del_win,
            Some(1_200_000),
            10_000,
        ),
        Err(LeasePolicyError::LeaseExceedsDelegationLifetime {
            lease_ttl_ms: 1_200_000,
            delegation_lifetime_ms: MIN_LIFETIME_SECS * 1_000,
        })
    );
    // Exact delegation lifetime boundary (900_000 ms == 900s) is accepted.
    let exact_lifetime_ttl = verify_leased_agent_renewal_delegate(
        &table,
        &short_binding,
        &short_delegation,
        "world-1",
        1_500,
        &short_lease_tok,
        &over_lifetime_del,
        &del_win,
        Some(MIN_LIFETIME_SECS * 1_000),
        10_000,
    )
    .unwrap();
    assert_eq!(exact_lifetime_ttl, 900_000);
}

// ---------------------------------------------------------------------------
// U-10: SessionCapabilityAgreement bridge happy path & all failure modes
// ---------------------------------------------------------------------------

#[test]
fn cap_agreement_bridge_happy_path_and_all_failure_modes() {
    let table = LeasePolicyTable::default_policy();
    let host = key_from_seed(50);
    let client = key_from_seed(51);

    let agr1 = sample_agreement("world-chat", 10, "time.now");
    let agr2 = sample_agreement("world-chat", 11, "time.now");
    let digest1 = session_agreement_scope_digest(&agr1);

    let tok = mint_token(
        &host,
        client.verifying_key().to_bytes(),
        LeaseDomain::WorldSession,
        60_000,
        true,
        60_000,
        None,
        digest1,
        2,
    );
    let win = tok.anchor_local(1_000).unwrap();
    let fence = LeaseFence::new(2);
    let ctx = LeaseCheckContext {
        window: &win,
        fence: &fence,
        now_mono_ms: 5_000,
        is_revoked: false,
        expected_grantor: None,
        expected_holder: None,
        expected_scope_digest: None,
    };

    // Happy path.
    let leased = verify_leased_session_agreement(&table, &agr1, Some(10), &tok, &ctx).unwrap();
    assert_eq!(leased.agreement, agr1);
    assert_eq!(leased.lease.domain, LeaseDomain::WorldSession);

    // Stale agreed_at_seq rejected (kills M-LP-12).
    assert_eq!(
        verify_leased_session_agreement(&table, &agr1, Some(11), &tok, &ctx),
        Err(LeasePolicyError::StaleSessionAgreementSeq {
            agreed_at_seq: 10,
            min_agreed_at_seq: 11,
        })
    );

    // Swapping agreement against another agreement's valid lease rejected (kills M-LP-12).
    assert_eq!(
        verify_leased_session_agreement(&table, &agr2, Some(10), &tok, &ctx),
        Err(LeasePolicyError::ScopeDigestMismatch)
    );

    // Caller-pinned expected_scope_digest mismatch MUST NOT be silently overwritten (kills B2).
    assert!(
        verify_leased_session_agreement(
            &table,
            &agr1,
            Some(10),
            &tok,
            &LeaseCheckContext {
                expected_scope_digest: Some(digest1),
                ..ctx
            },
        )
        .is_ok()
    );
    let mut wrong_session_digest = digest1;
    wrong_session_digest[0] ^= 0xff;
    assert_eq!(
        verify_leased_session_agreement(
            &table,
            &agr1,
            Some(10),
            &tok,
            &LeaseCheckContext {
                expected_scope_digest: Some(wrong_session_digest),
                ..ctx
            },
        ),
        Err(LeasePolicyError::ScopeDigestMismatch)
    );

    // Tampered agreement hash fails integrity check.
    let mut tampered = agr1.clone();
    tampered.agreement_hash[0] ^= 0x01;
    assert!(matches!(
        verify_leased_session_agreement(&table, &tampered, None, &tok, &ctx),
        Err(LeasePolicyError::InvalidSessionAgreement(
            AgreementVerificationError::DigestMismatch { .. }
        ))
    ));

    // Wrong lease domain (Capability token for WorldSession) rejected.
    let wrong_domain_tok = mint_token(
        &host,
        client.verifying_key().to_bytes(),
        LeaseDomain::Capability,
        60_000,
        true,
        60_000,
        None,
        digest1,
        2,
    );
    assert_eq!(
        verify_leased_session_agreement(&table, &agr1, None, &wrong_domain_tok, &ctx),
        Err(LeasePolicyError::DomainScopeMismatch {
            scope: OwnershipScope::WorldSession,
            expected: LeaseDomain::WorldSession,
            actual: LeaseDomain::Capability,
        })
    );

    // SessionCapInspection: valid invocation passes, ungranted invocation fails closed.
    let mut counts = BTreeMap::new();
    counts.insert("time.now".to_owned(), 3);
    let good_insp = SessionCapInspection {
        agreement: agr1.clone(),
        invocation_counts: counts.clone(),
    };
    assert!(verify_leased_session_inspection(&table, &good_insp, Some(10), &tok, &ctx).is_ok());

    counts.insert("net.http".to_owned(), 1);
    let bad_insp = SessionCapInspection {
        agreement: agr1,
        invocation_counts: counts,
    };
    assert_eq!(
        verify_leased_session_inspection(&table, &bad_insp, Some(10), &tok, &ctx),
        Err(LeasePolicyError::InvalidSessionInspection(
            InspectionError::UngrantedCapabilityInvoked {
                cap: "net.http".to_owned(),
            }
        ))
    );
}

// ---------------------------------------------------------------------------
// U-11: validate_batch_size bounds
// ---------------------------------------------------------------------------

#[test]
fn validate_batch_size_bounds() {
    let table = LeasePolicyTable::default_policy();
    let max_b = table.write_epoch.max_batch_size;
    assert_eq!(
        table.validate_batch_size(OwnershipScope::WriteEpoch, 0),
        Err(LeasePolicyError::BatchSizeOutOfBounds {
            domain: LeaseDomain::WriteEpoch,
            batch_len: 0,
            max_batch_size: max_b,
        })
    );
    assert_eq!(
        table.validate_batch_size(OwnershipScope::WriteEpoch, 1),
        Ok(())
    );
    assert_eq!(
        table.validate_batch_size(OwnershipScope::WriteEpoch, max_b),
        Ok(())
    );
    assert_eq!(
        table.validate_batch_size(OwnershipScope::WriteEpoch, max_b + 1),
        Err(LeasePolicyError::BatchSizeOutOfBounds {
            domain: LeaseDomain::WriteEpoch,
            batch_len: max_b + 1,
            max_batch_size: max_b,
        })
    );
}

// ---------------------------------------------------------------------------
// U-12: Policy table serde roundtrip & invalid deserialize caught by validate
// ---------------------------------------------------------------------------

#[test]
fn policy_table_serde_roundtrip_and_invalid_deserialize_caught_by_validate() {
    let table = LeasePolicyTable::default_policy();
    let json = serde_json::to_string(&table).unwrap();
    let back: LeasePolicyTable = serde_json::from_str(&json).unwrap();
    assert_eq!(back, table);
    assert_eq!(back.validate(), Ok(()));

    for scope in OwnershipScope::ALL {
        let s_json = serde_json::to_string(&scope).unwrap();
        assert_eq!(s_json, format!("\"{}\"", scope.as_str()));
        let s_back: OwnershipScope = serde_json::from_str(&s_json).unwrap();
        assert_eq!(s_back, scope);
    }

    let mut tampered: LeasePolicyTable = serde_json::from_str(&json).unwrap();
    tampered.grant_hold.min_ttl_ms = 0;
    let tampered_json = serde_json::to_string(&tampered).unwrap();
    let parsed_tampered: LeasePolicyTable = serde_json::from_str(&tampered_json).unwrap();
    assert_eq!(
        parsed_tampered.validate(),
        Err(LeasePolicyError::InvalidPolicy {
            domain: LeaseDomain::GrantHold,
            violation: PolicyViolation::ZeroMinTtl,
        })
    );
}

// ---------------------------------------------------------------------------
// U-13: validate_renewal_request_for_scope happy path, clamping & rejections
// ---------------------------------------------------------------------------

#[test]
fn validate_renewal_request_for_scope_clamping_and_rejections() {
    let table = LeasePolicyTable::default_policy();
    let issuer = key_from_seed(60);
    let holder = key_from_seed(61);
    let holder_pk = holder.verifying_key().to_bytes();

    // Capability defaults: min = 60_000, default = 3_600_000, max = 14_400_000.
    // Token ceiling 1_800_000 (< default): None clamps default to 1_800_000.
    let cap_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::Capability,
        1_800_000,
        true,
        1_800_000,
        None,
        [0x81; 32],
        1,
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &cap_tok,
            None,
        ),
        Ok(1_800_000)
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &cap_tok,
            Some(60_000),
        ),
        Ok(60_000)
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &cap_tok,
            Some(600_000),
        ),
        Ok(600_000)
    );
    // Jini Lease.ANY (u64::MAX) clamps to min(token.max_renew_ttl_ms, policy.max_ttl_ms).
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &cap_tok,
            Some(u64::MAX),
        ),
        Ok(1_800_000)
    );

    // Token ceiling 7_200_000 (> default): None returns default_ttl_ms (3_600_000); u64::MAX clamps to 7_200_000.
    let high_cap_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::Capability,
        3_600_000,
        true,
        7_200_000,
        None,
        [0x82; 32],
        1,
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &high_cap_tok,
            None,
        ),
        Ok(3_600_000)
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &high_cap_tok,
            Some(u64::MAX),
        ),
        Ok(7_200_000)
    );

    // ZeroRequestedTtl and RequestedTtlBelowMin fail closed (never clamped up).
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &cap_tok,
            Some(0),
        ),
        Err(LeasePolicyError::ZeroRequestedTtl)
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &cap_tok,
            Some(59_999),
        ),
        Err(LeasePolicyError::RequestedTtlBelowMin {
            domain: LeaseDomain::Capability,
            requested_ttl_ms: 59_999,
            min_ttl_ms: 60_000,
        })
    );

    // DomainScopeMismatch fails closed.
    let session_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::WorldSession,
        60_000,
        true,
        60_000,
        None,
        [0x83; 32],
        1,
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &session_tok,
            Some(60_000),
        ),
        Err(LeasePolicyError::DomainScopeMismatch {
            scope: OwnershipScope::DelegatedCapability,
            expected: LeaseDomain::Capability,
            actual: LeaseDomain::WorldSession,
        })
    );

    // LeaseNotRenewable fails closed.
    let non_renew_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::Capability,
        120_000,
        false,
        0,
        None,
        [0x84; 32],
        1,
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &non_renew_tok,
            Some(120_000),
        ),
        Err(LeasePolicyError::LeaseNotRenewable {
            lease_id: *non_renew_tok.lease_id().as_bytes(),
        })
    );

    // InvalidRenewCeiling fails closed for both < min_ttl_ms and > max_ttl_ms.
    let below_min_ceil_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::Capability,
        120_000,
        true,
        59_999,
        None,
        [0x85; 32],
        1,
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &below_min_ceil_tok,
            Some(60_000),
        ),
        Err(LeasePolicyError::InvalidRenewCeiling {
            domain: LeaseDomain::Capability,
            max_renew_ttl_ms: 59_999,
            min_ttl_ms: 60_000,
            max_ttl_ms: 14_400_000,
        })
    );
    let above_max_ceil_tok = mint_token(
        &issuer,
        holder_pk,
        LeaseDomain::Capability,
        120_000,
        true,
        14_400_001,
        None,
        [0x86; 32],
        1,
    );
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &above_max_ceil_tok,
            Some(120_000),
        ),
        Err(LeasePolicyError::InvalidRenewCeiling {
            domain: LeaseDomain::Capability,
            max_renew_ttl_ms: 14_400_001,
            min_ttl_ms: 60_000,
            max_ttl_ms: 14_400_000,
        })
    );

    // Broken policy table fails closed before accepting any renewal.
    let mut broken_table = LeasePolicyTable::default_policy();
    broken_table.capability.min_ttl_ms = 0;
    assert_eq!(
        broken_table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &cap_tok,
            Some(120_000),
        ),
        Err(LeasePolicyError::InvalidPolicy {
            domain: LeaseDomain::Capability,
            violation: PolicyViolation::ZeroMinTtl,
        })
    );

    // Tampered token signature fails closed via Core(InvalidSignature) (moves cap_tok, 0 clones).
    let mut tampered_tok = cap_tok;
    tampered_tok.signature[0] ^= 0xff;
    assert_eq!(
        table.validate_renewal_request_for_scope(
            OwnershipScope::DelegatedCapability,
            &tampered_tok,
            Some(120_000),
        ),
        Err(LeasePolicyError::Core(LeaseError::InvalidSignature))
    );
}

// ---------------------------------------------------------------------------
// Proptest Properties P-1..P-5
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    // P-1: LocalOwner and LocalPetname NEVER accept any TTL (kills M-LP-1, M-LP-2, M-LP-3).
    #[test]
    fn prop_local_ownership_never_accepts_any_ttl(
        ttl in any::<u64>(),
        renewable in any::<bool>(),
        is_petname in any::<bool>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let scope = if is_petname {
            OwnershipScope::LocalPetname
        } else {
            OwnershipScope::LocalOwner
        };
        prop_assert_eq!(
            table.negotiate_for_scope(scope, Some(ttl), renewable),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        prop_assert_eq!(
            table.negotiate_for_scope(scope, None, renewable),
            Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
    }

    // P-2: Negotiation monotonic clamping invariant (kills M-LP-4).
    #[test]
    fn prop_negotiation_monotonic_clamping_invariant(
        domain_idx in 0_usize..5,
        req in any::<u64>(),
        renewable in any::<bool>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let domain = LeaseDomain::ALL[domain_idx];
        let scope = OwnershipScope::from_lease_domain(domain);
        let policy = table.policy_for_domain(domain);

        match table.negotiate_for_scope(scope, Some(req), renewable) {
            Ok(terms) => {
                prop_assert!(req >= policy.min_ttl_ms);
                prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
                prop_assert!(terms.granted_ttl_ms <= req);
                prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
            }
            Err(LeasePolicyError::ZeroRequestedTtl) => prop_assert_eq!(req, 0),
            Err(LeasePolicyError::RequestedTtlBelowMin { .. }) => {
                prop_assert!(req > 0 && req < policy.min_ttl_ms);
            }
            Err(other) => prop_assert!(false, "unexpected error: {other:?}"),
        }
    }

    // P-3: Cross-domain 7x5 matrix fails closed (kills M-LP-6).
    #[test]
    fn prop_cross_domain_matrix_fails_closed(
        scope_idx in 0_usize..7,
        token_domain_idx in 0_usize..5,
    ) {
        let table = LeasePolicyTable::default_policy();
        let scope = OwnershipScope::ALL[scope_idx];
        let token_domain = LeaseDomain::ALL[token_domain_idx];
        let policy = table.policy_for_domain(token_domain);

        let issuer = key_from_seed(70);
        let holder = key_from_seed(71);
        let tok = mint_token(
            &issuer,
            holder.verifying_key().to_bytes(),
            token_domain,
            policy.default_ttl_ms,
            false,
            0,
            None,
            [0x33; 32],
            1,
        );
        let win = tok.anchor_local(1_000).unwrap();
        let fence = LeaseFence::new(1);
        let ctx = LeaseCheckContext {
            window: &win,
            fence: &fence,
            now_mono_ms: 2_000,
            is_revoked: false,
            expected_grantor: None,
            expected_holder: None,
            expected_scope_digest: None,
        };

        let res = table.verify_token_for_scope(scope, &tok, &ctx);
        match scope.lease_domain() {
            None => prop_assert_eq!(res, Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })),
            Some(expected) if expected == token_domain => prop_assert!(res.is_ok()),
            Some(expected) => prop_assert_eq!(
                res,
                Err(LeasePolicyError::DomainScopeMismatch {
                    scope,
                    expected,
                    actual: token_domain,
                })
            ),
        }
    }

    // P-4: Fence and local monotonic window exact boundaries (kills M-LP-8, M-LP-9).
    #[test]
    fn prop_fence_and_window_exact_boundaries(
        anchor in 0_u64..(u64::MAX / 4),
        ttl in 15_000_u64..=3_600_000,
        now_offset in -100_i64..=3_700_000,
        token_epoch in 1_u64..=20,
        active_epoch in 1_u64..=20,
    ) {
        let table = LeasePolicyTable::default_policy();
        let issuer = key_from_seed(80);
        let holder = key_from_seed(81);
        let tok = mint_token(
            &issuer,
            holder.verifying_key().to_bytes(),
            LeaseDomain::WorldSession,
            ttl,
            false,
            0,
            None,
            [0x77; 32],
            token_epoch,
        );
        let win = tok.anchor_local(anchor).unwrap();
        let fence = LeaseFence::new(active_epoch);
        let now_mono_ms = if now_offset < 0 {
            anchor.saturating_sub(now_offset.unsigned_abs())
        } else {
            anchor.saturating_add(now_offset.unsigned_abs())
        };
        let ctx = LeaseCheckContext {
            window: &win,
            fence: &fence,
            now_mono_ms,
            is_revoked: false,
            expected_grantor: None,
            expected_holder: None,
            expected_scope_digest: None,
        };
        let res = table.verify_token_for_scope(OwnershipScope::WorldSession, &tok, &ctx);
        let expected_ok = token_epoch >= active_epoch
            && now_mono_ms >= anchor
            && now_mono_ms < anchor.saturating_add(ttl);
        prop_assert_eq!(res.is_ok(), expected_ok);
    }

    // P-5: Bridge scope digests commit strictly to payloads (kills M-LP-11, M-LP-12).
    #[test]
    fn prop_bridge_scope_digests_commit_to_payloads(
        seq_a in 1_u64..10_000,
        seq_b in 1_u64..10_000,
    ) {
        prop_assume!(seq_a != seq_b);
        let table = LeasePolicyTable::default_policy();
        let host = key_from_seed(90);
        let client = key_from_seed(91);

        let agr_a = sample_agreement("world-prop", seq_a, "time.now");
        let agr_b = sample_agreement("world-prop", seq_b, "time.now");
        let digest_a = session_agreement_scope_digest(&agr_a);

        let mut fence = LeaseFence::new(0);
        let req = LeaseRequest {
            lease_id: LeaseId::derive_deterministic(
                &host.verifying_key().to_bytes(),
                LeaseDomain::WorldSession,
                "world-prop",
                seq_a,
            ),
            domain: LeaseDomain::WorldSession,
            resource_id: "world-prop".to_owned(),
            scope_id: format!("seq:{seq_a}"),
            scope_digest: digest_a,
            holder_pk: client.verifying_key().to_bytes(),
            requested_ttl_ms: 60_000,
            renewable: false,
            renewer_delegate_pk: None,
        };
        let grant = negotiate_lease(
            &req,
            host.verifying_key().to_bytes(),
            &mut fence,
            LeaseNegotiationPolicy::simple(60_000),
        )
        .unwrap();
        let tok = LeaseToken::sign(grant, &host).unwrap();
        let win = tok.anchor_local(1_000).unwrap();
        let ctx = LeaseCheckContext {
            window: &win,
            fence: &fence,
            now_mono_ms: 2_000,
            is_revoked: false,
            expected_grantor: None,
            expected_holder: None,
            expected_scope_digest: None,
        };

        prop_assert!(verify_leased_session_agreement(&table, &agr_a, None, &tok, &ctx).is_ok());
        prop_assert_eq!(
            verify_leased_session_agreement(&table, &agr_b, None, &tok, &ctx),
            Err(LeasePolicyError::ScopeDigestMismatch)
        );
    }
}
