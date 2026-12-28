//! Property-based tests for `cap_state`, `platform_operand`, and `lease_policy` bridges.
//!
//! Run 119 (`060235z`) additive cross-module `proptest` suite (`Refs #20785`, `Refs #4403`).

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{AgentId, Delegation, MIN_LIFETIME_SECS, Role, RoleBinding};
use id_caps::cap_agreement::{SESSION_AGREEMENT_SCHEMA_VERSION, SessionCapabilityAgreement};
use id_caps::cap_expr::{ParamVal, ShortfallNode, ShortfallReason};
use id_caps::cap_state::{
    CAP_STATE_KIND, CAP_STATE_VERSION, CapStateError, CapStateEvent, CapStateOptional,
    first_reason,
};
use id_caps::composition_purity::{CapabilityProfile, CompositionMode};
use id_caps::declaration::{ContractVersion, ProviderIdentity};
use id_caps::lease_policy::{
    LeaseCheckContext, LeasePolicyError, LeasePolicyTable, agent_delegation_scope_digest,
    session_agreement_scope_digest, verify_leased_agent_delegation,
    verify_leased_session_agreement,
};
use id_caps::platform_declaration::{PLATFORM_FORMAT_VERSION, PlatformDeclaration};
use id_caps::platform_operand::{
    Absence, Fallback, OptionalSpecialization, evaluate_on_platform,
};
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_scopes::WorldScopes;
use id_core::jini_lease::{
    LEASE_WIRE_VERSION, LeaseDomain, LeaseFence, LeaseGrant, LeaseId, LeaseToken,
};
use proptest::prelude::*;

fn str_set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn cap_profile(pure: &[&str], impure: &[&str]) -> CapabilityProfile {
    CapabilityProfile {
        pure: str_set(pure),
        impure: str_set(impure),
        certified: true,
    }
}

fn make_platform(name: &str, components: &[&str], offered: &[&str]) -> PlatformDeclaration {
    PlatformDeclaration {
        format_version: PLATFORM_FORMAT_VERSION,
        platform: name.to_owned(),
        identity: ProviderIdentity([5u8; 32]),
        epoch: 1,
        version: ContractVersion { major: 1, minor: 0 },
        issued_at: 0,
        expires_at: None,
        components: components.iter().map(|c| (*c).to_owned()).collect(),
        offered_capabilities: offered.iter().map(|c| (*c).to_owned()).collect(),
        reserved_extensions: Vec::new(),
    }
}

fn mint_lease(
    issuer: &SigningKey,
    domain: LeaseDomain,
    holder_pk: [u8; 32],
    granted_ttl_ms: u64,
    renewable: bool,
    max_renew_ttl_ms: u64,
    renewer_delegate_pk: Option<[u8; 32]>,
    scope_digest: [u8; 32],
    nonce: u64,
) -> Option<LeaseToken> {
    let issuer_pk = issuer.verifying_key().to_bytes();
    let lease_id = LeaseId::derive_deterministic(&issuer_pk, domain, "res://bridge", nonce);
    let grant = LeaseGrant {
        version: LEASE_WIRE_VERSION,
        lease_id,
        domain,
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
    LeaseToken::sign(grant, issuer).ok()
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{1,18}".prop_map(|s| s)
}

fn arb_shortfall_reason() -> impl Strategy<Value = ShortfallReason> {
    prop::sample::select(vec![
        ShortfallReason::NotOfferedByHost,
        ShortfallReason::ParamNarrowingViolation,
        ShortfallReason::DeniedByUser,
    ])
}

proptest! {
    #[test]
    fn cap_state_json_roundtrip_and_accessors(
        hash in "[0-9a-f]{8,32}",
        cap_name in arb_ident(),
        opt_granted_id in arb_ident(),
        opt_denied_id in arb_ident(),
        reason in arb_shortfall_reason(),
        note in "[a-zA-Z0-9 ]{1,24}",
    ) {
        prop_assume!(opt_granted_id != opt_denied_id);

        let mut params = BTreeMap::new();
        params.insert("max_items".to_owned(), ParamVal::Int(42));
        let mut granted = BTreeMap::new();
        granted.insert(cap_name.clone(), params.clone());

        let mut optional = BTreeMap::new();
        optional.insert(
            opt_granted_id.clone(),
            CapStateOptional {
                granted: true,
                reason: None,
                degrade_note: None,
            },
        );
        optional.insert(
            opt_denied_id.clone(),
            CapStateOptional {
                granted: false,
                reason: Some(reason),
                degrade_note: Some(note.clone()),
            },
        );

        let event = CapStateEvent {
            agreement_hash: hash,
            granted,
            kind: CAP_STATE_KIND.to_owned(),
            optional,
            version: CAP_STATE_VERSION,
        };

        let json_res = event.to_json();
        prop_assert!(json_res.is_ok());
        let Ok(json) = json_res else {
            return Ok(());
        };
        let parsed_res = CapStateEvent::from_json(&json);
        prop_assert!(parsed_res.is_ok());
        if let Ok(parsed) = parsed_res {
            prop_assert_eq!(&parsed, &event);
            prop_assert!(parsed.cap_granted(&cap_name));
            prop_assert!(!parsed.cap_granted("nonexistent.cap"));
            prop_assert_eq!(parsed.granted_count(), 1);
            prop_assert_eq!(parsed.optional_count(), 2);
            prop_assert_eq!(parsed.granted_params(&cap_name), Some(&params));
            prop_assert!(parsed.optional_granted(&opt_granted_id));
            prop_assert!(!parsed.optional_granted(&opt_denied_id));
            prop_assert_eq!(parsed.optional_reason(&opt_denied_id), Some(reason));
            prop_assert_eq!(parsed.optional_degrade_note(&opt_denied_id), Some(note.as_str()));
        }
    }

    #[test]
    fn cap_state_rejects_wrong_kind_version_and_inconsistent_optional(
        bad_kind in "[a-z_]{3,12}",
        bad_version in 2u32..100,
        reason in arb_shortfall_reason(),
    ) {
        prop_assume!(bad_kind != CAP_STATE_KIND);

        let wrong_kind = CapStateEvent {
            agreement_hash: "abcd1234".to_owned(),
            granted: BTreeMap::new(),
            kind: bad_kind.clone(),
            optional: BTreeMap::new(),
            version: CAP_STATE_VERSION,
        };
        if let Ok(j) = wrong_kind.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&j),
                Err(CapStateError::WrongKind(k)) if k == bad_kind
            ));
        }

        let wrong_ver = CapStateEvent {
            agreement_hash: "abcd1234".to_owned(),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: BTreeMap::new(),
            version: bad_version,
        };
        if let Ok(j) = wrong_ver.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&j),
                Err(CapStateError::UnsupportedVersion(v)) if v == bad_version
            ));
        }

        let mut bad_opt = BTreeMap::new();
        bad_opt.insert(
            "opt1".to_owned(),
            CapStateOptional {
                granted: true,
                reason: Some(reason),
                degrade_note: None,
            },
        );
        let inconsistent = CapStateEvent {
            agreement_hash: "abcd1234".to_owned(),
            granted: BTreeMap::new(),
            kind: CAP_STATE_KIND.to_owned(),
            optional: bad_opt,
            version: CAP_STATE_VERSION,
        };
        if let Ok(j) = inconsistent.to_json() {
            prop_assert!(matches!(
                CapStateEvent::from_json(&j),
                Err(CapStateError::Json(_))
            ));
        }
    }

    #[test]
    fn cap_state_first_reason_depth_first_order(
        r1 in arb_shortfall_reason(),
        r2 in arb_shortfall_reason(),
    ) {
        let empty = ShortfallNode::AllOfFailed {
            children: Vec::new(),
        };
        prop_assert_eq!(first_reason(&empty), None);

        let nested = ShortfallNode::AllOfFailed {
            children: vec![
                ShortfallNode::AnyOfNoneMatched {
                    attempted: Vec::new(),
                },
                ShortfallNode::PreferNoneMatched {
                    attempted: vec![
                        ShortfallNode::Atom {
                            cap: "cap.first".to_owned(),
                            param: None,
                            reason: r1,
                            detail: "first shortfall".to_owned(),
                        },
                        ShortfallNode::Atom {
                            cap: "cap.second".to_owned(),
                            param: None,
                            reason: r2,
                            detail: "second shortfall".to_owned(),
                        },
                    ],
                },
            ],
        };
        prop_assert_eq!(first_reason(&nested), Some(r1));
    }

    #[test]
    fn platform_operand_backed_vs_degraded_and_required_refusal(
        plat_name in arb_ident(),
        has_component in any::<bool>(),
        offers_cap in any::<bool>(),
        is_required in any::<bool>(),
    ) {
        let comps: Vec<&str> = if has_component { vec!["accel"] } else { Vec::new() };
        let caps: Vec<&str> = if offers_cap { vec!["gpu.compute"] } else { Vec::new() };
        let decl = make_platform(&plat_name, &comps, &caps);
        let parent = cap_profile(&["layout.self"], &[]);
        let child = cap_profile(&["layout.self"], &[]);
        let spec = OptionalSpecialization {
            component: "accel".to_owned(),
            profile: cap_profile(&[], &["gpu.compute"]),
            fallback: if is_required {
                Fallback::Refuse
            } else {
                Fallback::Unspecialized
            },
        };

        let res = evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            &[spec],
            &decl,
            &PROVIDER_REGISTRY,
        );

        if has_component && offers_cap {
            prop_assert!(res.is_ok());
            if let Ok(comp) = res {
                prop_assert_eq!(comp.integrated, vec!["accel".to_owned()]);
                prop_assert!(comp.degraded.is_empty());
            }
        } else if is_required {
            prop_assert!(res.is_err());
            if let Err(err) = res {
                prop_assert_eq!(err.platform.as_str(), plat_name.as_str());
                prop_assert_eq!(err.missing.len(), 1);
                if !has_component {
                    prop_assert_eq!(err.missing[0].why.clone(), Absence::MissingComponent);
                } else {
                    prop_assert!(matches!(err.missing[0].why, Absence::MissingCapabilities(_)));
                }
            }
        } else {
            prop_assert!(res.is_ok());
            if let Ok(comp) = res {
                prop_assert!(comp.integrated.is_empty());
                prop_assert_eq!(comp.degraded.len(), 1);
            }
        }
    }

    #[test]
    fn platform_operand_embed_preserves_parent_and_integrate_unifies(
        plat_name in arb_ident(),
    ) {
        let decl = make_platform(&plat_name, &["accel"], &["gpu.compute"]);
        let parent = cap_profile(&["layout.self"], &[]);
        let child = cap_profile(&["layout.self"], &[]);
        let spec = OptionalSpecialization {
            component: "accel".to_owned(),
            profile: cap_profile(&[], &["gpu.compute"]),
            fallback: Fallback::Unspecialized,
        };

        let emb = evaluate_on_platform(
            CompositionMode::Embed,
            &parent,
            &child,
            std::slice::from_ref(&spec),
            &decl,
            &PROVIDER_REGISTRY,
        );
        let intg = evaluate_on_platform(
            CompositionMode::Integrate,
            &parent,
            &child,
            &[spec],
            &decl,
            &PROVIDER_REGISTRY,
        );
        prop_assert!(emb.is_ok());
        prop_assert!(intg.is_ok());
        if let (Ok(e), Ok(i)) = (emb, intg) {
            prop_assert_eq!(e.integrated, vec!["accel".to_owned()]);
            prop_assert_eq!(i.integrated, vec!["accel".to_owned()]);
            prop_assert!(e.outcome.is_isolated());
            prop_assert!(!e.outcome.parent_effective.all().contains("gpu.compute"));
            prop_assert!(i.outcome.unified.as_ref().is_some_and(|u| u.all().contains("gpu.compute")));
        }
    }

    #[test]
    fn lease_bridge_agent_scope_digest_determinism_and_sensitivity(
        owner_seed in 1u8..60,
        agent_seed in 61u8..120,
        issued_at in 1_000u64..100_000,
    ) {
        let owner = SigningKey::from_bytes(&[owner_seed; 32]);
        let agent = SigningKey::from_bytes(&[agent_seed; 32]);
        let agent_id = AgentId(agent.verifying_key().to_bytes());
        let Ok(role) = Role::new(
            "helper",
            WorldScopes::JOIN,
            vec!["world-a".to_owned(), "world-b".to_owned()],
            MIN_LIFETIME_SECS,
        ) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(b1) = RoleBinding::bind(&owner, "world-a", &role, agent_id) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(b2) = RoleBinding::bind(&owner, "world-b", &role, agent_id) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(d1) = Delegation::issue(&owner, &b1, WorldScopes::JOIN, issued_at, MIN_LIFETIME_SECS) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(d2) = Delegation::issue(&owner, &b2, WorldScopes::JOIN, issued_at, MIN_LIFETIME_SECS) else {
            prop_assert!(false);
            return Ok(());
        };

        let h1 = agent_delegation_scope_digest(&b1, &d1);
        let h1_again = agent_delegation_scope_digest(&b1, &d1);
        let h2 = agent_delegation_scope_digest(&b2, &d2);
        prop_assert_eq!(h1, h1_again);
        prop_assert_ne!(h1, h2);
    }

    #[test]
    fn lease_bridge_agent_delegation_happy_path_and_ttl_ceiling(
        owner_seed in 10u8..40,
        agent_seed in 41u8..80,
        relay_seed in 81u8..120,
        exceed_ttl in any::<bool>(),
    ) {
        let table = LeasePolicyTable::default_policy();
        let owner = SigningKey::from_bytes(&[owner_seed; 32]);
        let agent = SigningKey::from_bytes(&[agent_seed; 32]);
        let relay = SigningKey::from_bytes(&[relay_seed; 32]);
        let agent_id = AgentId(agent.verifying_key().to_bytes());
        let relay_pk = relay.verifying_key().to_bytes();

        let Ok(role) = Role::new(
            "helper",
            WorldScopes::JOIN,
            vec!["world-1".to_owned()],
            MIN_LIFETIME_SECS,
        ) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(binding) = RoleBinding::bind(&owner, "world-1", &role, agent_id) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(delegation) = Delegation::issue(
            &owner,
            &binding,
            WorldScopes::JOIN,
            1_000,
            MIN_LIFETIME_SECS,
        ) else {
            prop_assert!(false);
            return Ok(());
        };
        let digest = agent_delegation_scope_digest(&binding, &delegation);
        let max_ms = MIN_LIFETIME_SECS.saturating_mul(1_000);
        let lease_ttl = if exceed_ttl { max_ms + 1 } else { max_ms.min(60_000) };

        let Some(lease) = mint_lease(
            &owner,
            LeaseDomain::Capability,
            agent_id.0,
            lease_ttl,
            // A grant carrying max_renew_ttl and a renewer delegate is
            // renewable by construction (LeaseGrant::validate refuses
            // the inconsistent non-renewable form).
            true,
            lease_ttl,
            Some(relay_pk),
            digest,
            1,
        ) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(win) = lease.anchor_local(5_000) else {
            prop_assert!(false);
            return Ok(());
        };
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

        let res = verify_leased_agent_delegation(
            &table,
            &binding,
            &delegation,
            "world-1",
            1_005,
            &lease,
            &ctx,
        );
        if exceed_ttl {
            prop_assert!(matches!(
                res,
                Err(LeasePolicyError::LeaseExceedsDelegationLifetime { .. })
            ), "expected LeaseExceedsDelegationLifetime");
        } else {
            prop_assert!(res.is_ok());
        }
    }

    #[test]
    fn lease_bridge_self_delegate_and_mismatch_refusals(
        owner_seed in 121u8..160,
        agent_seed in 161u8..200,
        wrong_byte in 1u8..250,
    ) {
        let table = LeasePolicyTable::default_policy();
        let owner = SigningKey::from_bytes(&[owner_seed; 32]);
        let agent = SigningKey::from_bytes(&[agent_seed; 32]);
        let agent_id = AgentId(agent.verifying_key().to_bytes());
        let Ok(role) = Role::new(
            "helper",
            WorldScopes::JOIN,
            vec!["world-1".to_owned()],
            MIN_LIFETIME_SECS,
        ) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(binding) = RoleBinding::bind(&owner, "world-1", &role, agent_id) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(delegation) = Delegation::issue(
            &owner,
            &binding,
            WorldScopes::JOIN,
            1_000,
            MIN_LIFETIME_SECS,
        ) else {
            prop_assert!(false);
            return Ok(());
        };
        let digest = agent_delegation_scope_digest(&binding, &delegation);
        let fence = LeaseFence::new(1);

        // Self-pinned renewal delegate must be refused
        if let Some(self_del_lease) = mint_lease(
            &owner,
            LeaseDomain::Capability,
            agent_id.0,
            60_000,
            false,
            60_000,
            Some(agent_id.0),
            digest,
            2,
        ) && let Ok(win) = self_del_lease.anchor_local(5_000)
        {
            let ctx = LeaseCheckContext {
                window: &win,
                fence: &fence,
                now_mono_ms: 10_000,
                is_revoked: false,
                expected_grantor: None,
                expected_holder: None,
                expected_scope_digest: None,
            };
            prop_assert_eq!(
                verify_leased_agent_delegation(
                    &table,
                    &binding,
                    &delegation,
                    "world-1",
                    1_005,
                    &self_del_lease,
                    &ctx,
                ),
                Err(LeasePolicyError::DelegateNotAuthorized)
            );
        }

        // Mismatched expected_scope_digest must be refused
        let mut wrong_digest = digest;
        wrong_digest[0] ^= wrong_byte;
        if let Some(good_lease) = mint_lease(
            &owner,
            LeaseDomain::Capability,
            agent_id.0,
            60_000,
            false,
            60_000,
            None,
            digest,
            3,
        ) && let Ok(win) = good_lease.anchor_local(5_000)
        {
            let ctx = LeaseCheckContext {
                window: &win,
                fence: &fence,
                now_mono_ms: 10_000,
                is_revoked: false,
                expected_grantor: None,
                expected_holder: None,
                expected_scope_digest: Some(wrong_digest),
            };
            prop_assert_eq!(
                verify_leased_agent_delegation(
                    &table,
                    &binding,
                    &delegation,
                    "world-1",
                    1_005,
                    &good_lease,
                    &ctx,
                ),
                Err(LeasePolicyError::ScopeDigestMismatch)
            );
        }
    }

    #[test]
    fn lease_bridge_session_agreement_digest_and_stale_seq_guard(
        agreed_seq in 1u64..10_000,
        min_seq in 1u64..10_000,
        outcome_byte in 1u8..250,
    ) {
        let table = LeasePolicyTable::default_policy();
        let issuer = SigningKey::from_bytes(&[91u8; 32]);
        let holder = SigningKey::from_bytes(&[92u8; 32]);
        let holder_pk = holder.verifying_key().to_bytes();

        let mut agreement = SessionCapabilityAgreement {
            schema_version: SESSION_AGREEMENT_SCHEMA_VERSION,
            world_id: "world-session-1".to_owned(),
            release_digest: "deadbeef".to_owned(),
            client_platform: "linux-x86_64".to_owned(),
            granted: BTreeMap::new(),
            optional_status: Vec::new(),
            active_specializations: Vec::new(),
            server_bundle_hash: None,
            agreed_at_seq: agreed_seq,
            outcome_digest: [outcome_byte; 32],
            agreement_hash: [0u8; 32],
        };
        agreement.agreement_hash = agreement.compute_hash();
        prop_assert!(agreement.verify_integrity().is_ok());

        let digest = session_agreement_scope_digest(&agreement);
        prop_assert_eq!(digest, session_agreement_scope_digest(&agreement));

        let Some(lease) = mint_lease(
            &issuer,
            LeaseDomain::WorldSession,
            holder_pk,
            60_000,
            true,
            60_000,
            None,
            digest,
            10,
        ) else {
            prop_assert!(false);
            return Ok(());
        };
        let Ok(win) = lease.anchor_local(5_000) else {
            prop_assert!(false);
            return Ok(());
        };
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

        let res = verify_leased_session_agreement(
            &table,
            &agreement,
            Some(min_seq),
            &lease,
            &ctx,
        );
        if agreed_seq < min_seq {
            prop_assert_eq!(
                res,
                Err(LeasePolicyError::StaleSessionAgreementSeq {
                    agreed_at_seq: agreed_seq,
                    min_agreed_at_seq: min_seq,
                })
            );
        } else {
            prop_assert!(res.is_ok());
        }
    }
}
