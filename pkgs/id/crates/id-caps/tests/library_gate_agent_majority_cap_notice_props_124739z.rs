//! Property-based tests for `library_gate`, `agent_majority`, and `cap_notice`.
//!
//! Producer batch `20261223-124739z` (Refs #4403, Refs #25105).
//!
//! ABI drift-audit scope (Run 221, 2026-12-31T10:08:48Z):
//! Pure Rust property-based test suite exercising `library_gate`, `agent_majority`,
//! and `cap_notice`; defines no `extern "C"` FFI exports, host shims, or Roc
//! platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

use std::collections::BTreeSet;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_majority::{
    Entrant, ItemOp, PresenceRoster, ProfileStore, VisitorAct, VisitorError, Visitors,
    WorldProfile, starter_visitor_role,
};
use id_caps::cap_baseline::{BaselineHistoryKind, CapBaseline};
use id_caps::cap_class::{CAP_CLASS_TABLE_VERSION, CLASS_CHAT_READ, CLASS_NET_OUT};
use id_caps::cap_diff::message_set;
use id_caps::cap_notice::{
    GRANT_ON_USE_HONESTY_LINE, NoticeChoice, apply_choice, honesty_line_for_policy,
    notice_for_diff, uncomputable_notice,
};
use id_caps::library_gate::{GateInputs, GateOutcome, GateSubreason, check_import};
use id_caps::library_manifest::PlatformRequirement;
use id_caps::library_resolution::{
    CheckedSurface, ImportSource, ResolutionOutcome, ResolutionRecord,
};
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::SurfaceActor;
use id_caps::world_agents::AgentPresence;
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn make_record(reqs: Vec<PlatformRequirement>) -> ResolutionRecord {
    ResolutionRecord {
        importing_world: "audit-world".to_owned(),
        library_name: "audit-lib".to_owned(),
        library_version: "1.0.0".to_owned(),
        manifest_hash: "blake3:audit124739z".to_owned(),
        source: ImportSource::Registry,
        declared_only: false,
        closure: Vec::new(),
        transitive_requirements: reqs,
        checked_surface: Some(CheckedSurface {
            platform: "roc-world/platform-audit".to_owned(),
            catalog_version: "2026-12".to_owned(),
        }),
        outcome: ResolutionOutcome::Resolved,
    }
}

fn setup_registry(world: &str, owner: &str, now: u64, agent_byte: u8) -> RoleRegistry {
    let mut reg = RoleRegistry::new(world);
    reg.install_starters(owner, now);
    let _ = reg.upsert(starter_visitor_role(), owner, now);
    let mut contributor = starter_visitor_role();
    contributor.name = "contributor".to_owned();
    contributor.ceiling = WorldScopes::GUEST;
    let _ = reg.upsert(contributor, owner, now);
    let _ = reg.grant("participant", AgentId([agent_byte; 32]), owner, now);
    reg
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn library_gate_uncertified_used_set_always_refuses_and_subsets_accept(
        include_roc_cap in any::<bool>(),
        include_records_read in any::<bool>(),
        certified in any::<bool>(),
    ) {
        let mut reqs = Vec::new();
        let mut names = BTreeSet::new();
        if include_roc_cap {
            reqs.push(PlatformRequirement { name: "RocCap".to_owned(), version_pin: None });
            names.insert("RocCap".to_owned());
        }
        if include_records_read {
            reqs.push(PlatformRequirement { name: "records.read".to_owned(), version_pin: None });
            names.insert("records.read".to_owned());
        }

        let rec = make_record(reqs);
        let inputs = GateInputs {
            platform_surface: names.clone(),
            world_requested: names.clone(),
            discovered_used: names,
            discovered_used_certified: certified,
            require_checked: false,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        if certified {
            prop_assert_eq!(verdict.outcome, GateOutcome::Accepted);
            prop_assert!(verdict.diagnostic.is_none());
        } else {
            prop_assert!(verdict.diagnostic.is_some());
            match verdict.outcome {
                GateOutcome::Refused(failures) => {
                    prop_assert!(
                        failures.iter().any(|f| f.subreason == GateSubreason::UncertifiedUsedSet)
                    );
                }
                other => prop_assert!(false, "expected Refused, got {other:?}"),
            }
        }
    }

    #[test]
    fn library_gate_unknown_requirement_and_missing_platform_reported_exhaustively(
        suffix in "[a-z0-9]{1,8}",
    ) {
        let unknown_name = format!("nonexistent.cap.{suffix}");
        let rec = make_record(vec![
            PlatformRequirement { name: unknown_name.clone(), version_pin: None },
            PlatformRequirement { name: "RocCap".to_owned(), version_pin: None },
        ]);
        let inputs = GateInputs {
            platform_surface: BTreeSet::new(),
            world_requested: BTreeSet::from(["RocCap".to_owned()]),
            discovered_used: BTreeSet::new(),
            discovered_used_certified: true,
            require_checked: false,
        };
        let verdict = check_import(&rec, &PROVIDER_REGISTRY, &inputs);
        prop_assert!(verdict.diagnostic.is_some());
        match verdict.outcome {
            GateOutcome::Refused(failures) => {
                let has_unknown = failures.iter().any(|f| {
                    f.subreason == GateSubreason::UnknownRequirement
                        && f.excess.iter().any(|e| e.name == unknown_name)
                });
                let has_not_on_platform = failures.iter().any(|f| {
                    f.subreason == GateSubreason::NotOnPlatform
                        && f.excess.iter().any(|e| e.name == "RocCap")
                });
                prop_assert!(has_unknown);
                prop_assert!(has_not_on_platform);
            }
            other => prop_assert!(false, "expected Refused, got {other:?}"),
        }
    }

    #[test]
    fn agent_majority_profile_visitors_and_presence_enforce_authority_invariants(
        human_byte in 10u8..200,
        agent_byte in 1u8..9,
        now in 1_000u64..1_000_000,
    ) {
        let reg = setup_registry("studio", "owner", now, agent_byte);
        let mut store = ProfileStore::new("studio", "owner");
        prop_assert_eq!(store.version(), 0);

        // Non-owner cannot change profile.
        prop_assert_eq!(
            store.set(&reg, "intruder", WorldProfile::agent_majority(), now),
            Err(VisitorError::NotOwner)
        );
        prop_assert_eq!(store.version(), 0);

        // Owner advances version monotonically.
        prop_assert_eq!(
            store.set(&reg, "owner", WorldProfile::agent_majority(), now + 1),
            Ok(1)
        );
        prop_assert_eq!(store.version(), 1);

        let human_key = [human_byte; 32];
        let agent_key = [agent_byte; 32];
        let mut visitors = Visitors::new("studio", "owner");

        // Agent key cannot be granted a human visitor role.
        prop_assert_eq!(
            visitors.grant(&reg, "owner", agent_key, "visitor", now + 2),
            Err(VisitorError::AgentAsHuman)
        );
        prop_assert!(visitors.grant(&reg, "owner", human_key, "contributor", now + 2).is_ok());

        // Visitor cannot override agent work or act on an agent-held item.
        let override_act = VisitorAct::Override {
            board: "main".to_owned(),
            item: 1,
        };
        prop_assert_eq!(
            visitors.act(&reg, &human_key, &override_act, now + 3),
            Err(VisitorError::OwnerOnly)
        );
        let agent_holder = SurfaceActor::agent(id_caps::agent_delegation::AgentId(agent_key), "participant");
        let item_act = VisitorAct::Item {
            board: "main".to_owned(),
            item: 1,
            op: ItemOp::Move,
            holder: Some(agent_holder.clone()),
        };
        prop_assert_eq!(
            visitors.act(&reg, &human_key, &item_act, now + 4),
            Err(VisitorError::AgentWorkHeld { holder: agent_holder })
        );

        // PresenceRoster rejects agent with empty owner and counts humans/agents accurately.
        let mut roster = PresenceRoster::new("studio");
        prop_assert_eq!(
            roster.enter(
                &reg,
                Entrant::Agent(AgentPresence {
                    agent_key,
                    agent_label: "bot".to_owned(),
                    owner: "   ".to_owned(),
                    role: "participant".to_owned(),
                }),
                now + 5,
            ),
            Err(VisitorError::MissingOwner)
        );
        prop_assert!(
            roster
                .enter(
                    &reg,
                    Entrant::Human {
                        key: human_key,
                        name: "Alice".to_owned(),
                        role: "contributor".to_owned(),
                    },
                    now + 6,
                )
                .is_ok()
        , "condition must hold");
        let view = roster.view(store.profile());
        prop_assert_eq!(view.humans, 1);
        prop_assert_eq!(view.agents, 0);
        prop_assert_eq!(view.lines.len(), 1);
    }

    #[test]
    fn cap_notice_uncomputable_and_choice_semantics_hold(
        world in "[a-z][a-z0-9-]{1,12}",
        is_grant_on_use in any::<bool>(),
    ) {
        let policy = if is_grant_on_use { "grant-on-use" } else { "deny" };
        prop_assert_eq!(
            honesty_line_for_policy(policy),
            if is_grant_on_use {
                Some(GRANT_ON_USE_HONESTY_LINE)
            } else {
                None
            }
        );

        let fail_closed = uncomputable_notice(&world, policy);
        prop_assert!(fail_closed.should_prompt());
        prop_assert!(fail_closed.uncomputable);
        prop_assert_eq!(fail_closed.grant_on_use, is_grant_on_use);
        prop_assert_eq!(fail_closed.client_side.len(), 1);
        prop_assert!(fail_closed.client_side[0].deniable);
        prop_assert!(fail_closed.client_side[0].load_bearing);

        // Baseline covers chat.read; new manifest adds http.fetch (server-side net.out).
        let accepted = CapBaseline::establish(
            &world,
            "rel-1",
            BTreeSet::from([CLASS_CHAT_READ.to_owned()]),
            CAP_CLASS_TABLE_VERSION,
            BaselineHistoryKind::Accept,
            "2026-12-23T12:47:39Z",
        );
        let declared = BTreeSet::from(["chat.history".to_owned(), "http.fetch".to_owned()]);
        let new_set: std::collections::BTreeSet<String> = message_set(&PROVIDER_REGISTRY, &declared, &BTreeSet::new()).iter().map(|s| s.to_string()).collect();
        let new_refs: std::collections::BTreeSet<&str> =
            new_set.iter().map(String::as_str).collect();
        let diff = accepted.evaluate(&new_refs);
        let notice = notice_for_diff(
            &world,
            &PROVIDER_REGISTRY,
            &declared,
            &BTreeSet::new(),
            &BTreeSet::new(),
            &diff,
            &[],
            policy,
        );
        prop_assert!(notice.should_prompt());
        prop_assert!(notice.server_side.iter().any(|l| l.class == CLASS_NET_OUT && !l.deniable));

        // DontConnect never connects or remembers; ConnectOnce connects without remembering.
        let dont = apply_choice(NoticeChoice::DontConnect, &notice, &new_set, &BTreeSet::new());
        prop_assert!(!dont.connects);
        prop_assert!(dont.remembered.is_none());

        let once = apply_choice(NoticeChoice::ConnectOnce, &notice, &new_set, &BTreeSet::new());
        prop_assert!(once.connects);
        prop_assert!(once.remembered.is_none());

        // Denying a non-deniable server-side class is ignored on ConnectAndRemember.
        let denied_server = BTreeSet::from([CLASS_NET_OUT]);
        let remembered = apply_choice(
            NoticeChoice::ConnectAndRemember,
            &notice,
            &new_set,
            &denied_server,
        );
        prop_assert!(remembered.connects);
        prop_assert!(!remembered.load_bearing_refusal);
        prop_assert_eq!(remembered.remembered, Some(new_set));
    }
}
