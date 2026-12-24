//! Bridges attaching distributed leases ([`id_core::jini_lease::LeaseToken`]) to
//! [`crate::agent_delegation`] (`LeaseDomain::Capability`) and
//! [`crate::cap_agreement`] (`LeaseDomain::WorldSession`).

use id_core::jini_lease::{
    LeaseError, LeaseRenewalDelegate, LeaseToken, LocalLeaseWindow, verify_lease_public_key,
};

use crate::agent_delegation::{
    self, Delegation, DelegationRefusal, JoinGrant, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS,
    RoleBinding,
};
use crate::cap_agreement::{SessionCapInspection, SessionCapabilityAgreement};

use super::{
    LeaseCheckContext, LeasePolicyError, LeasePolicyTable, OwnershipScope, VerifiedLeaseAttachment,
    ct_eq_32,
};

/// Domain-separation prefix for [`agent_delegation_scope_digest`].
pub const AGENT_DELEGATION_LEASE_SCOPE_DOMAIN: &[u8] = b"id.lease-scope.agent-delegation.v1\0";

/// Domain-separation prefix for [`session_agreement_scope_digest`].
pub const SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN: &[u8] = b"id.lease-scope.session-agreement.v1\0";

/// Compute a deterministic, domain-separated, length-framed BLAKE3 scope digest
/// committing a [`LeaseToken`] to an exact ([`RoleBinding`], [`Delegation`]) pair.
pub fn agent_delegation_scope_digest(binding: &RoleBinding, delegation: &Delegation) -> [u8; 32] {
    let binding_bytes = binding.canonical_bytes();
    let delegation_bytes = delegation.canonical_bytes();
    let mut hasher = blake3::Hasher::new();
    hasher.update(AGENT_DELEGATION_LEASE_SCOPE_DOMAIN);
    let blen = u64::try_from(binding_bytes.len()).unwrap_or(u64::MAX);
    hasher.update(&blen.to_be_bytes());
    hasher.update(&binding_bytes);
    let dlen = u64::try_from(delegation_bytes.len()).unwrap_or(u64::MAX);
    hasher.update(&dlen.to_be_bytes());
    hasher.update(&delegation_bytes);
    *hasher.finalize().as_bytes()
}

/// Verified join grant coupled with its verified distributed capability lease.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedLeasedAgentJoin {
    /// Verified agent join grant from [`crate::agent_delegation::verify_join`].
    pub grant: JoinGrant,
    /// Verified [`OwnershipScope::DelegatedCapability`] lease attachment.
    pub lease: VerifiedLeaseAttachment,
}

fn validate_bridge_key(bytes: &[u8; 32], field: &'static str) -> Result<(), LeasePolicyError> {
    verify_lease_public_key(bytes, field)
        .map(|_vk| ())
        .map_err(|err| match err {
            LeaseError::WeakKey { field } => LeasePolicyError::WeakPublicKey { field },
            _ => LeasePolicyError::InvalidPublicKey { field },
        })
}

/// Verify an agent join (`RoleBinding` + `Delegation`) together with its bound
/// [`LeaseToken`] (`LeaseDomain::Capability`).
///
/// Tightens boundary security without modifying `agent_delegation.rs`:
/// - Rejects weak/torsion/non-canonical `binding.owner` and `binding.agent.0`
///   via [`verify_lease_public_key`] BEFORE `verify_join`.
/// - Enforces `(MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS)` on `delegation.expires_at - issued_at`.
/// - Enforces `lease_token.granted_ttl_ms() <= delegation_lifetime_ms`.
/// - Confirms consistency of any caller-supplied `expected_grantor`,
///   `expected_holder`, or `expected_scope_digest` without silently overwriting.
pub fn verify_leased_agent_delegation(
    policy_table: &LeasePolicyTable,
    binding: &RoleBinding,
    delegation: &Delegation,
    world: &str,
    delegation_now_secs: u64,
    lease_token: &LeaseToken,
    lease_ctx: &LeaseCheckContext<'_>,
) -> Result<VerifiedLeasedAgentJoin, LeasePolicyError> {
    validate_bridge_key(&binding.owner, "binding.owner")?;
    validate_bridge_key(&binding.agent.0, "binding.agent")?;

    let grant =
        agent_delegation::verify_join(binding, Some(delegation), world, delegation_now_secs)
            .map_err(LeasePolicyError::DelegationRefused)?;

    let delegation_lifetime_secs = delegation
        .expires_at
        .checked_sub(delegation.issued_at)
        .ok_or(LeasePolicyError::DelegationRefused(
            DelegationRefusal::LifetimeOutOfBounds,
        ))?;
    if !(MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&delegation_lifetime_secs) {
        return Err(LeasePolicyError::DelegationRefused(
            DelegationRefusal::LifetimeOutOfBounds,
        ));
    }

    let delegation_lifetime_ms = delegation_lifetime_secs.saturating_mul(1_000);
    if lease_token.granted_ttl_ms() > delegation_lifetime_ms {
        return Err(LeasePolicyError::LeaseExceedsDelegationLifetime {
            lease_ttl_ms: lease_token.granted_ttl_ms(),
            delegation_lifetime_ms,
        });
    }
    if lease_token.renewable() && lease_token.max_renew_ttl_ms() > delegation_lifetime_ms {
        return Err(LeasePolicyError::LeaseExceedsDelegationLifetime {
            lease_ttl_ms: lease_token.max_renew_ttl_ms(),
            delegation_lifetime_ms,
        });
    }
    // §9.2 admission guard: an agent cannot be pinned as its own renewal delegate.
    if lease_token
        .renewer_delegate_pk()
        .is_some_and(|pk| ct_eq_32(&pk, &binding.agent.0))
    {
        return Err(LeasePolicyError::DelegateNotAuthorized);
    }

    let expected_digest = agent_delegation_scope_digest(binding, delegation);

    if let Some(caller_grantor) = lease_ctx.expected_grantor
        && !ct_eq_32(&caller_grantor, &binding.owner)
    {
        return Err(LeasePolicyError::GrantorMismatch);
    }
    if let Some(caller_holder) = lease_ctx.expected_holder
        && !ct_eq_32(&caller_holder, &binding.agent.0)
    {
        return Err(LeasePolicyError::HolderMismatch);
    }
    if let Some(caller_digest) = lease_ctx.expected_scope_digest
        && !ct_eq_32(&caller_digest, &expected_digest)
    {
        return Err(LeasePolicyError::ScopeDigestMismatch);
    }

    let pinned_ctx = LeaseCheckContext {
        window: lease_ctx.window,
        fence: lease_ctx.fence,
        now_mono_ms: lease_ctx.now_mono_ms,
        is_revoked: lease_ctx.is_revoked,
        expected_grantor: Some(binding.owner),
        expected_holder: Some(binding.agent.0),
        expected_scope_digest: Some(expected_digest),
    };

    let lease = policy_table.verify_token_for_scope(
        OwnershipScope::DelegatedCapability,
        lease_token,
        &pinned_ctx,
    )?;

    Ok(VerifiedLeasedAgentJoin { grant, lease })
}

/// Validate a renewal delegation for an agent capability lease.
///
/// Honors `agent_delegation` §9.2: an agent **cannot** act as its own renewal
/// delegate (`delegate.spec.delegate_pk != binding.agent.0`), and the renewal
/// delegation must be signed by the owner (`binding.owner`), not the agent.
pub fn verify_leased_agent_renewal_delegate(
    policy_table: &LeasePolicyTable,
    binding: &RoleBinding,
    delegation: &Delegation,
    world: &str,
    delegation_now_secs: u64,
    lease_token: &LeaseToken,
    delegate: &LeaseRenewalDelegate,
    delegate_window: &LocalLeaseWindow,
    requested_renew_ttl_ms: Option<u64>,
    now_mono_ms: u64,
) -> Result<u64, LeasePolicyError> {
    validate_bridge_key(&binding.owner, "binding.owner")?;
    validate_bridge_key(&binding.agent.0, "binding.agent")?;
    let _grant =
        agent_delegation::verify_join(binding, Some(delegation), world, delegation_now_secs)
            .map_err(LeasePolicyError::DelegationRefused)?;

    let expected_digest = agent_delegation_scope_digest(binding, delegation);
    if !ct_eq_32(lease_token.issuer_pk(), &binding.owner) {
        return Err(LeasePolicyError::GrantorMismatch);
    }
    if !ct_eq_32(lease_token.holder_pk(), &binding.agent.0) {
        return Err(LeasePolicyError::HolderMismatch);
    }
    if !ct_eq_32(lease_token.scope_digest(), &expected_digest) {
        return Err(LeasePolicyError::ScopeDigestMismatch);
    }

    // §9.2 guard: an agent cannot renew its own delegation (nor sign its own renewal delegate).
    if ct_eq_32(&delegate.spec.delegate_pk, &binding.agent.0)
        || !ct_eq_32(&delegate.spec.grantor_pk, &binding.owner)
    {
        return Err(LeasePolicyError::DelegateNotAuthorized);
    }

    let delegation_lifetime_secs = delegation
        .expires_at
        .checked_sub(delegation.issued_at)
        .ok_or(LeasePolicyError::DelegationRefused(
            DelegationRefusal::LifetimeOutOfBounds,
        ))?;
    if !(MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS).contains(&delegation_lifetime_secs) {
        return Err(LeasePolicyError::DelegationRefused(
            DelegationRefusal::LifetimeOutOfBounds,
        ));
    }
    let delegation_lifetime_ms = delegation_lifetime_secs.saturating_mul(1_000);

    let granted_renew_ms = policy_table.validate_renewal_delegate_for_scope(
        OwnershipScope::DelegatedCapability,
        lease_token,
        delegate,
        delegate_window,
        requested_renew_ttl_ms,
        now_mono_ms,
    )?;

    if granted_renew_ms > delegation_lifetime_ms {
        return Err(LeasePolicyError::LeaseExceedsDelegationLifetime {
            lease_ttl_ms: granted_renew_ms,
            delegation_lifetime_ms,
        });
    }

    Ok(granted_renew_ms)
}

/// Compute a deterministic, domain-separated BLAKE3 scope digest binding a
/// `WorldSession` [`LeaseToken`] to a [`SessionCapabilityAgreement`].
pub fn session_agreement_scope_digest(agreement: &SessionCapabilityAgreement) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(SESSION_AGREEMENT_LEASE_SCOPE_DOMAIN);
    hasher.update(&agreement.agreement_hash);
    *hasher.finalize().as_bytes()
}

/// Verified [`SessionCapabilityAgreement`] coupled with its verified
/// [`OwnershipScope::WorldSession`] lease attachment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeasedSessionAgreement {
    /// Integrity-verified session capability agreement.
    pub agreement: SessionCapabilityAgreement,
    /// Verified world-session lease attachment.
    pub lease: VerifiedLeaseAttachment,
}

/// Verify a [`SessionCapabilityAgreement`] and its bound `WorldSession` [`LeaseToken`].
///
/// Confirms integrity (`agreement.verify_integrity()`), optional minimum
/// `agreed_at_seq`, caller-pinned `expected_scope_digest` agreement (never
/// silently overwriting), and full `WorldSession` lease policy checks.
pub fn verify_leased_session_agreement(
    policy_table: &LeasePolicyTable,
    agreement: &SessionCapabilityAgreement,
    min_agreed_at_seq: Option<u64>,
    lease_token: &LeaseToken,
    lease_ctx: &LeaseCheckContext<'_>,
) -> Result<LeasedSessionAgreement, LeasePolicyError> {
    agreement
        .verify_integrity()
        .map_err(LeasePolicyError::InvalidSessionAgreement)?;

    if let Some(min_seq) = min_agreed_at_seq
        && agreement.agreed_at_seq < min_seq
    {
        return Err(LeasePolicyError::StaleSessionAgreementSeq {
            agreed_at_seq: agreement.agreed_at_seq,
            min_agreed_at_seq: min_seq,
        });
    }

    let expected_digest = session_agreement_scope_digest(agreement);
    if let Some(caller_digest) = lease_ctx.expected_scope_digest
        && !ct_eq_32(&caller_digest, &expected_digest)
    {
        return Err(LeasePolicyError::ScopeDigestMismatch);
    }

    let pinned_ctx = LeaseCheckContext {
        window: lease_ctx.window,
        fence: lease_ctx.fence,
        now_mono_ms: lease_ctx.now_mono_ms,
        is_revoked: lease_ctx.is_revoked,
        expected_grantor: lease_ctx.expected_grantor,
        expected_holder: lease_ctx.expected_holder,
        expected_scope_digest: Some(expected_digest),
    };

    let lease = policy_table.verify_token_for_scope(
        OwnershipScope::WorldSession,
        lease_token,
        &pinned_ctx,
    )?;

    Ok(LeasedSessionAgreement {
        agreement: agreement.clone(),
        lease,
    })
}

/// Verify a live [`SessionCapInspection`] (checking all invoked capabilities
/// belong to `agreement.granted`) and its bound `WorldSession` [`LeaseToken`].
pub fn verify_leased_session_inspection(
    policy_table: &LeasePolicyTable,
    inspection: &SessionCapInspection,
    min_agreed_at_seq: Option<u64>,
    lease_token: &LeaseToken,
    lease_ctx: &LeaseCheckContext<'_>,
) -> Result<VerifiedLeaseAttachment, LeasePolicyError> {
    inspection
        .verify()
        .map_err(LeasePolicyError::InvalidSessionInspection)?;
    verify_leased_session_agreement(
        policy_table,
        &inspection.agreement,
        min_agreed_at_seq,
        lease_token,
        lease_ctx,
    )
    .map(|bound| bound.lease)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use ed25519_dalek::SigningKey;
    use id_core::jini_lease::{
        LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
    };

    use crate::agent_delegation::{AgentId, Delegation, MIN_LIFETIME_SECS, Role, RoleBinding};
    use crate::world_scopes::WorldScopes;

    use super::*;

    fn mint_capability_lease(
        issuer: &SigningKey,
        holder_pk: [u8; 32],
        granted_ttl_ms: u64,
        renewable: bool,
        max_renew_ttl_ms: u64,
        renewer_delegate_pk: Option<[u8; 32]>,
        scope_digest: [u8; 32],
    ) -> LeaseToken {
        let issuer_pk = issuer.verifying_key().to_bytes();
        let lease_id =
            LeaseId::derive_deterministic(&issuer_pk, LeaseDomain::Capability, "res://bridge", 1);
        let grant = LeaseGrant {
            version: LEASE_WIRE_VERSION,
            lease_id,
            domain: LeaseDomain::Capability,
            resource_id: "res://bridge".to_owned(),
            scope_id: "scope://bridge".to_owned(),
            scope_digest,
            issuer_pk,
            holder_pk,
            epoch: 1,
            granted_ttl_ms,
            renewable,
            max_renew_ttl_ms,
            renewer_delegate_pk,
        };
        LeaseToken::sign(grant, issuer).unwrap()
    }

    #[test]
    fn verify_leased_agent_delegation_rejects_oversized_renew_ceiling_and_self_pinned_delegate() {
        let table = LeasePolicyTable::default_policy();
        let owner = SigningKey::from_bytes(&[71_u8; 32]);
        let agent = SigningKey::from_bytes(&[72_u8; 32]);
        let relay = SigningKey::from_bytes(&[73_u8; 32]);
        let agent_id = AgentId(agent.verifying_key().to_bytes());
        let relay_pk = relay.verifying_key().to_bytes();

        let role = Role::new(
            "short-helper",
            WorldScopes::JOIN,
            vec!["world-1".to_owned()],
            MIN_LIFETIME_SECS,
        )
        .unwrap();
        let binding = RoleBinding::bind(&owner, "world-1", &role, agent_id).unwrap();
        let delegation = Delegation::issue(
            &owner,
            &binding,
            WorldScopes::JOIN,
            1_000,
            MIN_LIFETIME_SECS,
        )
        .unwrap();
        let digest = agent_delegation_scope_digest(&binding, &delegation);
        let fence = LeaseFence::new(1);

        // Renewable lease whose max_renew_ttl_ms exceeds delegation lifetime must fail closed.
        let oversized_renew = mint_capability_lease(
            &owner,
            agent_id.0,
            300_000,
            true,
            MIN_LIFETIME_SECS * 1_000 + 1,
            Some(relay_pk),
            digest,
        );
        let win = oversized_renew.anchor_local(5_000).unwrap();
        let ctx = LeaseCheckContext {
            window: &win,
            fence: &fence,
            now_mono_ms: 10_000,
            is_revoked: false,
            expected_grantor: None,
            expected_holder: None,
            expected_scope_digest: None,
        };
        assert_eq!(
            verify_leased_agent_delegation(
                &table,
                &binding,
                &delegation,
                "world-1",
                1_200,
                &oversized_renew,
                &ctx,
            ),
            Err(LeasePolicyError::LeaseExceedsDelegationLifetime {
                lease_ttl_ms: MIN_LIFETIME_SECS * 1_000 + 1,
                delegation_lifetime_ms: MIN_LIFETIME_SECS * 1_000,
            })
        );

        // Lease pinning the agent itself as renewer_delegate_pk must fail closed (§9.2).
        let self_delegate = mint_capability_lease(
            &owner,
            agent_id.0,
            300_000,
            true,
            300_000,
            Some(agent_id.0),
            digest,
        );
        let self_win = self_delegate.anchor_local(5_000).unwrap();
        let self_ctx = LeaseCheckContext {
            window: &self_win,
            ..ctx
        };
        assert_eq!(
            verify_leased_agent_delegation(
                &table,
                &binding,
                &delegation,
                "world-1",
                1_200,
                &self_delegate,
                &self_ctx,
            ),
            Err(LeasePolicyError::DelegateNotAuthorized)
        );
    }
}
