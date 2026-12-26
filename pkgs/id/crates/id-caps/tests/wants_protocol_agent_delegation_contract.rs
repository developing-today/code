//! Contract tests for `id_caps::agent_delegation` against `WANTS_PROTOCOL.md`.
//!
//! `pkgs/id/crates/id-caps/src/agent_delegation.rs` currently has 0 mentions in
//! `WANTS_PROTOCOL.md`; this file-disjoint integration test suite locks down its
//! authoritative offline-verifiable delegation, renewal, refusal-code, audit-event,
//! and hosted-edge authorization contracts:
//! - Lifetime bounds (`900..=14_400` s, default `3_600` s) and `DELEGATION_DEPTH == 1`.
//! - `RoleBinding::bind` / `verify_signature` and `AgentId` key/hex round-trips.
//! - `Delegation::issue` attenuation, owner-only `Delegation::renew`, and SHA-256 `proof_ref`.
//! - `verify_join` grant and refusal invariants (no delegation, expiry, redelegation,
//!   mismatches, tampered signatures).
//! - All 16 stable `DelegationRefusal::code()` strings and `verify_join_audited` events.
//! - `EdgeScopes::parse` and `authorize_edge` (transport token never mints authority).

#![forbid(unsafe_code)]

use ed25519_dalek::SigningKey;
use id_caps::abuse_terms::AbuseTerms;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes,
    MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
    verify_join_audited,
};
use id_caps::world_scopes::WorldScopes;

const BASE_NOW: u64 = 1_700_000_000;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_fixture() -> Result<(SigningKey, SigningKey, RoleBinding), String> {
    let owner = key(7);
    let agent = key(9);
    let role = Role::new(
        "archivist",
        WorldScopes::GUEST,
        vec!["atlas".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .map_err(|err| format!("fixture role failed: {err:?}"))?;
    let binding = RoleBinding::bind(
        &owner,
        "atlas",
        &role,
        AgentId::from_verifying_key(&agent.verifying_key()),
    )
    .map_err(|err| format!("fixture binding failed: {err:?}"))?;
    Ok((owner, agent, binding))
}

#[test]
fn lifetime_and_depth_constants_and_role_bounds() -> Result<(), String> {
    if DEFAULT_LIFETIME_SECS != 3_600
        || MIN_LIFETIME_SECS != 900
        || MAX_LIFETIME_SECS != 14_400
        || DELEGATION_DEPTH != 1
    {
        return Err("agent_delegation lifetime or depth constants drifted".to_owned());
    }

    for valid_lifetime in [MIN_LIFETIME_SECS, DEFAULT_LIFETIME_SECS, MAX_LIFETIME_SECS] {
        let role = Role::new(
            "scout",
            WorldScopes::JOIN,
            vec!["atlas".to_owned(), "harbor".to_owned()],
            valid_lifetime,
        )
        .map_err(|err| format!("valid lifetime {valid_lifetime} rejected: {err:?}"))?;
        if !role.applies_to("atlas") || !role.applies_to("harbor") || role.applies_to("other") {
            return Err(format!("Role::applies_to mismatch for {:?}", role.worlds));
        }
    }

    for bad_lifetime in [0, MIN_LIFETIME_SECS - 1, MAX_LIFETIME_SECS + 1] {
        let res = Role::new(
            "scout",
            WorldScopes::JOIN,
            vec!["atlas".to_owned()],
            bad_lifetime,
        );
        if res != Err(DelegationRefusal::LifetimeOutOfBounds) {
            return Err(format!(
                "expected LifetimeOutOfBounds for {bad_lifetime}, got {res:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn role_binding_signature_and_world_enforcement() -> Result<(), String> {
    let owner = key(11);
    let agent = key(13);
    let agent_id = AgentId::from_verifying_key(&agent.verifying_key());

    let hex = agent_id.to_hex();
    if hex.len() != 64 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(format!("AgentId::to_hex invalid: {hex:?}"));
    }
    let vk = agent_id
        .verifying_key()
        .map_err(|err| format!("valid AgentId verifying_key failed: {err:?}"))?;
    if vk.to_bytes() != agent_id.0 {
        return Err("AgentId verifying_key round-trip mismatch".to_owned());
    }

    let role = Role::new(
        "archivist",
        WorldScopes::GUEST,
        vec!["atlas".to_owned()],
        DEFAULT_LIFETIME_SECS,
    )
    .map_err(|err| format!("Role::new failed: {err:?}"))?;

    let wrong_world = RoleBinding::bind(&owner, "other-world", &role, agent_id);
    if wrong_world != Err(DelegationRefusal::RoleNotInWorld) {
        return Err(format!(
            "expected RoleNotInWorld for unbound world, got {wrong_world:?}"
        ));
    }

    let binding = RoleBinding::bind(&owner, "atlas", &role, agent_id)
        .map_err(|err| format!("RoleBinding::bind failed: {err:?}"))?;
    binding
        .verify_signature()
        .map_err(|err| format!("untampered binding failed verify_signature: {err:?}"))?;

    let mut tampered = binding;
    tampered.role = "moderator".to_owned();
    if tampered.verify_signature() != Err(DelegationRefusal::BadBindingSignature) {
        return Err("tampered RoleBinding must fail with BadBindingSignature".to_owned());
    }
    Ok(())
}

#[test]
fn delegation_issue_attenuation_renewal_and_proof_ref() -> Result<(), String> {
    let (owner, agent, binding) = make_fixture()?;
    let outsider = key(42);

    if Delegation::issue(
        &outsider,
        &binding,
        WorldScopes::JOIN,
        BASE_NOW,
        DEFAULT_LIFETIME_SECS,
    ) != Err(DelegationRefusal::NotOwner)
    {
        return Err("non-owner Delegation::issue must fail with NotOwner".to_owned());
    }

    if Delegation::issue(
        &owner,
        &binding,
        WorldScopes::ALL,
        BASE_NOW,
        DEFAULT_LIFETIME_SECS,
    ) != Err(DelegationRefusal::WidenedBeyondCeiling)
    {
        return Err("widened Delegation::issue must fail with WidenedBeyondCeiling".to_owned());
    }

    if Delegation::issue(
        &owner,
        &binding,
        WorldScopes::JOIN,
        BASE_NOW,
        MIN_LIFETIME_SECS - 1,
    ) != Err(DelegationRefusal::LifetimeOutOfBounds)
    {
        return Err("sub-min lifetime Delegation::issue must fail".to_owned());
    }

    let delegation = Delegation::issue(
        &owner,
        &binding,
        WorldScopes::JOIN,
        BASE_NOW,
        DEFAULT_LIFETIME_SECS,
    )
    .map_err(|err| format!("valid Delegation::issue failed: {err:?}"))?;

    if delegation.depth != DELEGATION_DEPTH
        || delegation.issued_at != BASE_NOW
        || delegation.expires_at != BASE_NOW + DEFAULT_LIFETIME_SECS
    {
        return Err(format!("unexpected delegation fields: {delegation:?}"));
    }

    let proof = delegation.proof_ref();
    if proof.len() != 64
        || !proof
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(format!(
            "proof_ref must be 64 lowercase hex chars, got {proof:?}"
        ));
    }
    if delegation.proof_ref() != proof {
        return Err("proof_ref must be deterministic".to_owned());
    }

    if delegation.renew(&binding, &agent, BASE_NOW + 60, DEFAULT_LIFETIME_SECS)
        != Err(DelegationRefusal::NotOwner)
    {
        return Err("agent self-renewal must fail with NotOwner".to_owned());
    }
    if delegation.renew(&binding, &outsider, BASE_NOW + 60, DEFAULT_LIFETIME_SECS)
        != Err(DelegationRefusal::NotOwner)
    {
        return Err("outsider renewal must fail with NotOwner".to_owned());
    }

    let renewed = delegation
        .renew(&binding, &owner, BASE_NOW + 600, MAX_LIFETIME_SECS)
        .map_err(|err| format!("owner renewal failed: {err:?}"))?;
    if renewed.expires_at != BASE_NOW + 600 + MAX_LIFETIME_SECS
        || renewed.scopes != delegation.scopes
        || renewed.proof_ref() == proof
    {
        return Err("renewed delegation did not advance expiry or proof_ref".to_owned());
    }
    Ok(())
}

#[test]
fn verify_join_and_refusal_precedence() -> Result<(), String> {
    let (owner, _agent, binding) = make_fixture()?;
    let delegation = Delegation::issue(
        &owner,
        &binding,
        WorldScopes::JOIN,
        BASE_NOW,
        DEFAULT_LIFETIME_SECS,
    )
    .map_err(|err| format!("issue failed: {err:?}"))?;

    let grant = verify_join(&binding, Some(&delegation), "atlas", BASE_NOW + 10)
        .map_err(|err| format!("valid verify_join failed: {err:?}"))?;
    if grant.agent != binding.agent
        || grant.owner != binding.owner
        || grant.world != "atlas"
        || grant.role != "archivist"
        || grant.scopes != WorldScopes::JOIN
        || grant.expires_at != delegation.expires_at
        || grant.proof_ref != delegation.proof_ref()
        || grant.abuse_terms != AbuseTerms::default()
    {
        return Err(format!("unexpected JoinGrant: {grant:?}"));
    }

    if verify_join(&binding, None, "atlas", BASE_NOW + 10) != Err(DelegationRefusal::NoDelegation) {
        return Err("missing delegation must fail with NoDelegation".to_owned());
    }
    if verify_join(&binding, Some(&delegation), "atlas", delegation.expires_at)
        != Err(DelegationRefusal::Expired)
    {
        return Err("now == expires_at must fail with Expired".to_owned());
    }
    if verify_join(&binding, Some(&delegation), "other-world", BASE_NOW + 10)
        != Err(DelegationRefusal::WorldMismatch)
    {
        return Err("world mismatch must fail with WorldMismatch".to_owned());
    }

    let mut redeg = delegation.clone();
    redeg.depth = 2;
    if verify_join(&binding, Some(&redeg), "atlas", BASE_NOW + 10)
        != Err(DelegationRefusal::Redelegated)
    {
        return Err("depth != 1 must fail with Redelegated".to_owned());
    }

    let mut bad_issuer = delegation.clone();
    bad_issuer.issuer = key(99).verifying_key().to_bytes();
    if verify_join(&binding, Some(&bad_issuer), "atlas", BASE_NOW + 10)
        != Err(DelegationRefusal::IssuerNotOwner)
    {
        return Err("issuer != owner must fail with IssuerNotOwner".to_owned());
    }

    let mut bad_role = delegation.clone();
    bad_role.role = "other-role".to_owned();
    if verify_join(&binding, Some(&bad_role), "atlas", BASE_NOW + 10)
        != Err(DelegationRefusal::RoleMismatch)
    {
        return Err("role mismatch must fail with RoleMismatch".to_owned());
    }

    let mut bad_agent = delegation.clone();
    bad_agent.agent = AgentId::from_verifying_key(&key(88).verifying_key());
    if verify_join(&binding, Some(&bad_agent), "atlas", BASE_NOW + 10)
        != Err(DelegationRefusal::AgentMismatch)
    {
        return Err("agent mismatch must fail with AgentMismatch".to_owned());
    }

    let mut bad_sig = delegation;
    bad_sig.signature[0] ^= 0xff;
    if verify_join(&binding, Some(&bad_sig), "atlas", BASE_NOW + 10)
        != Err(DelegationRefusal::BadDelegationSignature)
    {
        return Err("corrupted signature must fail with BadDelegationSignature".to_owned());
    }
    Ok(())
}

#[test]
fn verify_join_audited_and_refusal_code_stability() -> Result<(), String> {
    let all_codes = [
        (DelegationRefusal::BadKey, "bad_key"),
        (
            DelegationRefusal::BadBindingSignature,
            "bad_binding_signature",
        ),
        (
            DelegationRefusal::BadDelegationSignature,
            "bad_delegation_signature",
        ),
        (DelegationRefusal::NotOwner, "not_owner"),
        (DelegationRefusal::IssuerNotOwner, "issuer_not_owner"),
        (DelegationRefusal::RoleNotInWorld, "role_not_in_world"),
        (DelegationRefusal::WorldMismatch, "world_mismatch"),
        (DelegationRefusal::RoleMismatch, "role_mismatch"),
        (DelegationRefusal::AgentMismatch, "agent_mismatch"),
        (DelegationRefusal::NoDelegation, "no_delegation"),
        (DelegationRefusal::Expired, "expired"),
        (
            DelegationRefusal::WidenedBeyondCeiling,
            "widened_beyond_ceiling",
        ),
        (DelegationRefusal::Redelegated, "redelegated"),
        (
            DelegationRefusal::LifetimeOutOfBounds,
            "lifetime_out_of_bounds",
        ),
        (DelegationRefusal::NoRoleBinding, "no_role_binding"),
        (DelegationRefusal::BadEdgeScopes, "bad_edge_scopes"),
    ];
    for (variant, expected) in all_codes {
        if variant.code() != expected {
            return Err(format!(
                "{variant:?}.code() = {:?}, expected {expected:?}",
                variant.code()
            ));
        }
    }

    let (owner, _agent, binding) = make_fixture()?;
    let delegation = Delegation::issue(
        &owner,
        &binding,
        WorldScopes::JOIN,
        BASE_NOW,
        DEFAULT_LIFETIME_SECS,
    )
    .map_err(|err| format!("issue failed: {err:?}"))?;

    let (ok_res, ok_event) =
        verify_join_audited(&binding, Some(&delegation), "atlas", BASE_NOW + 1);
    if ok_res.is_err()
        || ok_event.tool != "world.join"
        || ok_event.outcome != "granted"
        || ok_event.proof_ref.as_deref() != Some(delegation.proof_ref().as_str())
    {
        return Err(format!("unexpected granted audit event: {ok_event:?}"));
    }

    let (no_del_res, no_del_event) = verify_join_audited(&binding, None, "atlas", BASE_NOW + 1);
    if no_del_res != Err(DelegationRefusal::NoDelegation)
        || no_del_event.tool != "world.join"
        || no_del_event.outcome != "refused:no_delegation"
        || no_del_event.proof_ref.is_some()
    {
        return Err(format!(
            "unexpected no_delegation audit event: {no_del_event:?}"
        ));
    }

    let (exp_res, exp_event) =
        verify_join_audited(&binding, Some(&delegation), "atlas", delegation.expires_at);
    if exp_res != Err(DelegationRefusal::Expired)
        || exp_event.outcome != "refused:expired"
        || exp_event.proof_ref.as_deref() != Some(delegation.proof_ref().as_str())
    {
        return Err(format!("unexpected expired audit event: {exp_event:?}"));
    }
    Ok(())
}

#[test]
fn hosted_edge_scope_parsing_and_authorize_edge() -> Result<(), String> {
    let parsed = EdgeScopes::parse("world:atlas role:archivist")
        .map_err(|err| format!("valid EdgeScopes::parse failed: {err:?}"))?;
    if parsed.world != "atlas" || parsed.role != "archivist" {
        return Err(format!("unexpected EdgeScopes: {parsed:?}"));
    }
    let reversed = EdgeScopes::parse("role:archivist world:atlas")
        .map_err(|err| format!("reversed EdgeScopes::parse failed: {err:?}"))?;
    if reversed != parsed {
        return Err("EdgeScopes::parse must accept either token order".to_owned());
    }

    for invalid in [
        "",
        "world:atlas",
        "role:archivist",
        "world: role:archivist",
        "world:atlas role:",
        "world:atlas role:archivist extra:token",
    ] {
        if EdgeScopes::parse(invalid) != Err(DelegationRefusal::BadEdgeScopes) {
            return Err(format!(
                "invalid scope {invalid:?} must return BadEdgeScopes"
            ));
        }
    }

    let (owner, _agent, binding) = make_fixture()?;
    let delegation = Delegation::issue(
        &owner,
        &binding,
        WorldScopes::JOIN,
        BASE_NOW,
        DEFAULT_LIFETIME_SECS,
    )
    .map_err(|err| format!("issue failed: {err:?}"))?;

    if authorize_edge(&parsed, None, Some(&delegation), BASE_NOW + 1)
        != Err(DelegationRefusal::NoRoleBinding)
    {
        return Err("missing binding on edge must fail with NoRoleBinding".to_owned());
    }

    let wrong_edge = EdgeScopes::parse("world:atlas role:other")
        .map_err(|err| format!("parse failed: {err:?}"))?;
    if authorize_edge(&wrong_edge, Some(&binding), Some(&delegation), BASE_NOW + 1)
        != Err(DelegationRefusal::BadEdgeScopes)
    {
        return Err("mismatched edge role must fail with BadEdgeScopes".to_owned());
    }

    let grant = authorize_edge(&parsed, Some(&binding), Some(&delegation), BASE_NOW + 1)
        .map_err(|err| format!("valid authorize_edge failed: {err:?}"))?;
    if grant.world != "atlas" || grant.role != "archivist" || grant.scopes != WorldScopes::JOIN {
        return Err(format!("unexpected edge JoinGrant: {grant:?}"));
    }
    Ok(())
}
