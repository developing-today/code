#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `agent_delegation`, `role_config`,
//! and `world_scopes` (Refs #20785, Refs #4403).

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes, MAX_LIFETIME_SECS,
    MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join, verify_join_audited,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::world_caps::MAX_NAME_BYTES;
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn recognized_scope_strategy() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized WorldScopes bits", WorldScopes::from_bits)
}

fn non_empty_token_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,20}"
}

fn key_bytes_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn valid_role_def(
    name: String,
    ceiling: WorldScopes,
    lifetime_min_secs: u64,
    lifetime_max_secs: u64,
    every_secs: Option<u64>,
) -> RoleDefinition {
    RoleDefinition {
        name,
        ceiling,
        lifetime_min_secs,
        lifetime_max_secs,
        quota_class: QuotaClass {
            budget: Quota {
                frames: 1_000,
                tool_calls: 1_000,
                program_invocations: 100,
            },
            replenishment: every_secs.map(|secs| Replenishment {
                every_secs: secs,
                amount: Quota {
                    frames: 100,
                    tool_calls: 100,
                    program_invocations: 10,
                },
            }),
        },
        review: ReviewPolicy {
            queue_above_ceiling: false,
            digest_every_refusals: 5,
        },
        powers: WorldPowers::EMPTY,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// 1. WorldScopes lattice, implication closure, bit validation, and wire-name round-trip.
    #[test]
    fn world_scopes_lattice_implication_and_wire_name_roundtrip(raw in any::<u8>()) {
        let recognized = WorldScopes::from_bits(raw);
        let unrecognized_mask = !WorldScopes::all_recognized().bits();
        if raw & unrecognized_mask == 0 {
            let scopes = recognized.expect("all recognized bits must parse");
            prop_assert_eq!(scopes.bits(), raw);

            let wire_names: Vec<&'static str> = scopes.names().collect();
            let roundtripped = WorldScopes::from_names(wire_names);
            prop_assert_eq!(roundtripped, Some(scopes));

            // Implication closure is idempotent and monotonic, and CHAT implies HISTORY.
            let implied = scopes.implied();
            prop_assert_eq!(implied.implied(), implied);
            prop_assert!(implied.contains(scopes));
            prop_assert_eq!(
                implied.contains(WorldScopes::HISTORY),
                scopes.contains(WorldScopes::HISTORY) || scopes.contains(WorldScopes::CHAT)
            );
            prop_assert_eq!(scopes.reads_chat(), implied.contains(WorldScopes::HISTORY));
        } else {
            prop_assert!(recognized.is_none());
        }

        // Participant ALL set must never carry admin authority bits.
        prop_assert!(!WorldScopes::ALL.has_admin_authority());
        prop_assert!(WorldScopes::all_recognized().has_admin_authority());
    }

    /// 2. WorldScopes::attenuate requires DELEGATE, JOIN, and implied-subset containment.
    #[test]
    fn world_scopes_attenuate_requires_delegate_join_and_implied_subset(
        parent in recognized_scope_strategy(),
        requested in recognized_scope_strategy(),
    ) {
        let expected_ok = parent.contains(WorldScopes::DELEGATE)
            && requested.contains(WorldScopes::JOIN)
            && parent.implied().contains(requested);

        match parent.attenuate(requested) {
            Some(attenuated) => {
                prop_assert!(expected_ok);
                prop_assert_eq!(attenuated, requested);
                // Admin authority bits can never be minted if parent lacked them.
                if !parent.is_builder() {
                    prop_assert!(!attenuated.is_builder());
                }
                if !parent.is_moderator() {
                    prop_assert!(!attenuated.is_moderator());
                }
            }
            None => {
                prop_assert!(!expected_ok);
            }
        }
    }

    /// 3. WorldScopes::from_role presets stay valid and align with starter_roles().
    #[test]
    fn world_scopes_from_role_presets_align_with_starter_roles(
        unknown in "unknown_[a-z0-9]{1,12}",
    ) {
        prop_assert!(WorldScopes::from_role(&unknown).is_none());
        for &role_name in WorldScopes::ROLES {
            let scopes = WorldScopes::from_role(role_name).expect("known role preset");
            prop_assert!(scopes.contains(WorldScopes::JOIN));
            prop_assert_eq!(WorldScopes::from_bits(scopes.bits()), Some(scopes));
        }

        let starters = starter_roles();
        prop_assert_eq!(starters.len(), 3);
        for def in &starters {
            prop_assert!(def.validate().is_ok());
            prop_assert_eq!(def.powers, WorldPowers::EMPTY);
            if def.name == "observer" {
                prop_assert_eq!(Some(def.ceiling), WorldScopes::from_role("observer"));
            } else {
                prop_assert_eq!(def.ceiling, WorldScopes::GUEST);
            }
        }
    }

    /// 4. RoleDefinition validation enforces name, lifetime, replenishment, and ceiling-bit bounds.
    #[test]
    fn role_definition_validation_boundaries_and_serde_roundtrip(
        name in non_empty_token_strategy(),
        ceiling in recognized_scope_strategy(),
        a in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        b in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        every_secs in 1u64..=86_400,
        bad_low in 0u64..MIN_LIFETIME_SECS,
    ) {
        let (min_s, max_s) = if a <= b { (a, b) } else { (b, a) };
        let valid = valid_role_def(name.clone(), ceiling, min_s, max_s, Some(every_secs));
        prop_assert!(valid.validate().is_ok());
        prop_assert!(valid.lifetime_within_bounds(min_s));
        prop_assert!(valid.lifetime_within_bounds(max_s));
        if min_s > 0 {
            prop_assert!(!valid.lifetime_within_bounds(min_s - 1));
        }

        let json = serde_json::to_string(&valid).expect("serialize RoleDefinition");
        let parsed: RoleDefinition = serde_json::from_str(&json).expect("deserialize RoleDefinition");
        prop_assert_eq!(parsed, valid.clone());

        // Empty and oversized names fail with BadName.
        let mut empty_name = valid.clone();
        empty_name.name.clear();
        prop_assert_eq!(empty_name.validate(), Err(RoleConfigError::BadName));

        let mut long_name = valid.clone();
        long_name.name = "a".repeat(MAX_NAME_BYTES + 1);
        prop_assert_eq!(long_name.validate(), Err(RoleConfigError::BadName));

        // Out-of-bounds lifetime fails with BadLifetimeBounds.
        let mut bad_lt = valid.clone();
        bad_lt.lifetime_min_secs = bad_low;
        prop_assert_eq!(bad_lt.validate(), Err(RoleConfigError::BadLifetimeBounds));

        if min_s < max_s {
            let mut inverted = valid.clone();
            inverted.lifetime_min_secs = max_s;
            inverted.lifetime_max_secs = min_s;
            prop_assert_eq!(inverted.validate(), Err(RoleConfigError::BadLifetimeBounds));
        }

        // Zero replenishment cadence fails with BadReplenishment.
        let bad_rep = valid_role_def(name, ceiling, min_s, max_s, Some(0));
        prop_assert_eq!(bad_rep.validate(), Err(RoleConfigError::BadReplenishment));

        // Unrecognized ceiling bit (bit 7 = 0x80) deserialized via JSON fails with BadCeilingBits.
        let mut val = serde_json::to_value(&valid).expect("to_value");
        val["ceiling"] = serde_json::json!(0x80u8);
        let bad_ceiling: RoleDefinition = serde_json::from_value(val).expect("deserialize bad ceiling");
        prop_assert_eq!(bad_ceiling.validate(), Err(RoleConfigError::BadCeilingBits));
    }

    /// 5. RoleRegistry upsert versions monotonically and audits both successes and refusals.
    #[test]
    fn role_registry_upsert_version_monotonicity_and_audit_refusals(
        world in non_empty_token_strategy(),
        role_name in non_empty_token_strategy(),
        ceilings in prop::collection::vec(recognized_scope_strategy(), 1..=6),
        now in 1_000u64..1_000_000,
    ) {
        let mut reg = RoleRegistry::new(&world);
        prop_assert_eq!(reg.world(), world.as_str());

        for (idx, ceiling) in ceilings.iter().enumerate() {
            let def = valid_role_def(
                role_name.clone(),
                *ceiling,
                MIN_LIFETIME_SECS,
                MAX_LIFETIME_SECS,
                None,
            );
            let outcome = reg.upsert(def, "owner-1", now.saturating_add(idx as u64));
            prop_assert!(outcome.decision.is_ok());
            let expected_kind = if idx == 0 { EVENT_ROLE_CREATE } else { EVENT_ROLE_EDIT };
            prop_assert_eq!(outcome.event.kind, expected_kind);
            prop_assert_eq!(outcome.event.outcome.as_str(), "executed");

            let rec = reg.record(&role_name).expect("role record present");
            prop_assert_eq!(rec.version, (idx as u64) + 1);
            prop_assert_eq!(rec.definition.ceiling, *ceiling);
        }

        let prev_version = reg.record(&role_name).expect("record").version;
        let bad_def = valid_role_def(
            role_name.clone(),
            WorldScopes::JOIN,
            MIN_LIFETIME_SECS,
            MAX_LIFETIME_SECS,
            Some(0),
        );
        let refused = reg.upsert(bad_def, "owner-1", now.saturating_add(100));
        prop_assert_eq!(refused.decision, Err(RoleConfigError::BadReplenishment));
        prop_assert_eq!(refused.event.kind, EVENT_ROLE_EDIT);
        prop_assert_eq!(refused.event.outcome.as_str(), "refused:bad_replenishment");
        prop_assert_eq!(reg.record(&role_name).expect("record").version, prev_version);
        prop_assert_eq!(reg.events().len(), ceilings.len() + 1);
    }

    /// 6. RoleRegistry grant/revoke lifecycle preserves enumerability and exact refusal codes.
    #[test]
    fn role_registry_grant_revoke_lifecycle_and_duplicate_refusal(
        world in non_empty_token_strategy(),
        role_name in non_empty_token_strategy(),
        agent_bytes in key_bytes_strategy(),
        now in 1_000u64..1_000_000,
    ) {
        let mut reg = RoleRegistry::new(&world);
        let agent = AgentId(agent_bytes);

        // Granting an unknown role fails with UnknownRole.
        let r0 = reg.grant(&role_name, agent, "owner-1", now);
        prop_assert_eq!(r0.decision, Err(RoleConfigError::UnknownRole));
        prop_assert_eq!(r0.event.kind, EVENT_ROLE_GRANT);
        prop_assert_eq!(r0.event.outcome.as_str(), "refused:unknown_role");

        // Register role, then grant once.
        let def = valid_role_def(
            role_name.clone(),
            WorldScopes::GUEST,
            MIN_LIFETIME_SECS,
            MAX_LIFETIME_SECS,
            None,
        );
        prop_assert!(reg.upsert(def, "owner-1", now).decision.is_ok());

        let r1 = reg.grant(&role_name, agent, "owner-1", now + 1);
        prop_assert!(r1.decision.is_ok());
        prop_assert_eq!(reg.list_grants().len(), 1);
        prop_assert_eq!(reg.list_grants()[0].agent, agent);

        // Duplicate grant fails with AlreadyGranted.
        let r2 = reg.grant(&role_name, agent, "owner-1", now + 2);
        prop_assert_eq!(r2.decision, Err(RoleConfigError::AlreadyGranted));
        prop_assert_eq!(r2.event.outcome.as_str(), "refused:already_granted");
        prop_assert_eq!(reg.list_grants().len(), 1);

        // Revoke succeeds and clears grant; second revoke fails with UnknownGrant.
        let r3 = reg.revoke(&role_name, agent, "owner-1", now + 3);
        prop_assert!(r3.decision.is_ok());
        prop_assert_eq!(r3.event.kind, EVENT_ROLE_REVOKE);
        prop_assert!(reg.list_grants().is_empty());

        let r4 = reg.revoke(&role_name, agent, "owner-1", now + 4);
        prop_assert_eq!(r4.decision, Err(RoleConfigError::UnknownGrant));
        prop_assert_eq!(r4.event.outcome.as_str(), "refused:unknown_grant");
        prop_assert_eq!(reg.events().len(), 6);
    }

    /// 7. RoleDefinition -> RoleBinding -> Delegation enforces implied-ceiling attenuation and expiry.
    #[test]
    fn role_def_to_delegation_attenuation_and_join_grant(
        world in non_empty_token_strategy(),
        role_name in non_empty_token_strategy(),
        ceiling in recognized_scope_strategy(),
        requested in recognized_scope_strategy(),
        lifetime_secs in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        now in 1_000u64..10_000_000,
        owner_seed in key_bytes_strategy(),
        agent_seed in key_bytes_strategy(),
    ) {
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let def = valid_role_def(role_name.clone(), ceiling, MIN_LIFETIME_SECS, lifetime_secs, None);
        prop_assert!(def.validate().is_ok());

        let role = Role::new(&def.name, def.ceiling, vec![world.clone()], lifetime_secs)
            .expect("valid Role");
        let binding = RoleBinding::bind(&owner_key, &world, &role, agent_id)
            .expect("bind in listed world");

        let within_ceiling = ceiling.implied().contains(requested);
        let issued = Delegation::issue(&owner_key, &binding, requested, now, lifetime_secs);

        if within_ceiling {
            let del = issued.expect("scopes within implied ceiling must issue");
            prop_assert_eq!(del.depth, DELEGATION_DEPTH);
            prop_assert_eq!(del.expires_at, now.saturating_add(lifetime_secs));

            // Before expiry: granted and audited.
            let (res_ok, ev_ok) = verify_join_audited(&binding, Some(&del), &world, now);
            let grant = res_ok.expect("valid before expiry");
            prop_assert_eq!(grant.scopes, requested);
            prop_assert_eq!(grant.proof_ref, del.proof_ref());
            prop_assert_eq!(ev_ok.outcome.as_str(), "granted");
            let expected_proof_ref = del.proof_ref();
            prop_assert_eq!(ev_ok.proof_ref.as_deref(), Some(expected_proof_ref.as_str()));

            // At or after expiry: refused with Expired and audited.
            let (res_exp, ev_exp) = verify_join_audited(&binding, Some(&del), &world, del.expires_at);
            prop_assert_eq!(res_exp, Err(DelegationRefusal::Expired));
            prop_assert_eq!(ev_exp.outcome.as_str(), "refused:expired");
        } else {
            prop_assert_eq!(issued, Err(DelegationRefusal::WidenedBeyondCeiling));
        }
    }

    /// 8. Signature tampering, depth != 1, and non-owner renewal are always refused.
    #[test]
    fn delegation_tamper_depth_and_non_owner_renewal_refused(
        world in non_empty_token_strategy(),
        role_name in non_empty_token_strategy(),
        owner_seed in key_bytes_strategy(),
        other_seed in key_bytes_strategy(),
        agent_seed in key_bytes_strategy(),
        sig_byte_idx in 0usize..64,
        bad_depth in any::<u8>().prop_filter("not depth 1", |d| *d != DELEGATION_DEPTH),
        now in 1_000u64..10_000_000,
    ) {
        prop_assume!(owner_seed != other_seed);
        let owner_key = SigningKey::from_bytes(&owner_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let agent_key = SigningKey::from_bytes(&agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent_key.verifying_key());

        let role = Role::new(&role_name, WorldScopes::GUEST, vec![world.clone()], MIN_LIFETIME_SECS)
            .expect("valid Role");
        let binding = RoleBinding::bind(&owner_key, &world, &role, agent_id).expect("bind");
        let del = Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, now, MIN_LIFETIME_SECS)
            .expect("issue");

        // Tampered binding signature -> BadBindingSignature.
        let mut bad_binding = binding.clone();
        bad_binding.signature[sig_byte_idx] ^= 0x01;
        prop_assert_eq!(
            verify_join(&bad_binding, Some(&del), &world, now),
            Err(DelegationRefusal::BadBindingSignature)
        );

        // Tampered delegation signature -> BadDelegationSignature.
        let mut bad_del = del.clone();
        bad_del.signature[sig_byte_idx] ^= 0x01;
        prop_assert_eq!(
            verify_join(&binding, Some(&bad_del), &world, now),
            Err(DelegationRefusal::BadDelegationSignature)
        );

        // Depth != 1 -> Redelegated.
        let mut re_del = del.clone();
        re_del.depth = bad_depth;
        prop_assert_eq!(
            verify_join(&binding, Some(&re_del), &world, now),
            Err(DelegationRefusal::Redelegated)
        );

        // Non-owner renewal -> NotOwner.
        prop_assert_eq!(
            del.renew(&binding, &other_key, now + 10, MIN_LIFETIME_SECS),
            Err(DelegationRefusal::NotOwner)
        );

        // Owner renewal preserves scopes and advances expires_at.
        let renewed = del
            .renew(&binding, &owner_key, now + 10, MAX_LIFETIME_SECS)
            .expect("owner renewal succeeds");
        prop_assert_eq!(renewed.scopes, del.scopes);
        prop_assert_eq!(renewed.expires_at, (now + 10).saturating_add(MAX_LIFETIME_SECS));
        prop_assert!(verify_join(&binding, Some(&renewed), &world, now + 10).is_ok());
    }

    /// 9. Cross-world, cross-role, cross-agent, cross-issuer, and missing delegations are refused.
    #[test]
    fn delegation_cross_entity_isolation_enforced(
        world_a in non_empty_token_strategy(),
        world_b in non_empty_token_strategy(),
        role_a in non_empty_token_strategy(),
        role_b in non_empty_token_strategy(),
        owner_seed in key_bytes_strategy(),
        agent_a_seed in key_bytes_strategy(),
        agent_b_seed in key_bytes_strategy(),
        now in 1_000u64..10_000_000,
    ) {
        prop_assume!(world_a != world_b);
        prop_assume!(role_a != role_b);
        prop_assume!(agent_a_seed != agent_b_seed);

        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_a = AgentId::from_verifying_key(&SigningKey::from_bytes(&agent_a_seed).verifying_key());
        let agent_b = AgentId::from_verifying_key(&SigningKey::from_bytes(&agent_b_seed).verifying_key());

        let role = Role::new(&role_a, WorldScopes::GUEST, vec![world_a.clone()], MIN_LIFETIME_SECS)
            .expect("valid role");
        // Binding to unlisted world fails with RoleNotInWorld.
        prop_assert_eq!(
            RoleBinding::bind(&owner_key, &world_b, &role, agent_a),
            Err(DelegationRefusal::RoleNotInWorld)
        );

        let binding = RoleBinding::bind(&owner_key, &world_a, &role, agent_a).expect("bind");
        let del = Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, now, MIN_LIFETIME_SECS)
            .expect("issue");

        // Missing delegation -> NoDelegation.
        prop_assert_eq!(
            verify_join(&binding, None, &world_a, now),
            Err(DelegationRefusal::NoDelegation)
        );

        // Wrong target world -> WorldMismatch.
        prop_assert_eq!(
            verify_join(&binding, Some(&del), &world_b, now),
            Err(DelegationRefusal::WorldMismatch)
        );

        // Delegation role mismatch -> RoleMismatch.
        let mut wrong_role = del.clone();
        wrong_role.role = role_b;
        prop_assert_eq!(
            verify_join(&binding, Some(&wrong_role), &world_a, now),
            Err(DelegationRefusal::RoleMismatch)
        );

        // Delegation agent mismatch -> AgentMismatch.
        let mut wrong_agent = del;
        wrong_agent.agent = agent_b;
        prop_assert_eq!(
            verify_join(&binding, Some(&wrong_agent), &world_a, now),
            Err(DelegationRefusal::AgentMismatch)
        );
    }

    /// 10. EdgeScopes::parse and authorize_edge never mint authority without a matching RoleBinding.
    #[test]
    fn edge_scopes_parse_and_authorize_edge_never_mint_authority(
        world in non_empty_token_strategy(),
        other_world in non_empty_token_strategy(),
        role_name in non_empty_token_strategy(),
        owner_seed in key_bytes_strategy(),
        agent_seed in key_bytes_strategy(),
        now in 1_000u64..10_000_000,
    ) {
        prop_assume!(world != other_world);

        // Order-independent parsing of world:<id> role:<name>.
        let fwd = EdgeScopes::parse(&format!("world:{world} role:{role_name}")).expect("forward parse");
        let rev = EdgeScopes::parse(&format!("role:{role_name} world:{world}")).expect("reverse parse");
        prop_assert_eq!(&fwd, &rev);
        prop_assert_eq!(fwd.world.as_str(), world.as_str());
        prop_assert_eq!(fwd.role.as_str(), role_name.as_str());

        // Missing or empty fields or unknown tokens fail with BadEdgeScopes.
        prop_assert_eq!(EdgeScopes::parse(&format!("world:{world}")), Err(DelegationRefusal::BadEdgeScopes));
        prop_assert_eq!(EdgeScopes::parse(&format!("world: role:{role_name}")), Err(DelegationRefusal::BadEdgeScopes));
        prop_assert_eq!(
            EdgeScopes::parse(&format!("world:{world} role:{role_name} extra:1")),
            Err(DelegationRefusal::BadEdgeScopes)
        );

        let owner_key = SigningKey::from_bytes(&owner_seed);
        let agent_id = AgentId::from_verifying_key(&SigningKey::from_bytes(&agent_seed).verifying_key());
        let role = Role::new(&role_name, WorldScopes::GUEST, vec![world.clone()], MIN_LIFETIME_SECS)
            .expect("valid role");
        let binding = RoleBinding::bind(&owner_key, &world, &role, agent_id).expect("bind");
        let del = Delegation::issue(&owner_key, &binding, WorldScopes::JOIN, now, MIN_LIFETIME_SECS)
            .expect("issue");

        // No binding -> NoRoleBinding (transport token alone grants nothing).
        prop_assert_eq!(
            authorize_edge(&fwd, None, Some(&del), now),
            Err(DelegationRefusal::NoRoleBinding)
        );

        // Mismatched world in edge scopes -> BadEdgeScopes.
        let wrong_edge = EdgeScopes::parse(&format!("world:{other_world} role:{role_name}")).expect("parse");
        prop_assert_eq!(
            authorize_edge(&wrong_edge, Some(&binding), Some(&del), now),
            Err(DelegationRefusal::BadEdgeScopes)
        );

        // Matching binding + valid delegation -> JoinGrant.
        let grant = authorize_edge(&fwd, Some(&binding), Some(&del), now)
            .expect("matching binding and delegation succeed");
        prop_assert_eq!(grant.world, world);
        prop_assert_eq!(grant.role, role_name);
        prop_assert_eq!(grant.scopes, WorldScopes::JOIN);
    }
}
