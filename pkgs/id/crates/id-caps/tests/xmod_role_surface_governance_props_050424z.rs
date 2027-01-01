//! Cross-module property-based tests for `role_config`, `surface_host`, and
//! `governance` (Run 140, `050424z`; Refs #20785, #4403).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use id_caps::agent_delegation::{AgentId, MAX_LIFETIME_SECS, MIN_LIFETIME_SECS};
use id_caps::governance::GovernanceScopes;
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{
    EVENT_ROLE_CREATE, EVENT_ROLE_EDIT, EVENT_ROLE_GRANT, EVENT_ROLE_REVOKE, QuotaClass,
    Replenishment, ReviewPolicy, RoleConfigError, RoleDefinition, RoleRegistry, starter_roles,
};
use id_caps::surface_host::{EVENT_HOST_REFUSED, RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, SurfaceError,
    SurfaceId, WorkSurfaces,
};
use id_caps::world_caps::MAX_NAME_BYTES;
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

const GOVERNANCE_WIRE_NAMES: [(&str, GovernanceScopes); 9] = [
    ("flag", GovernanceScopes::FLAG),
    ("hide", GovernanceScopes::HIDE),
    ("close_report", GovernanceScopes::CLOSE_REPORT),
    ("decide_appeal", GovernanceScopes::DECIDE_APPEAL),
    ("revoke", GovernanceScopes::REVOKE),
    ("admit", GovernanceScopes::ADMIT),
    ("expel", GovernanceScopes::EXPEL),
    ("succeed", GovernanceScopes::SUCCEED),
    ("delegate", GovernanceScopes::DELEGATE),
];

fn arb_quota() -> impl Strategy<Value = Quota> {
    (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
        |(frames, tool_calls, program_invocations)| Quota {
            frames,
            tool_calls,
            program_invocations,
        },
    )
}

fn arb_valid_replenishment() -> impl Strategy<Value = Option<Replenishment>> {
    prop_oneof![
        Just(None),
        (1_u64..=86_400_u64, arb_quota())
            .prop_map(|(every_secs, amount)| { Some(Replenishment { every_secs, amount }) }),
    ]
}

fn arb_valid_role_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,23}".prop_filter("within MAX_NAME_BYTES", |name| {
        !name.is_empty() && name.len() <= MAX_NAME_BYTES
    })
}

fn arb_valid_world_scopes() -> impl Strategy<Value = WorldScopes> {
    (0_u8..=WorldScopes::all_recognized().bits())
        .prop_filter_map("recognized WorldScopes", WorldScopes::from_bits)
}

fn arb_valid_world_powers() -> impl Strategy<Value = WorldPowers> {
    (0_u16..=WorldPowers::all_recognized().bits())
        .prop_filter_map("recognized WorldPowers", WorldPowers::from_bits)
}

fn arb_valid_role_definition() -> impl Strategy<Value = RoleDefinition> {
    (
        arb_valid_role_name(),
        arb_valid_world_scopes(),
        arb_valid_world_powers(),
        MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        MIN_LIFETIME_SECS..=MAX_LIFETIME_SECS,
        arb_quota(),
        arb_valid_replenishment(),
        any::<bool>(),
        any::<u64>(),
    )
        .prop_map(
            |(
                name,
                ceiling,
                powers,
                a,
                b,
                budget,
                replenishment,
                queue_above_ceiling,
                digest_every_refusals,
            )| {
                let (lifetime_min_secs, lifetime_max_secs) = if a <= b { (a, b) } else { (b, a) };
                RoleDefinition {
                    name,
                    ceiling,
                    lifetime_min_secs,
                    lifetime_max_secs,
                    quota_class: QuotaClass {
                        budget,
                        replenishment,
                    },
                    review: ReviewPolicy {
                        queue_above_ceiling,
                        digest_every_refusals,
                    },
                    powers,
                }
            },
        )
}

fn arb_governance_scopes() -> impl Strategy<Value = GovernanceScopes> {
    (0_u16..=GovernanceScopes::all_recognized().bits())
        .prop_filter_map("recognized GovernanceScopes", GovernanceScopes::from_bits)
}

#[derive(Clone, Debug)]
enum RegistryOp {
    UpsertValid {
        role_idx: u8,
        now: u64,
    },
    UpsertBadReplenishment {
        role_idx: u8,
        now: u64,
    },
    Grant {
        role_idx: u8,
        agent_seed: u8,
        now: u64,
    },
    Revoke {
        role_idx: u8,
        agent_seed: u8,
        now: u64,
    },
}

fn arb_registry_op() -> impl Strategy<Value = RegistryOp> {
    prop_oneof![
        (0_u8..4_u8, 1_700_000_000_u64..1_800_000_000_u64)
            .prop_map(|(role_idx, now)| RegistryOp::UpsertValid { role_idx, now }),
        (0_u8..4_u8, 1_700_000_000_u64..1_800_000_000_u64)
            .prop_map(|(role_idx, now)| RegistryOp::UpsertBadReplenishment { role_idx, now }),
        (
            0_u8..4_u8,
            1_u8..=4_u8,
            1_700_000_000_u64..1_800_000_000_u64
        )
            .prop_map(|(role_idx, agent_seed, now)| RegistryOp::Grant {
                role_idx,
                agent_seed,
                now,
            },),
        (
            0_u8..4_u8,
            1_u8..=4_u8,
            1_700_000_000_u64..1_800_000_000_u64
        )
            .prop_map(|(role_idx, agent_seed, now)| RegistryOp::Revoke {
                role_idx,
                agent_seed,
                now,
            },),
    ]
}

fn role_name_for(idx: u8) -> String {
    match idx {
        0 => "alpha".to_owned(),
        1 => "beta".to_owned(),
        2 => "gamma".to_owned(),
        _ => "delta".to_owned(),
    }
}

fn valid_definition_named(name: String) -> RoleDefinition {
    RoleDefinition {
        name,
        ceiling: WorldScopes::GUEST,
        lifetime_min_secs: MIN_LIFETIME_SECS,
        lifetime_max_secs: MAX_LIFETIME_SECS,
        quota_class: QuotaClass::default(),
        review: ReviewPolicy::default(),
        powers: WorldPowers::EMPTY,
    }
}

fn make_hosted_document(
    world: &str,
    doc_name: &str,
    role_name: &str,
    model: ConflictModel,
    now: u64,
) -> SurfaceHost {
    let mut surfaces = WorkSurfaces::new(world);
    let owner = SurfaceActor::owner("owner");
    let def = DocumentDefinition {
        name: doc_name.to_owned(),
        conflict_model: model,
        roles: BTreeMap::from([(
            role_name.to_owned(),
            DocumentPermissions {
                read: true,
                edit: true,
                review: false,
            },
        )]),
    };
    surfaces.define_document(&owner, def, now).unwrap();
    SurfaceHost::new(surfaces)
}

proptest! {
    #[test]
    fn role_definition_valid_roundtrip_and_lifetime_bounds(
        def in arb_valid_role_definition(),
        probe_secs in any::<u64>(),
    ) {
        prop_assert_eq!(def.validate(), Ok(()));
        let expected_in_bounds =
            def.lifetime_min_secs <= probe_secs && probe_secs <= def.lifetime_max_secs;
        prop_assert_eq!(def.lifetime_within_bounds(probe_secs), expected_in_bounds);

        let serialized = serde_json::to_string(&def).unwrap();
        let decoded: RoleDefinition = serde_json::from_str(&serialized).unwrap();
        prop_assert_eq!(decoded, def);
    }

    #[test]
    fn role_definition_rejects_bad_names_and_bad_replenishment(
        mut def in arb_valid_role_definition(),
        oversize_extra in 1_usize..=32_usize,
        amount in arb_quota(),
    ) {
        def.name.clear();
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadName));

        def.name = "a".repeat(MAX_NAME_BYTES + oversize_extra);
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadName));

        def.name = "valid-role".to_owned();
        def.quota_class.replenishment = Some(Replenishment {
            every_secs: 0,
            amount,
        });
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadReplenishment));
    }

    #[test]
    fn role_definition_rejects_out_of_range_or_inverted_lifetimes(
        mut def in arb_valid_role_definition(),
        low_below in 0_u64..MIN_LIFETIME_SECS,
        high_above in (MAX_LIFETIME_SECS + 1)..=MAX_LIFETIME_SECS.saturating_add(10_000),
    ) {
        def.lifetime_min_secs = low_below;
        def.lifetime_max_secs = MAX_LIFETIME_SECS;
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadLifetimeBounds));

        def.lifetime_min_secs = MIN_LIFETIME_SECS;
        def.lifetime_max_secs = high_above;
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadLifetimeBounds));

        def.lifetime_min_secs = MAX_LIFETIME_SECS;
        def.lifetime_max_secs = MIN_LIFETIME_SECS;
        prop_assert_eq!(def.validate(), Err(RoleConfigError::BadLifetimeBounds));
    }

    #[test]
    fn role_registry_audit_completeness_versioning_and_grant_ordering(
        ops in prop::collection::vec(arb_registry_op(), 1..40),
    ) {
        let mut registry = RoleRegistry::new("world-prop");
        let mut expected_versions: BTreeMap<String, u64> = BTreeMap::new();
        let mut expected_grants: BTreeMap<(String, String), AgentId> = BTreeMap::new();

        for (step, op) in ops.into_iter().enumerate() {
            let before_events = registry.events().len();
            let outcome = match op {
                RegistryOp::UpsertValid { role_idx, now } => {
                    let name = role_name_for(role_idx);
                    let existed = expected_versions.contains_key(&name);
                    let res = registry.upsert(valid_definition_named(name.clone()), "owner", now);
                    prop_assert_eq!(res.decision, Ok(()));
                    prop_assert_eq!(
                        res.event.kind,
                        if existed { EVENT_ROLE_EDIT } else { EVENT_ROLE_CREATE }
                    );
                    prop_assert_eq!(res.event.outcome.as_str(), "executed");
                    let next_ver = expected_versions.get(&name).map_or(1, |v| v.saturating_add(1));
                    expected_versions.insert(name.clone(), next_ver);
                    prop_assert_eq!(registry.record(&name).map(|r| r.version), Some(next_ver));
                    res
                }
                RegistryOp::UpsertBadReplenishment { role_idx, now } => {
                    let name = role_name_for(role_idx);
                    let existed = expected_versions.contains_key(&name);
                    let mut bad = valid_definition_named(name.clone());
                    bad.quota_class.replenishment = Some(Replenishment {
                        every_secs: 0,
                        amount: Quota::default(),
                    });
                    let res = registry.upsert(bad, "owner", now);
                    prop_assert_eq!(res.decision, Err(RoleConfigError::BadReplenishment));
                    prop_assert_eq!(
                        res.event.kind,
                        if existed { EVENT_ROLE_EDIT } else { EVENT_ROLE_CREATE }
                    );
                    prop_assert_eq!(
                        res.event.outcome.clone(),
                        format!("refused:{}", RoleConfigError::BadReplenishment.code())
                    );
                    prop_assert_eq!(
                        registry.record(&name).map(|r| r.version),
                        expected_versions.get(&name).copied()
                    );
                    res
                }
                RegistryOp::Grant { role_idx, agent_seed, now } => {
                    let name = role_name_for(role_idx);
                    let agent = AgentId([agent_seed; 32]);
                    let key = (name.clone(), agent.to_hex());
                    let res = registry.grant(&name, agent, "owner", now);
                    prop_assert_eq!(res.event.kind, EVENT_ROLE_GRANT);
                    if !expected_versions.contains_key(&name) {
                        prop_assert_eq!(res.decision, Err(RoleConfigError::UnknownRole));
                        prop_assert_eq!(
                            res.event.outcome.clone(),
                            format!("refused:{}", RoleConfigError::UnknownRole.code())
                        );
                    } else if expected_grants.contains_key(&key) {
                        prop_assert_eq!(res.decision, Err(RoleConfigError::AlreadyGranted));
                        prop_assert_eq!(
                            res.event.outcome.clone(),
                            format!("refused:{}", RoleConfigError::AlreadyGranted.code())
                        );
                    } else {
                        prop_assert_eq!(res.decision, Ok(()));
                        prop_assert_eq!(res.event.outcome.as_str(), "executed");
                        expected_grants.insert(key, agent);
                    }
                    res
                }
                RegistryOp::Revoke { role_idx, agent_seed, now } => {
                    let name = role_name_for(role_idx);
                    let agent = AgentId([agent_seed; 32]);
                    let key = (name.clone(), agent.to_hex());
                    let res = registry.revoke(&name, agent, "owner", now);
                    prop_assert_eq!(res.event.kind, EVENT_ROLE_REVOKE);
                    if expected_grants.remove(&key).is_some() {
                        prop_assert_eq!(res.decision, Ok(()));
                        prop_assert_eq!(res.event.outcome.as_str(), "executed");
                    } else {
                        prop_assert_eq!(res.decision, Err(RoleConfigError::UnknownGrant));
                        prop_assert_eq!(
                            res.event.outcome.clone(),
                            format!("refused:{}", RoleConfigError::UnknownGrant.code())
                        );
                    }
                    res
                }
            };

            // Every operation appends exactly one audited event.
            prop_assert_eq!(registry.events().len(), before_events + 1);
            prop_assert_eq!(registry.events().len(), step + 1);
            prop_assert_eq!(&registry.events()[step], &outcome.event);

            // Grants remain strictly sorted by (role, agent_hex).
            let grant_keys: Vec<(String, String)> = registry
                .list_grants()
                .into_iter()
                .map(|g| (g.role.clone(), g.agent.to_hex()))
                .collect();
            let expected_keys: Vec<(String, String)> = expected_grants.keys().cloned().collect();
            prop_assert_eq!(grant_keys, expected_keys);
        }
    }

    #[test]
    fn governance_scopes_from_bits_and_serde_boundary(raw_bits in any::<u16>()) {
        let valid_mask = GovernanceScopes::all_recognized().bits();
        let parsed = GovernanceScopes::from_bits(raw_bits);
        if raw_bits & !valid_mask == 0 {
            let scopes = parsed.unwrap();
            prop_assert_eq!(scopes.bits(), raw_bits);
            prop_assert_eq!(scopes.implied(), scopes);
            let json = serde_json::to_string(&scopes).unwrap();
            let decoded: GovernanceScopes = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, scopes);
        } else {
            prop_assert_eq!(parsed, None);
        }
    }

    #[test]
    fn governance_scopes_lattice_attenuation_and_no_implied_succeed(
        a in arb_governance_scopes(),
        b in arb_governance_scopes(),
        c in arb_governance_scopes(),
    ) {
        // Lattice identities.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(b).union(c), a.union(b.union(c)));
        prop_assert_eq!(a.intersect(b).intersect(c), a.intersect(b.intersect(c)));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert_eq!(a.union(a.intersect(b)), a);
        prop_assert_eq!(a.intersect(a.union(b)), a);
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert!(a.union(b).contains(a));

        // SUCCEED is never implied by any other action.
        prop_assert_eq!(a.implied(), a);
        prop_assert_eq!(a.implied().is_successor(), a.is_successor());
        prop_assert_eq!(a.is_moderator(), a.contains(GovernanceScopes::MODERATION));

        // Attenuation requires DELEGATE and strictly narrows.
        let attenuated = a.attenuate(b);
        if a.contains(GovernanceScopes::DELEGATE) && a.contains(b) {
            prop_assert_eq!(attenuated, Some(b));
        } else {
            prop_assert_eq!(attenuated, None);
        }
        if !a.is_successor()
            && let Some(delegated) = attenuated
        {
            prop_assert!(!delegated.is_successor());
        }
    }

    #[test]
    fn governance_scopes_from_names_order_independent_and_rejects_unknown(
        indices in prop::collection::vec(0_usize..9_usize, 0..16),
        bad_name in "[a-z_]{1,16}".prop_filter("not a known governance action", |s| {
            !GOVERNANCE_WIRE_NAMES.iter().any(|(known, _)| *known == s.as_str())
        }),
    ) {
        let names: Vec<&str> = indices
            .iter()
            .map(|&idx| GOVERNANCE_WIRE_NAMES[idx].0)
            .collect();
        let expected = indices
            .iter()
            .fold(GovernanceScopes::EMPTY, |acc, &idx| {
                acc.union(GOVERNANCE_WIRE_NAMES[idx].1)
            });
        prop_assert_eq!(GovernanceScopes::from_names(names.iter().copied()), Some(expected));

        let mut rev_names = names.clone();
        rev_names.reverse();
        prop_assert_eq!(GovernanceScopes::from_names(rev_names), Some(expected));

        let mut with_unknown = names;
        with_unknown.push(bad_name.as_str());
        prop_assert_eq!(GovernanceScopes::from_names(with_unknown), None);
    }

    #[test]
    fn surface_host_respects_role_grant_and_revocation_across_edits(
        agent_seed in 1_u8..=200_u8,
        edits in prop::collection::vec("[a-z0-9 ]{1,24}", 1..6),
        now in 1_700_000_000_u64..1_800_000_000_u64,
    ) {
        let mut registry = RoleRegistry::new("world-host");
        let outcomes = registry.install_starters("owner", now);
        prop_assert_eq!(outcomes.len(), starter_roles().len());

        let agent = AgentId([agent_seed; 32]);
        prop_assert_eq!(
            registry.grant("participant", agent, "owner", now).decision,
            Ok(())
        );
        let actor = SurfaceActor::agent(agent, "participant");
        let host = make_hosted_document(
            "world-host",
            "notes",
            "participant",
            ConflictModel::LastWriterWins,
            now,
        );

        for (idx, text) in edits.iter().enumerate() {
            let expected_rev = u64::try_from(idx + 1).unwrap();
            let outcome = host
                .edit_with_retry(&registry, &actor, "notes", 3, now, |_view, stale| {
                    assert!(stale.is_none());
                    Some(EditOp::Replace { text: text.clone() })
                })
                .unwrap();
            prop_assert!(outcome.is_edited());
            prop_assert!(!outcome.is_abandoned());
            prop_assert!(!outcome.had_conflicts());
            prop_assert_eq!(outcome.revision(), Some(expected_rev));
            prop_assert_eq!(outcome.rejections(), 0);
        }

        // Abandoning an edit leaves the revision untouched.
        let before_rev = host.read(|s| s.document(&registry, &actor, "notes", now).unwrap().revision);
        let abandoned = host
            .edit_with_retry(&registry, &actor, "notes", 3, now, |_view, _stale| None)
            .unwrap();
        prop_assert_eq!(abandoned.clone(), RetryOutcome::Abandoned { rejections: 0 });
        prop_assert!(abandoned.is_abandoned());
        prop_assert_eq!(abandoned.revision(), None);
        let after_rev = host.read(|s| s.document(&registry, &actor, "notes", now).unwrap().revision);
        prop_assert_eq!(before_rev, after_rev);

        // Revoking the role immediately blocks subsequent edits without mutating the document.
        prop_assert_eq!(
            registry.revoke("participant", agent, "owner", now + 1).decision,
            Ok(())
        );
        let blocked = host.edit_with_retry(&registry, &actor, "notes", 3, now + 1, |_view, _stale| {
            Some(EditOp::Replace {
                text: "should-not-land".to_owned(),
            })
        });
        prop_assert_eq!(blocked, Err(SurfaceError::UngrantedRole));
    }

    #[test]
    fn surface_host_edit_with_retry_reconciles_or_exhausts_stale_decisions(
        conflicts in 1_u32..=4_u32,
        max_attempts in 1_u32..=5_u32,
        now in 1_700_000_000_u64..1_800_000_000_u64,
    ) {
        let mut registry = RoleRegistry::new("world-retry");
        registry.install_starters("owner", now);
        let agent_a = AgentId([1_u8; 32]);
        let agent_b = AgentId([2_u8; 32]);
        prop_assert_eq!(
            registry.grant("participant", agent_a, "owner", now).decision,
            Ok(())
        );
        prop_assert_eq!(
            registry.grant("participant", agent_b, "owner", now).decision,
            Ok(())
        );
        let actor_a = SurfaceActor::agent(agent_a, "participant");
        let actor_b = SurfaceActor::agent(agent_b, "participant");
        let host = make_hosted_document(
            "world-retry",
            "doc",
            "participant",
            ConflictModel::AppendOnly,
            now,
        );
        let surface_id = SurfaceId::Document("doc".to_owned());

        let mut remaining_races = conflicts;
        let result = host.edit_with_retry(
            &registry,
            &actor_a,
            "doc",
            max_attempts,
            now,
            |view, stale| {
                if remaining_races < conflicts {
                    let s = stale.expect("retry callback must see prior StaleDecision");
                    assert_eq!(s.current, view.revision);
                    assert_eq!(s.missed.len(), 1);
                }
                if remaining_races > 0 {
                    remaining_races -= 1;
                    // Interleave a concurrent write from actor_b so actor_a's revision goes stale.
                    let _ = host
                        .write(&actor_b, &surface_id, now, |surfaces| {
                            surfaces.edit_document(
                                &registry,
                                &actor_b,
                                "doc",
                                EditOp::Append {
                                    text: "race\n".to_owned(),
                                },
                                view.revision,
                                now,
                            )
                        })
                        .unwrap();
                }
                Some(EditOp::Append {
                    text: "mine\n".to_owned(),
                })
            },
        );

        if conflicts < max_attempts {
            let outcome = result.unwrap();
            prop_assert_eq!(
                outcome.clone(),
                RetryOutcome::Edited {
                    revision: u64::from(conflicts) + 1,
                    rejections: conflicts,
                }
            );
            prop_assert!(outcome.had_conflicts());
        } else {
            let err = result.unwrap_err();
            prop_assert!(matches!(err, SurfaceError::StaleDecision(_)));
        }
    }
}

#[test]
fn governance_moderator_preset_excludes_membership_and_succession() {
    let preset = GovernanceScopes::from_role("moderator").unwrap();
    assert_eq!(preset, GovernanceScopes::MODERATION);
    assert!(preset.is_moderator());
    assert!(!preset.is_successor());
    assert!(!preset.contains(GovernanceScopes::ADMIT));
    assert!(!preset.contains(GovernanceScopes::EXPEL));
    assert!(!preset.contains(GovernanceScopes::DELEGATE));
    assert_eq!(GovernanceScopes::from_role("unknown"), None);
}

#[test]
fn surface_host_poison_refuses_writes_audits_and_recovers_on_restart() {
    let now = 1_750_000_000_u64;
    let mut registry = RoleRegistry::new("world-poison");
    registry.install_starters("owner", now);
    let agent = AgentId([7_u8; 32]);
    assert_eq!(
        registry.grant("participant", agent, "owner", now).decision,
        Ok(())
    );
    let actor = SurfaceActor::agent(agent, "participant");
    let surface_id = SurfaceId::Document("plan".to_owned());
    let host = make_hosted_document(
        "world-poison",
        "plan",
        "participant",
        ConflictModel::LastWriterWins,
        now,
    );
    assert!(host.serializes());

    let panicked = catch_unwind(AssertUnwindSafe(|| {
        let _ = host.write(
            &actor,
            &surface_id,
            now,
            |_surfaces| -> Result<(), SurfaceError> {
                panic!("simulated writer crash");
            },
        );
    }));
    assert!(panicked.is_err());
    assert!(!host.serializes());

    // Subsequent write is refused and audited with EVENT_HOST_REFUSED.
    let refused = host.write(&actor, &surface_id, now + 1, |surfaces| {
        surfaces.edit_document(
            &registry,
            &actor,
            "plan",
            EditOp::Replace {
                text: "after-crash".to_owned(),
            },
            0,
            now + 1,
        )
    });
    assert_eq!(refused, Err(SurfaceError::HostCannotSerialize));

    // Reads continue working and see the audited refusal event.
    let host_refusal_count = host.read(|surfaces| {
        surfaces
            .events()
            .iter()
            .filter(|e| e.kind == EVENT_HOST_REFUSED)
            .count()
    });
    assert_eq!(host_refusal_count, 1);

    // Restarting from into_surfaces restores write serialization.
    let restarted = SurfaceHost::new(host.into_surfaces());
    assert!(restarted.serializes());
    let rev = restarted
        .write(&actor, &surface_id, now + 2, |surfaces| {
            surfaces.edit_document(
                &registry,
                &actor,
                "plan",
                EditOp::Replace {
                    text: "recovered".to_owned(),
                },
                0,
                now + 2,
            )
        })
        .unwrap();
    assert_eq!(rev, 1);
}
