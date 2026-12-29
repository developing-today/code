//! Cross-module property-based tests for [`id_caps::agent_delegation`],
//! [`id_caps::http_fetch_url`], and [`id_caps::role_config`] (Run 109 — `194927z`).
//!
//! Covers UCAN-style attenuated delegation, fail-closed expiry and tamper refusal,
//! owner-only renewal, hosted-edge scope parsing, `http.fetch` host/port allowlist
//! normalization and admission isolation, versioned role configuration validation,
//! audit-log completeness, and end-to-end starter-role-to-delegation handoff.

use ed25519_dalek::SigningKey;
use id_caps::agent_delegation::{
    AgentId, DEFAULT_LIFETIME_SECS, DELEGATION_DEPTH, Delegation, DelegationRefusal, EdgeScopes,
    MAX_LIFETIME_SECS, MIN_LIFETIME_SECS, Role, RoleBinding, authorize_edge, verify_join,
    verify_join_audited,
};
use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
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

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn arb_dns_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{0,7}"
}

fn arb_mixed_case_host() -> impl Strategy<Value = String> {
    (arb_dns_label(), arb_dns_label(), prop::bool::ANY).prop_map(|(a, b, upper)| {
        let host = format!("{a}.{b}.example");
        if upper {
            host.to_ascii_uppercase()
        } else {
            host
        }
    })
}

fn arb_valid_scopes() -> impl Strategy<Value = WorldScopes> {
    (0u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized world scope bits", WorldScopes::from_bits)
}

fn arb_valid_powers() -> impl Strategy<Value = WorldPowers> {
    (0u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("recognized world power bits", WorldPowers::from_bits)
}

fn arb_quota() -> impl Strategy<Value = Quota> {
    (0u64..=100_000, 0u64..=100_000, 0u64..=50_000).prop_map(
        |(frames, tool_calls, program_invocations)| Quota {
            frames,
            tool_calls,
            program_invocations,
        },
    )
}

proptest! {
    /// 1. Attenuation monotonicity and exact expiry boundary semantics in `agent_delegation`.
    #[test]
    fn prop_agent_delegation_attenuation_and_expiry_boundary(
        owner_seed in any::<u8>(),
        agent_seed in any::<u8>(),
        world in arb_ident(),
        role_name in arb_ident(),
        ceiling in arb_valid_scopes(),
        requested in arb_valid_scopes(),
        now in 1u64..=(u64::MAX - MAX_LIFETIME_SECS - 2),
        lifetime_secs in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
    ) {
        let owner = signing_key(owner_seed);
        let agent = signing_key(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());
        let Ok(role) = Role::new(role_name.clone(), ceiling, vec![world.clone()], lifetime_secs) else {
            return Err(TestCaseError::fail("valid lifetime_secs must construct Role"));
        };
        let Ok(binding) = RoleBinding::bind(&owner, &world, &role, agent_id) else {
            return Err(TestCaseError::fail("binding for role world must succeed"));
        };

        let expected_ok = ceiling.implied().contains(requested);
        let issued = Delegation::issue(&owner, &binding, requested, now, lifetime_secs);
        prop_assert_eq!(issued.is_ok(), expected_ok);

        if let Ok(del) = issued {
            let expected_exp = now.saturating_add(lifetime_secs);
            prop_assert_eq!(del.expires_at, expected_exp);
            prop_assert_eq!(del.depth, DELEGATION_DEPTH);

            let (res_now, ev_now) = verify_join_audited(&binding, Some(&del), &world, now);
            prop_assert!(res_now.is_ok());
            prop_assert_eq!(ev_now.outcome, "granted");
            prop_assert_eq!(ev_now.tool, "world.join");
            prop_assert_eq!(ev_now.proof_ref, Some(del.proof_ref()));

            let res_before_exp = verify_join(&binding, Some(&del), &world, expected_exp - 1);
            prop_assert!(res_before_exp.is_ok());

            let (res_at_exp, ev_exp) = verify_join_audited(&binding, Some(&del), &world, expected_exp);
            prop_assert_eq!(res_at_exp, Err(DelegationRefusal::Expired));
            prop_assert_eq!(ev_exp.outcome, "refused:expired");
        } else {
            prop_assert_eq!(issued, Err(DelegationRefusal::WidenedBeyondCeiling));
        }
    }

    /// 2. Saturating expiry near `u64::MAX` fails closed at `u64::MAX`.
    #[test]
    fn prop_agent_delegation_saturating_expiry_fails_closed(
        owner_seed in any::<u8>(),
        agent_seed in any::<u8>(),
        lifetime_secs in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        offset in 0u64..=MIN_LIFETIME_SECS,
    ) {
        let owner = signing_key(owner_seed);
        let agent = signing_key(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());
        let Ok(role) = Role::new("observer", WorldScopes::JOIN, vec!["w1".to_owned()], lifetime_secs) else {
            return Err(TestCaseError::fail("valid Role"));
        };
        let Ok(binding) = RoleBinding::bind(&owner, "w1", &role, agent_id) else {
            return Err(TestCaseError::fail("valid RoleBinding"));
        };
        let now = u64::MAX - offset;
        let Ok(del) = Delegation::issue(&owner, &binding, WorldScopes::JOIN, now, lifetime_secs) else {
            return Err(TestCaseError::fail("valid Delegation"));
        };
        prop_assert_eq!(del.expires_at, u64::MAX);
        prop_assert_eq!(
            verify_join(&binding, Some(&del), "w1", u64::MAX),
            Err(DelegationRefusal::Expired)
        );
    }

    /// 3. Tampering with depth, world, role, or signatures is always refused with exact codes.
    #[test]
    fn prop_agent_delegation_tamper_and_redelegation_refused(
        owner_seed in any::<u8>(),
        agent_seed in any::<u8>(),
        bad_depth in any::<u8>().prop_filter("depth != 1", |d| *d != DELEGATION_DEPTH),
        now in 100u64..=1_900_000_000,
    ) {
        let owner = signing_key(owner_seed);
        let agent = signing_key(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());
        let Ok(role) = Role::new("guest", WorldScopes::GUEST, vec!["alpha".to_owned()], DEFAULT_LIFETIME_SECS) else {
            return Err(TestCaseError::fail("valid Role"));
        };
        let Ok(binding) = RoleBinding::bind(&owner, "alpha", &role, agent_id) else {
            return Err(TestCaseError::fail("valid RoleBinding"));
        };
        let Ok(del) = Delegation::issue(&owner, &binding, WorldScopes::JOIN, now, DEFAULT_LIFETIME_SECS) else {
            return Err(TestCaseError::fail("valid Delegation"));
        };

        let mut re_del = del.clone();
        re_del.depth = bad_depth;
        prop_assert_eq!(
            verify_join(&binding, Some(&re_del), "alpha", now),
            Err(DelegationRefusal::Redelegated)
        );

        let mut wrong_world = del.clone();
        wrong_world.world = "beta".to_owned();
        prop_assert_eq!(
            verify_join(&binding, Some(&wrong_world), "alpha", now),
            Err(DelegationRefusal::WorldMismatch)
        );

        let mut wrong_role = del.clone();
        wrong_role.role = "other".to_owned();
        prop_assert_eq!(
            verify_join(&binding, Some(&wrong_role), "alpha", now),
            Err(DelegationRefusal::RoleMismatch)
        );

        let mut bad_del_sig = del.clone();
        bad_del_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_join(&binding, Some(&bad_del_sig), "alpha", now),
            Err(DelegationRefusal::BadDelegationSignature)
        );

        let mut bad_bind_sig = binding;
        bad_bind_sig.signature[0] ^= 0x01;
        prop_assert_eq!(
            verify_join(&bad_bind_sig, Some(&del), "alpha", now),
            Err(DelegationRefusal::BadBindingSignature)
        );
    }

    /// 4. Owner-only renewal and hosted-edge `EdgeScopes` parsing & authorization invariants.
    #[test]
    fn prop_owner_only_renewal_and_edge_scopes_roundtrip(
        owner_seed in any::<u8>(),
        rogue_offset in 1u8..=255,
        world in arb_ident(),
        role_name in arb_ident(),
        now in 1_000u64..=1_800_000_000,
    ) {
        let owner = signing_key(owner_seed);
        let rogue = signing_key(owner_seed.wrapping_add(rogue_offset));
        let agent = signing_key(owner_seed.wrapping_add(17));
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());

        let Ok(role) = Role::new(role_name.clone(), WorldScopes::GUEST, vec![world.clone()], DEFAULT_LIFETIME_SECS) else {
            return Err(TestCaseError::fail("valid Role"));
        };
        let Ok(binding) = RoleBinding::bind(&owner, &world, &role, agent_id) else {
            return Err(TestCaseError::fail("valid RoleBinding"));
        };
        let Ok(del) = Delegation::issue(&owner, &binding, WorldScopes::JOIN, now, DEFAULT_LIFETIME_SECS) else {
            return Err(TestCaseError::fail("valid Delegation"));
        };

        prop_assert_eq!(
            del.renew(&binding, &rogue, now + 10, DEFAULT_LIFETIME_SECS),
            Err(DelegationRefusal::NotOwner)
        );
        let Ok(renewed) = del.renew(&binding, &owner, now + 10, DEFAULT_LIFETIME_SECS) else {
            return Err(TestCaseError::fail("owner renewal must succeed"));
        };
        prop_assert_eq!(renewed.issued_at, now + 10);

        let fwd = format!("world:{world} role:{role_name}");
        let rev = format!("role:{role_name} world:{world}");
        let Ok(e1) = EdgeScopes::parse(&fwd) else {
            return Err(TestCaseError::fail("forward EdgeScopes must parse"));
        };
        let Ok(e2) = EdgeScopes::parse(&rev) else {
            return Err(TestCaseError::fail("reversed EdgeScopes must parse"));
        };
        prop_assert_eq!(&e1, &e2);
        prop_assert_eq!(
            authorize_edge(&e1, None, Some(&renewed), now + 10),
            Err(DelegationRefusal::NoRoleBinding)
        );
        prop_assert!(authorize_edge(&e1, Some(&binding), Some(&renewed), now + 10).is_ok());
    }

    /// 5. `http_fetch_url` entry canonicalization and host normalization idempotence.
    #[test]
    fn prop_http_fetch_host_normalization_and_entry_roundtrip(
        host in arb_mixed_case_host(),
        trailing_dot in prop::bool::ANY,
        port in prop::option::of(1u16..=65535),
    ) {
        let host_input = if trailing_dot {
            format!("{host}.")
        } else {
            host.clone()
        };
        let entry = match port {
            Some(p) => format!("{host_input}:{p}"),
            None => host_input.clone(),
        };

        let Ok(canon) = validate_http_fetch_entry(&entry) else {
            return Err(TestCaseError::fail("valid host[:port] entry must validate"));
        };
        let expected_host = host.to_ascii_lowercase();
        let expected_canon = match port {
            Some(p) => format!("{expected_host}:{p}"),
            None => expected_host.clone(),
        };
        prop_assert_eq!(&canon, &expected_canon);

        let Ok(canon_again) = validate_http_fetch_entry(&canon) else {
            return Err(TestCaseError::fail("canonical entry must be idempotent"));
        };
        prop_assert_eq!(canon_again, canon);
        prop_assert_eq!(normalize_http_fetch_host(&host_input), expected_host.clone());
        prop_assert_eq!(normalize_http_fetch_host(&expected_host), expected_host);
    }

    /// 6. `http_fetch_url` rejects URLs, wildcards, whitespace, bad ports, non-HTTP schemes, and credentials.
    #[test]
    fn prop_http_fetch_entry_and_url_rejection_paths(
        host in arb_mixed_case_host(),
        bad_port in 65_536u32..=99_999,
    ) {
        let lower = host.to_ascii_lowercase();
        prop_assert!(validate_http_fetch_entry(&format!("https://{lower}")).is_err(), "expected rejection");
        prop_assert!(validate_http_fetch_entry(&format!("{lower}/path")).is_err(), "expected rejection");
        prop_assert!(validate_http_fetch_entry(&format!("user@{lower}")).is_err(), "expected rejection");
        prop_assert!(validate_http_fetch_entry(&format!("*.{lower}")).is_err(), "expected rejection");
        prop_assert!(validate_http_fetch_entry(&format!("{lower} extra")).is_err(), "expected rejection");
        prop_assert!(validate_http_fetch_entry(&format!("{lower}:{bad_port}")).is_err(), "expected rejection");

        let ftp_url = format!("ftp://{lower}/file");
        let cred_url = format!("https://alice:secret@{lower}/api");
        prop_assert!(validate_http_fetch_url(&ftp_url).is_err());
        prop_assert!(validate_http_fetch_url(&cred_url).is_err());
        prop_assert!(!http_fetch_entry_admits(&lower, &ftp_url));
        prop_assert!(!http_fetch_entry_admits(&lower, &cred_url));
        prop_assert!(!http_fetch_entry_admits(&format!("{lower}:{bad_port}"), &format!("https://{lower}/")), "expected non-admission");
    }

    /// 7. `http_fetch_url` port isolation, subdomain non-inheritance, and `HttpFetchSource` serde parity.
    #[test]
    fn prop_http_fetch_admission_port_isolation_and_serde(
        host in arb_mixed_case_host(),
        sub in arb_dns_label(),
        non_default_port in prop_oneof![Just(81u16), Just(444u16), Just(8080u16), Just(8443u16)],
        lifetime_ms in prop::option::of(1u64..=3_600_000),
    ) {
        let lower = host.to_ascii_lowercase();
        prop_assert!(http_fetch_entry_admits(&host, &format!("http://{lower}/a")), "expected admission");
        prop_assert!(http_fetch_entry_admits(&host, &format!("http://{lower}:80/a")), "expected admission");
        prop_assert!(http_fetch_entry_admits(&host, &format!("https://{lower}/a")), "expected admission");
        prop_assert!(http_fetch_entry_admits(&host, &format!("https://{lower}:443/a")), "expected admission");
        prop_assert!(http_fetch_entry_admits(&host, &format!("https://{lower}./a")), "expected admission");

        prop_assert!(!http_fetch_entry_admits(&host, &format!("http://{lower}:{non_default_port}/a")), "expected non-admission");
        prop_assert!(!http_fetch_entry_admits(&host, &format!("https://{lower}:{non_default_port}/a")), "expected non-admission");
        prop_assert!(!http_fetch_entry_admits(&host, &format!("https://{sub}.{lower}/a")), "expected non-admission");

        let pinned_entry = format!("{lower}:{non_default_port}");
        prop_assert!(http_fetch_entry_admits(&pinned_entry, &format!("http://{lower}:{non_default_port}/x")), "expected admission");
        prop_assert!(http_fetch_entry_admits(&pinned_entry, &format!("https://{lower}:{non_default_port}/x")), "expected admission");
        prop_assert!(!http_fetch_entry_admits(&pinned_entry, &format!("https://{lower}/x")), "expected non-admission");
        prop_assert!(!http_fetch_entry_admits(&pinned_entry, &format!("https://{lower}:443/x")), "expected non-admission");

        let source = HttpFetchSource {
            entry: pinned_entry.clone(),
            capture_lifetime_ms: lifetime_ms,
        };
        let Ok(json) = serde_json::to_string(&source) else {
            return Err(TestCaseError::fail("HttpFetchSource serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<HttpFetchSource>(&json) else {
            return Err(TestCaseError::fail("HttpFetchSource deserialize"));
        };
        prop_assert_eq!(&decoded, &source);
        let probe = format!("https://{lower}:{non_default_port}/probe");
        prop_assert_eq!(
            http_fetch_source_admits(&decoded, &probe),
            http_fetch_entry_admits(&pinned_entry, &probe)
        );
    }

    /// 8. `RoleDefinition` validation boundaries and serde JSON round-trip.
    #[test]
    fn prop_role_definition_validation_and_serde_roundtrip(
        name in arb_ident(),
        ceiling in arb_valid_scopes(),
        powers in arb_valid_powers(),
        a in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        b in MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        probe_secs in 0u64..=(MAX_LIFETIME_SECS + 100),
        budget in arb_quota(),
        every_secs in prop::option::of(1u64..=86_400),
        queue_above_ceiling in prop::bool::ANY,
        digest_every_refusals in 0u64..=100,
    ) {
        let (lifetime_min_secs, lifetime_max_secs) = if a <= b { (a, b) } else { (b, a) };
        let def = RoleDefinition {
            name,
            ceiling,
            lifetime_min_secs,
            lifetime_max_secs,
            quota_class: QuotaClass {
                budget,
                replenishment: every_secs.map(|s| Replenishment {
                    every_secs: s,
                    amount: budget,
                }),
            },
            review: ReviewPolicy {
                queue_above_ceiling,
                digest_every_refusals,
            },
            powers,
        };

        prop_assert_eq!(def.validate(), Ok(()));
        prop_assert_eq!(
            def.lifetime_within_bounds(probe_secs),
            lifetime_min_secs <= probe_secs && probe_secs <= lifetime_max_secs
        );

        let Ok(json) = serde_json::to_string(&def) else {
            return Err(TestCaseError::fail("RoleDefinition serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<RoleDefinition>(&json) else {
            return Err(TestCaseError::fail("RoleDefinition deserialize"));
        };
        prop_assert_eq!(decoded, def.clone());

        let mut bad_name = def.clone();
        bad_name.name = "x".repeat(MAX_NAME_BYTES + 1);
        prop_assert_eq!(bad_name.validate(), Err(RoleConfigError::BadName));

        let mut bad_repl = def.clone();
        bad_repl.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount: budget,
        });
        prop_assert_eq!(bad_repl.validate(), Err(RoleConfigError::BadReplenishment));

        if lifetime_min_secs < lifetime_max_secs {
            let mut inverted = def;
            inverted.lifetime_min_secs = lifetime_max_secs;
            inverted.lifetime_max_secs = lifetime_min_secs;
            prop_assert_eq!(inverted.validate(), Err(RoleConfigError::BadLifetimeBounds));
        }
    }

    /// 9. `RoleRegistry` versioning, grant/revoke state machine, and audit completeness.
    #[test]
    fn prop_role_registry_versioning_grants_and_audit_log(
        world in arb_ident(),
        role_name in arb_ident(),
        actor in arb_ident(),
        agent_seed in any::<u8>(),
        ceiling in arb_valid_scopes(),
        t0 in 1_000u64..=1_700_000_000,
    ) {
        let mut reg = RoleRegistry::new(world.clone());
        let agent_id = AgentId::from_verifying_key(&signing_key(agent_seed).verifying_key());

        let def = RoleDefinition {
            name: role_name.clone(),
            ceiling,
            lifetime_min_secs: MIN_LIFETIME_SECS,
            lifetime_max_secs: DEFAULT_LIFETIME_SECS,
            quota_class: QuotaClass::default(),
            review: ReviewPolicy::default(),
            powers: WorldPowers::EMPTY,
        };

        let c1 = reg.upsert(def.clone(), &actor, t0);
        prop_assert_eq!(c1.decision, Ok(()));
        prop_assert_eq!(c1.event.kind, EVENT_ROLE_CREATE);
        prop_assert_eq!(c1.event.outcome, "executed");
        prop_assert_eq!(reg.record(&role_name).map(|r| r.version), Some(1));

        let c2 = reg.upsert(def.clone(), &actor, t0 + 1);
        prop_assert_eq!(c2.decision, Ok(()));
        prop_assert_eq!(c2.event.kind, EVENT_ROLE_EDIT);
        prop_assert_eq!(reg.record(&role_name).map(|r| r.version), Some(2));

        let mut invalid_edit = def;
        invalid_edit.lifetime_min_secs = 0;
        let bad = reg.upsert(invalid_edit, &actor, t0 + 2);
        prop_assert_eq!(bad.decision, Err(RoleConfigError::BadLifetimeBounds));
        prop_assert_eq!(bad.event.outcome, "refused:bad_lifetime_bounds");
        prop_assert_eq!(reg.record(&role_name).map(|r| r.version), Some(2));

        let g1 = reg.grant(&role_name, agent_id, &actor, t0 + 3);
        prop_assert_eq!(g1.decision, Ok(()));
        prop_assert_eq!(g1.event.kind, EVENT_ROLE_GRANT);
        prop_assert_eq!(reg.list_grants().len(), 1);

        let g2 = reg.grant(&role_name, agent_id, &actor, t0 + 4);
        prop_assert_eq!(g2.decision, Err(RoleConfigError::AlreadyGranted));
        prop_assert_eq!(g2.event.outcome, "refused:already_granted");

        let r1 = reg.revoke(&role_name, agent_id, &actor, t0 + 5);
        prop_assert_eq!(r1.decision, Ok(()));
        prop_assert_eq!(r1.event.kind, EVENT_ROLE_REVOKE);
        prop_assert!(reg.list_grants().is_empty());

        let r2 = reg.revoke(&role_name, agent_id, &actor, t0 + 6);
        prop_assert_eq!(r2.decision, Err(RoleConfigError::UnknownGrant));
        prop_assert_eq!(r2.event.outcome, "refused:unknown_grant");

        // All 7 operations (4 executed + 3 refused) are audited with zero drops.
        prop_assert_eq!(reg.events().len(), 7);
        prop_assert_eq!(reg.world(), world);
    }

    /// 10. Cross-module handoff: `RoleRegistry` starter role -> `agent_delegation` -> `http_fetch_url`.
    #[test]
    fn prop_cross_module_starter_role_to_delegation_and_http_fetch(
        owner_seed in any::<u8>(),
        agent_seed in any::<u8>(),
        starter_idx in 0usize..3,
        world in arb_ident(),
        host in arb_mixed_case_host(),
        now in 1_000u64..=1_700_000_000,
    ) {
        let mut reg = RoleRegistry::new(world.clone());
        let outcomes = reg.install_starters("owner", now);
        prop_assert_eq!(outcomes.len(), starter_roles().len());
        for outcome in &outcomes {
            prop_assert_eq!(outcome.decision, Ok(()));
        }

        let owner = signing_key(owner_seed);
        let agent = signing_key(agent_seed);
        let agent_id = AgentId::from_verifying_key(&agent.verifying_key());

        let starter_name = &starter_roles()[starter_idx].name;
        let grant_out = reg.grant(starter_name, agent_id, "owner", now);
        prop_assert_eq!(grant_out.decision, Ok(()));

        let Some(rec) = reg.record(starter_name) else {
            return Err(TestCaseError::fail("starter role must exist in registry"));
        };
        let Ok(role) = Role::new(
            rec.definition.name.clone(),
            rec.definition.ceiling,
            vec![world.clone()],
            rec.definition.lifetime_min_secs,
        ) else {
            return Err(TestCaseError::fail("starter Role must construct"));
        };
        let Ok(binding) = RoleBinding::bind(&owner, &world, &role, agent_id) else {
            return Err(TestCaseError::fail("RoleBinding must succeed"));
        };
        let Ok(del) = Delegation::issue(
            &owner,
            &binding,
            WorldScopes::JOIN,
            now,
            rec.definition.lifetime_min_secs,
        ) else {
            return Err(TestCaseError::fail("attenuated Delegation must succeed"));
        };
        let Ok(edge) = EdgeScopes::parse(&format!("world:{world} role:{starter_name}")) else {
            return Err(TestCaseError::fail("EdgeScopes must parse"));
        };
        let Ok(join_grant) = authorize_edge(&edge, Some(&binding), Some(&del), now) else {
            return Err(TestCaseError::fail("authorize_edge must grant"));
        };
        prop_assert_eq!(join_grant.role, rec.definition.name.clone());
        prop_assert_eq!(join_grant.scopes, WorldScopes::JOIN);

        let Ok(canon_entry) = validate_http_fetch_entry(&host) else {
            return Err(TestCaseError::fail("valid host must canonicalize"));
        };
        let source = HttpFetchSource {
            entry: canon_entry.clone(),
            capture_lifetime_ms: Some(rec.definition.lifetime_min_secs.saturating_mul(1_000)),
        };
        prop_assert!(http_fetch_source_admits(&source, &format!("https://{canon_entry}/data")), "expected admission");
        prop_assert!(!http_fetch_source_admits(&source, &format!("https://{canon_entry}:8443/data")), "expected non-admission");
    }
}
