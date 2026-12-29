//! Contract tests pinning the live `id_caps::lease_policy` surface against
//! `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md` (which currently has zero mentions
//! of `lease_policy`, `OwnershipScope`, `LeasePolicyTable`, `DomainLeasePolicy`,
//! or the agent-delegation / session-agreement lease bridges).
//!
//! Drift findings captured in `EXPOSITION.md` / `PROPOSED_ISSUES.md`:
//! - `WANTS_PROTOCOL.md` omits the hard local-first non-expiring ownership
//!   invariant (`OwnershipScope::LocalOwner` / `OwnershipScope::LocalPetname`
//!   always fail closed with `LeasePolicyError::LocalOwnershipCannotExpire`).
//! - `WANTS_PROTOCOL.md` omits the 5-domain Track A §4.6 default policy table
//!   (`capability`, `grant_hold`, `world_session`, `write_epoch`, `namespace_reg`)
//!   and its renewal-delegation depth prohibitions (`grant_hold` and `write_epoch`
//!   default to `max_renewal_delegation_depth == 0`).
//! - `WANTS_PROTOCOL.md` omits the domain-separated BLAKE3 scope digest bridges
//!   binding `LeaseToken`s to `agent_delegation` (`LeaseDomain::Capability`) and
//!   `cap_agreement` (`LeaseDomain::WorldSession`).

use std::collections::BTreeMap;

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{AgentId, Delegation, MIN_LIFETIME_SECS, Role, RoleBinding};
use id_caps::cap_agreement::SessionCapabilityAgreement;
use id_caps::cap_expr::{EvalOutcome, NarrowedCapGrant};
use id_caps::lease_policy::{
    AGENT_DELEGATION_LEASE_SCOPE_DOMAIN, DomainLeasePolicy, LeaseCheckContext, LeasePolicyError,
    LeasePolicyTable, MAX_POLICY_BATCH_SIZE, MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
    MAX_POLICY_TTL_MS, OwnershipScope, PolicyViolation, SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN,
    agent_delegation_scope_digest, session_agreement_scope_digest, verify_leased_agent_delegation,
    verify_leased_session_agreement,
};
use id_caps::world_scopes::WorldScopes;
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken, MAX_LEASE_TTL_MS,
    MAX_RENEWAL_DELEGATION_DEPTH,
};
use proptest::prelude::*;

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
) -> Result<LeaseToken, String> {
    let issuer_pk = issuer.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, domain, "res://contract", epoch);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain,
        resource_id: "res://contract".to_owned(),
        scope_id: "scope://contract".to_owned(),
        scope_digest,
        issuer_pk,
        holder_pk,
        epoch,
        granted_ttl_ms: ttl_ms,
        renewable,
        max_renew_ttl_ms,
        renewer_delegate_pk,
    };
    LeaseToken::sign(grant, issuer).map_err(|err| format!("LeaseToken::sign failed: {err}"))
}

fn sample_agreement(
    world_id: &str,
    agreed_at_seq: u64,
    cap: &str,
) -> Result<SessionCapabilityAgreement, String> {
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
    .map_err(|err| format!("from_outcome failed: {err}"))
}

#[test]
fn policy_constants_and_scope_domain_tags_are_pinned() {
    assert_eq!(MAX_POLICY_TTL_MS, MAX_LEASE_TTL_MS);
    assert_eq!(MAX_POLICY_BATCH_SIZE, 1_024);
    assert_eq!(
        MAX_POLICY_RENEWAL_DELEGATION_DEPTH,
        MAX_RENEWAL_DELEGATION_DEPTH
    );
    assert_eq!(
        AGENT_DELEGATION_LEASE_SCOPE_DOMAIN,
        b"id.lease-scope.agent-delegation.v1\0"
    );
    assert_eq!(
        SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN,
        b"id.lease-scope.session-agreement.v1\0"
    );
}

#[test]
fn ownership_scope_wire_roundtrip_and_local_non_expiring_partition() -> Result<(), String> {
    assert_eq!(OwnershipScope::ALL.len(), 7);
    let expected = [
        (OwnershipScope::LocalOwner, "local_owner", true, None),
        (OwnershipScope::LocalPetname, "local_petname", true, None),
        (
            OwnershipScope::DelegatedCapability,
            "delegated_capability",
            false,
            Some(LeaseDomain::Capability),
        ),
        (
            OwnershipScope::GrantHold,
            "grant_hold",
            false,
            Some(LeaseDomain::GrantHold),
        ),
        (
            OwnershipScope::WorldSession,
            "world_session",
            false,
            Some(LeaseDomain::WorldSession),
        ),
        (
            OwnershipScope::WriteEpoch,
            "write_epoch",
            false,
            Some(LeaseDomain::WriteEpoch),
        ),
        (
            OwnershipScope::NamespaceRegistration,
            "namespace_registration",
            false,
            Some(LeaseDomain::NamespaceReg),
        ),
    ];

    for (scope, wire_name, is_local, maybe_domain) in expected {
        assert_eq!(scope.as_str(), wire_name);
        assert_eq!(format!("{scope}"), wire_name);
        assert_eq!(scope.is_local_non_expiring(), is_local);
        assert_eq!(scope.is_lease_eligible(), !is_local);
        assert_eq!(scope.lease_domain(), maybe_domain);

        let encoded =
            serde_json::to_string(&scope).map_err(|err| format!("serialize failed: {err}"))?;
        assert_eq!(encoded, format!("\"{wire_name}\""));
        let decoded: OwnershipScope =
            serde_json::from_str(&encoded).map_err(|err| format!("deserialize failed: {err}"))?;
        assert_eq!(decoded, scope);

        if let Some(domain) = maybe_domain {
            assert_eq!(scope.require_lease_domain(), Ok(domain));
            assert_eq!(OwnershipScope::from_lease_domain(domain), scope);
        } else {
            assert_eq!(
                scope.require_lease_domain(),
                Err(LeasePolicyError::LocalOwnershipCannotExpire { scope })
            );
        }
    }
    Ok(())
}

#[test]
fn default_policy_table_matches_track_a_bounds_and_roundtrips_json() -> Result<(), String> {
    let table = LeasePolicyTable::default_policy();
    assert_eq!(table, LeasePolicyTable::default());
    assert_eq!(table.validate(), Ok(()));

    assert_eq!(table.capability.min_ttl_ms, 60_000);
    assert_eq!(table.capability.default_ttl_ms, 3_600_000);
    assert_eq!(table.capability.max_ttl_ms, 14_400_000);
    assert_eq!(table.capability.min_renewal_margin_ms, 30_000);
    assert_eq!(table.capability.max_renewal_delegation_depth, 1);
    assert_eq!(table.capability.max_batch_size, 128);

    assert_eq!(table.grant_hold.min_ttl_ms, 10_000);
    assert_eq!(table.grant_hold.default_ttl_ms, 300_000);
    assert_eq!(table.grant_hold.max_ttl_ms, 3_600_000);
    assert_eq!(table.grant_hold.min_renewal_margin_ms, 5_000);
    assert_eq!(table.grant_hold.max_renewal_delegation_depth, 0);
    assert!(!table.grant_hold.allows_renewal_delegation());
    assert_eq!(table.grant_hold.max_batch_size, 64);

    assert_eq!(table.world_session.min_ttl_ms, 15_000);
    assert_eq!(table.world_session.default_ttl_ms, 60_000);
    assert_eq!(table.world_session.max_ttl_ms, 3_600_000);
    assert_eq!(table.world_session.min_renewal_margin_ms, 5_000);
    assert_eq!(table.world_session.max_renewal_delegation_depth, 1);
    assert!(table.world_session.allows_renewal_delegation());
    assert_eq!(table.world_session.max_batch_size, 256);

    assert_eq!(table.write_epoch.min_ttl_ms, 5_000);
    assert_eq!(table.write_epoch.default_ttl_ms, 15_000);
    assert_eq!(table.write_epoch.max_ttl_ms, 60_000);
    assert_eq!(table.write_epoch.min_renewal_margin_ms, 2_000);
    assert_eq!(table.write_epoch.max_renewal_delegation_depth, 0);
    assert!(!table.write_epoch.allows_renewal_delegation());
    assert_eq!(table.write_epoch.max_batch_size, 32);

    assert_eq!(table.namespace_reg.min_ttl_ms, 300_000);
    assert_eq!(table.namespace_reg.default_ttl_ms, 86_400_000);
    assert_eq!(table.namespace_reg.max_ttl_ms, 2_592_000_000);
    assert_eq!(table.namespace_reg.min_renewal_margin_ms, 60_000);
    assert_eq!(table.namespace_reg.max_renewal_delegation_depth, 1);
    assert_eq!(table.namespace_reg.max_batch_size, 256);

    let json = serde_json::to_string(&table).map_err(|err| format!("serialize failed: {err}"))?;
    let roundtripped: LeasePolicyTable =
        serde_json::from_str(&json).map_err(|err| format!("deserialize failed: {err}"))?;
    assert_eq!(roundtripped, table);
    Ok(())
}

#[test]
fn local_ownership_scopes_fail_closed_first_even_with_invalid_table() -> Result<(), String> {
    let mut broken = LeasePolicyTable::default_policy();
    broken.capability.min_ttl_ms = 0;

    let issuer = SigningKey::from_bytes(&[11_u8; 32]);
    let holder = SigningKey::from_bytes(&[12_u8; 32]);
    let token = mint_token(
        &issuer,
        holder.verifying_key().to_bytes(),
        LeaseDomain::Capability,
        60_000,
        true,
        120_000,
        None,
        [0x55; 32],
        1,
    )?;
    let window = token
        .anchor_local(1_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let fence = LeaseFence::new(1);
    let ctx = LeaseCheckContext {
        window: &window,
        fence: &fence,
        now_mono_ms: 2_000,
        is_revoked: false,
        expected_grantor: None,
        expected_holder: None,
        expected_scope_digest: None,
    };

    for scope in [OwnershipScope::LocalOwner, OwnershipScope::LocalPetname] {
        let expected = Err(LeasePolicyError::LocalOwnershipCannotExpire { scope });
        assert_eq!(broken.policy_for_scope(scope), expected);
        assert_eq!(
            broken.validate_batch_size(scope, 0).err(),
            Some(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        assert_eq!(
            broken.negotiate_for_scope(scope, Some(0), true).err(),
            Some(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        assert_eq!(
            broken
                .negotiate_for_scope(scope, Some(u64::MAX), false)
                .err(),
            Some(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        assert_eq!(
            broken
                .validate_renewal_request_for_scope(scope, &token, Some(60_000))
                .err(),
            Some(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        assert_eq!(
            broken.verify_token_for_scope(scope, &token, &ctx).err(),
            Some(LeasePolicyError::LocalOwnershipCannotExpire { scope })
        );
        assert_eq!(
            LeasePolicyError::LocalOwnershipCannotExpire { scope }.code(),
            "local_ownership_cannot_expire"
        );
    }
    Ok(())
}

#[test]
fn domain_policy_validate_rejects_every_violation_and_set_domain_policy_is_atomic() {
    let base = LeasePolicyTable::default_policy().capability;
    let domain = LeaseDomain::Capability;

    let cases: [(DomainLeasePolicy, PolicyViolation); 10] = [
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
                default_ttl_ms: base.min_ttl_ms - 1,
                ..base
            },
            PolicyViolation::DefaultBelowMin {
                min_ttl_ms: base.min_ttl_ms,
                default_ttl_ms: base.min_ttl_ms - 1,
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
        let expected_err = LeasePolicyError::InvalidPolicy {
            domain,
            violation: expected_violation,
        };
        assert_eq!(bad_policy.validate(domain), Err(expected_err.clone()));
        assert_eq!(
            table.set_domain_policy(domain, bad_policy),
            Err(expected_err)
        );
        assert_eq!(table.capability, base);
    }
}

#[test]
fn agent_delegation_and_session_agreement_bridges_verify_and_fail_closed() -> Result<(), String> {
    let table = LeasePolicyTable::default_policy();
    let owner = SigningKey::from_bytes(&[31_u8; 32]);
    let agent = SigningKey::from_bytes(&[32_u8; 32]);
    let agent_id = AgentId(agent.verifying_key().to_bytes());

    let role = Role::new(
        "contract-helper",
        WorldScopes::JOIN,
        vec!["world-contract".to_owned()],
        MIN_LIFETIME_SECS,
    )
    .map_err(|err| format!("Role::new failed: {err:?}"))?;
    let binding = RoleBinding::bind(&owner, "world-contract", &role, agent_id)
        .map_err(|err| format!("RoleBinding::bind failed: {err:?}"))?;
    let delegation = Delegation::issue(
        &owner,
        &binding,
        WorldScopes::JOIN,
        1_000,
        MIN_LIFETIME_SECS,
    )
    .map_err(|err| format!("Delegation::issue failed: {err:?}"))?;

    let agent_digest = agent_delegation_scope_digest(&binding, &delegation);
    assert_eq!(
        agent_digest,
        agent_delegation_scope_digest(&binding, &delegation)
    );

    let cap_token = mint_token(
        &owner,
        agent_id.0,
        LeaseDomain::Capability,
        120_000,
        true,
        MIN_LIFETIME_SECS * 1_000,
        None,
        agent_digest,
        1,
    )?;
    let cap_win = cap_token
        .anchor_local(10_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let fence = LeaseFence::new(1);
    let cap_ctx = LeaseCheckContext {
        window: &cap_win,
        fence: &fence,
        now_mono_ms: 20_000,
        is_revoked: false,
        expected_grantor: None,
        expected_holder: None,
        expected_scope_digest: None,
    };

    let joined = verify_leased_agent_delegation(
        &table,
        &binding,
        &delegation,
        "world-contract",
        1_050,
        &cap_token,
        &cap_ctx,
    )
    .map_err(|err| format!("verify_leased_agent_delegation failed: {err}"))?;
    assert_eq!(joined.lease.scope, OwnershipScope::DelegatedCapability);
    assert_eq!(joined.lease.domain, LeaseDomain::Capability);
    assert_eq!(joined.lease.remaining_ms, 110_000);
    assert!(!joined.lease.renewal_due);

    // Caller-supplied wrong scope digest must not be silently overwritten.
    let wrong_digest_ctx = LeaseCheckContext {
        expected_scope_digest: Some([0xAA; 32]),
        ..cap_ctx
    };
    assert_eq!(
        verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-contract",
            1_050,
            &cap_token,
            &wrong_digest_ctx,
        ),
        Err(LeasePolicyError::ScopeDigestMismatch)
    );

    // Session capability agreement bridge binds WorldSession leases to agreement_hash.
    let agreement = sample_agreement("world-contract", 7, "net.http")?;
    let session_digest = session_agreement_scope_digest(&agreement);
    assert_ne!(session_digest, agent_digest);

    let session_token = mint_token(
        &owner,
        agent_id.0,
        LeaseDomain::WorldSession,
        60_000,
        true,
        120_000,
        None,
        session_digest,
        2,
    )?;
    let session_win = session_token
        .anchor_local(10_000)
        .map_err(|err| format!("anchor_local failed: {err}"))?;
    let session_fence = LeaseFence::new(2);
    let session_ctx = LeaseCheckContext {
        window: &session_win,
        fence: &session_fence,
        now_mono_ms: 66_000,
        is_revoked: false,
        expected_grantor: Some(owner.verifying_key().to_bytes()),
        expected_holder: Some(agent_id.0),
        expected_scope_digest: Some(session_digest),
    };

    let bound =
        verify_leased_session_agreement(&table, &agreement, Some(7), &session_token, &session_ctx)
            .map_err(|err| format!("verify_leased_session_agreement failed: {err}"))?;
    assert_eq!(bound.lease.scope, OwnershipScope::WorldSession);
    assert_eq!(bound.lease.domain, LeaseDomain::WorldSession);
    assert_eq!(bound.lease.remaining_ms, 4_000);
    assert!(bound.lease.renewal_due);

    assert_eq!(
        verify_leased_session_agreement(&table, &agreement, Some(8), &session_token, &session_ctx,),
        Err(LeasePolicyError::StaleSessionAgreementSeq {
            agreed_at_seq: 7,
            min_agreed_at_seq: 8,
        })
    );
    Ok(())
}

proptest! {
    #[test]
    fn negotiate_for_scope_clamps_high_ttls_and_never_clamps_up(
        scope_idx in 0_usize..5,
        requested in any::<Option<u64>>(),
        renewable in any::<bool>(),
    ) {
        let scopes = [
            OwnershipScope::DelegatedCapability,
            OwnershipScope::GrantHold,
            OwnershipScope::WorldSession,
            OwnershipScope::WriteEpoch,
            OwnershipScope::NamespaceRegistration,
        ];
        let scope = scopes[scope_idx];
        let table = LeasePolicyTable::default_policy();
        let domain = scope.require_lease_domain().map_err(|e| TestCaseError::fail(format!("{e}")))?;
        let policy = table.policy_for_domain(domain);

        match table.negotiate_for_scope(scope, requested, renewable) {
            Ok(terms) => {
                prop_assert_eq!(terms.scope, scope);
                prop_assert_eq!(terms.domain, domain);
                prop_assert!(terms.granted_ttl_ms >= policy.min_ttl_ms);
                prop_assert!(terms.granted_ttl_ms <= policy.max_ttl_ms);
                if let Some(req) = requested {
                    prop_assert!(req >= policy.min_ttl_ms);
                    prop_assert_eq!(terms.granted_ttl_ms, req.min(policy.max_ttl_ms));
                } else {
                    prop_assert_eq!(terms.granted_ttl_ms, policy.default_ttl_ms);
                }
                let expected_max_renew = if renewable { policy.max_ttl_ms } else { 0 };
                prop_assert_eq!(terms.max_renew_ttl_ms, expected_max_renew);
                prop_assert_eq!(
                    terms.recommended_renew_after_ms,
                    terms.granted_ttl_ms.saturating_sub(policy.min_renewal_margin_ms)
                );
            }
            Err(LeasePolicyError::ZeroRequestedTtl) => {
                prop_assert_eq!(requested, Some(0));
            }
            Err(LeasePolicyError::RequestedTtlBelowMin { requested_ttl_ms, min_ttl_ms, .. }) => {
                prop_assert_eq!(requested, Some(requested_ttl_ms));
                prop_assert!(requested_ttl_ms > 0 && requested_ttl_ms < min_ttl_ms);
            }
            Err(other) => {
                return Err(TestCaseError::fail(format!("unexpected error: {other}")));
            }
        }
    }
}
