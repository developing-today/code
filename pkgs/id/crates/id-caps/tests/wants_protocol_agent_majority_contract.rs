//! Contract tests pinning `id_caps::agent_majority` (#10052, parent #6302,
//! #22394) against `WANTS_PROTOCOL.md`.
//!
//! `pkgs/id/crates/id-caps/src/agent_majority.rs` is publicly exported by
//! `id-caps` while `WANTS_PROTOCOL.md` currently has zero mentions of
//! `agent_majority`, `WorldProfile`, `ProfileStore`, `Visitors`,
//! `PresenceRoster`, or `visitor_summary`. These contract tests pin the live
//! wire constants, error codes, profile serde/validation, visitor ceiling and
//! override rules, presence honesty, and audit-log delta summaries.

use std::error::Error;

use id_caps::agent_delegation::AgentId;
use id_caps::agent_majority::{
    DEFAULT_SUMMARY_CADENCE_SECS, EVENT_OWNER_OVERRIDE, EVENT_PRESENCE_ENTER, EVENT_PROFILE_SET,
    EVENT_VISITOR_ACT, EVENT_VISITOR_GRANT, EVENT_VISITOR_REVOKE, Entrant, ItemOp,
    MAX_REASON_BYTES, ParticipantKind, PresenceRoster, ProfileStore, ReviewProminence,
    VISITOR_ROLE, VisitorAct, VisitorDefaults, VisitorError, Visitors, WorldProfile,
    starter_visitor_role, visitor_summary,
};
use id_caps::population_budget::EventBudget;
use id_caps::role_config::RoleRegistry;
use id_caps::work_surfaces::{
    BoardDefinition, BoardPermissions, ItemDraft, SurfaceActor, SurfaceError, SurfaceId,
    WorkSurfaces,
};
use id_caps::world_agents::AgentPresence;
use id_caps::world_caps::MAX_NAME_BYTES;
use id_caps::world_powers::WorldPowers;
use id_caps::world_scopes::WorldScopes;

type TestResult = Result<(), Box<dyn Error>>;

const WORLD: &str = "studio";
const OWNER: &str = "owner";
const T0: u64 = 1_800_000_000;
const HUMAN_A: [u8; 32] = [0xA0; 32];
const HUMAN_B: [u8; 32] = [0xA1; 32];

fn agent_id(byte: u8) -> AgentId {
    AgentId([byte; 32])
}

fn agent_presence(byte: u8, label: &str, owner: &str) -> AgentPresence {
    AgentPresence {
        agent_key: [byte; 32],
        agent_label: String::from(label),
        owner: String::from(owner),
        role: String::from("participant"),
    }
}

fn build_registry() -> Result<RoleRegistry, String> {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters(OWNER, T0);
    if let Err(err) = registry.upsert(starter_visitor_role(), OWNER, T0).decision {
        return Err(format!("upsert starter_visitor_role failed: {err:?}"));
    }
    let mut contributor = starter_visitor_role();
    contributor.name = String::from("contributor");
    contributor.ceiling = WorldScopes::GUEST;
    if let Err(err) = registry.upsert(contributor, OWNER, T0).decision {
        return Err(format!("upsert contributor failed: {err:?}"));
    }
    for byte in [1, 2] {
        if let Err(err) = registry
            .grant("participant", agent_id(byte), OWNER, T0)
            .decision
        {
            return Err(format!("grant participant failed: {err:?}"));
        }
    }
    Ok(registry)
}

fn build_surfaces_with_claim(registry: &RoleRegistry) -> Result<WorkSurfaces, String> {
    let mut surfaces = WorkSurfaces::new(WORLD);
    let mut board = BoardDefinition::starter("work");
    board.roles.insert(
        String::from("contributor"),
        BoardPermissions {
            read: true,
            claim: true,
            ..BoardPermissions::default()
        },
    );
    surfaces
        .define_board(&SurfaceActor::owner(OWNER), board, T0)
        .map_err(|err| format!("define_board failed: {err:?}"))?;

    let worker = SurfaceActor::agent(agent_id(1), "participant");
    surfaces
        .create_item(
            registry,
            &worker,
            "work",
            ItemDraft {
                title: String::from("index the archive"),
                ..ItemDraft::default()
            },
            T0,
        )
        .map_err(|err| format!("create_item failed: {err:?}"))?;
    surfaces
        .claim(registry, &worker, "work", 1, 1, T0 + 1)
        .map_err(|err| format!("claim failed: {err:?}"))?;
    Ok(surfaces)
}

#[test]
fn constants_and_error_codes_match_wire_contract() {
    assert_eq!(EVENT_PROFILE_SET, "world.profile.set");
    assert_eq!(EVENT_VISITOR_GRANT, "visitor.grant");
    assert_eq!(EVENT_VISITOR_REVOKE, "visitor.revoke");
    assert_eq!(EVENT_VISITOR_ACT, "visitor.act");
    assert_eq!(EVENT_OWNER_OVERRIDE, "visitor.owner_override");
    assert_eq!(EVENT_PRESENCE_ENTER, "presence.enter");

    assert_eq!(VISITOR_ROLE, "visitor");
    assert_eq!(DEFAULT_SUMMARY_CADENCE_SECS, 900);
    assert_eq!(MAX_REASON_BYTES, 1024);

    let worker = SurfaceActor::agent(agent_id(1), "participant");
    let cases = [
        (VisitorError::NotOwner, "not_owner"),
        (VisitorError::BadProfile, "bad_profile"),
        (VisitorError::UnknownRole, "unknown_role"),
        (VisitorError::NotAVisitor, "not_a_visitor"),
        (VisitorError::AlreadyGranted, "already_granted"),
        (
            VisitorError::OutsideCeiling {
                needed: WorldScopes::CHAT,
            },
            "outside_ceiling",
        ),
        (
            VisitorError::AgentWorkHeld { holder: worker },
            "agent_work_held",
        ),
        (VisitorError::OwnerOnly, "owner_only"),
        (VisitorError::BadReason, "bad_reason"),
        (
            VisitorError::Surface(SurfaceError::NotHolder),
            "surface_refused",
        ),
        (VisitorError::AgentAsHuman, "agent_as_human"),
        (VisitorError::MissingOwner, "missing_owner"),
        (VisitorError::BadName, "bad_name"),
    ];
    for (err, expected) in cases {
        assert_eq!(err.code(), expected);
    }
}

#[test]
fn starter_visitor_role_and_profile_serde_contract() -> TestResult {
    let role = starter_visitor_role();
    assert_eq!(role.name, VISITOR_ROLE);
    assert_eq!(role.ceiling, WorldScopes::JOIN.union(WorldScopes::CHAT));
    assert_eq!(role.quota_class.budget.frames, 500);
    assert_eq!(role.quota_class.budget.tool_calls, 500);
    assert_eq!(role.quota_class.budget.program_invocations, 0);
    assert_eq!(role.quota_class.replenishment, None);
    assert_eq!(role.powers, WorldPowers::EMPTY);

    let ordinary = WorldProfile::ordinary();
    assert!(!ordinary.agent_majority);
    assert_eq!(ordinary.visitor_role, VISITOR_ROLE);
    assert_eq!(ordinary.visitor_defaults, VisitorDefaults::default());
    assert!(!ordinary.visitor_defaults.presence_emphasis);
    assert_eq!(
        ordinary.visitor_defaults.review_prominence,
        ReviewProminence::Normal
    );

    let majority = WorldProfile::agent_majority();
    assert!(majority.agent_majority);
    assert!(majority.visitor_defaults.presence_emphasis);
    assert_eq!(
        majority.visitor_defaults.review_prominence,
        ReviewProminence::Prominent
    );

    // Unlimited population policy is omitted from JSON; unknown fields like `transport` fail.
    let mut json = serde_json::to_value(&majority)?;
    assert!(json.get("population").is_none());
    let roundtrip: WorldProfile = serde_json::from_value(json.clone())?;
    assert_eq!(roundtrip, majority);

    json["transport"] = serde_json::json!("relay");
    assert!(serde_json::from_value::<WorldProfile>(json).is_err());
    Ok(())
}

#[test]
fn profile_store_enforces_owner_validation_population_policy_and_audit() -> TestResult {
    let registry = build_registry()?;
    let mut store = ProfileStore::new(WORLD, OWNER);
    assert_eq!(store.version(), 0);
    assert!(!store.profile().agent_majority);

    assert_eq!(
        store.set(&registry, "mallory", WorldProfile::agent_majority(), T0),
        Err(VisitorError::NotOwner)
    );

    let mut bad_role = WorldProfile::agent_majority();
    bad_role.visitor_role = String::from("ghost");
    assert_eq!(
        store.set(&registry, OWNER, bad_role, T0),
        Err(VisitorError::UnknownRole)
    );

    let mut zero_cadence = WorldProfile::agent_majority();
    zero_cadence.visitor_defaults.summary_cadence_secs = 0;
    assert_eq!(
        store.set(&registry, OWNER, zero_cadence, T0),
        Err(VisitorError::BadProfile)
    );

    let mut bad_window = WorldProfile::agent_majority();
    bad_window.population.event_budgets.insert(
        String::from(VISITOR_ROLE),
        EventBudget {
            events: 10,
            window_secs: 0,
        },
    );
    assert_eq!(
        store.set(&registry, OWNER, bad_window, T0),
        Err(VisitorError::BadProfile)
    );

    let mut limited = WorldProfile::agent_majority();
    limited
        .population
        .population_caps
        .insert(String::from(VISITOR_ROLE), 4);
    limited.population.event_budgets.insert(
        String::from(VISITOR_ROLE),
        EventBudget {
            events: 30,
            window_secs: 60,
        },
    );
    assert_eq!(store.set(&registry, OWNER, limited.clone(), T0 + 1), Ok(1));
    assert_eq!(store.version(), 1);
    assert_eq!(store.profile(), &limited);

    let doc = store.to_json();
    assert_eq!(doc["world"], WORLD);
    assert_eq!(doc["version"], 1);
    assert_eq!(
        doc["profile"]["population"]["population_caps"]["visitor"],
        4
    );

    let outcomes: Vec<&str> = store.events().iter().map(|e| e.outcome.as_str()).collect();
    assert_eq!(
        outcomes,
        [
            "refused:not_owner",
            "refused:unknown_role",
            "refused:bad_profile",
            "refused:bad_profile",
            "executed",
        ]
    );
    Ok(())
}

#[test]
fn visitor_acts_follow_live_role_ceiling_and_block_agent_promotion() -> TestResult {
    let mut registry = build_registry()?;
    let mut visitors = Visitors::new(WORLD, OWNER);

    assert_eq!(
        VisitorAct::Observe {
            surface: SurfaceId::Board(String::from("work")),
        }
        .needed_scope(),
        Some(WorldScopes::JOIN)
    );
    assert_eq!(VisitorAct::PostChat.needed_scope(), Some(WorldScopes::CHAT));
    assert_eq!(
        VisitorAct::Review {
            document: String::from("plan"),
        }
        .needed_scope(),
        Some(WorldScopes::INPUT)
    );
    assert_eq!(
        VisitorAct::Override {
            board: String::from("work"),
            item: 1,
        }
        .needed_scope(),
        None
    );

    assert_eq!(
        visitors.grant(&registry, "mallory", HUMAN_A, VISITOR_ROLE, T0),
        Err(VisitorError::NotOwner)
    );
    assert_eq!(
        visitors.grant(&registry, OWNER, agent_id(1).0, VISITOR_ROLE, T0),
        Err(VisitorError::AgentAsHuman)
    );
    assert_eq!(
        visitors.grant(&registry, OWNER, HUMAN_A, VISITOR_ROLE, T0),
        Ok(())
    );
    assert!(visitors.is_visitor(&HUMAN_A));
    assert_eq!(visitors.grants().len(), 1);
    assert_eq!(
        visitors.grant(&registry, OWNER, HUMAN_A, VISITOR_ROLE, T0),
        Err(VisitorError::AlreadyGranted)
    );

    // Starter visitor can observe and chat, but cannot review or override.
    assert_eq!(
        visitors.act(&registry, &HUMAN_A, &VisitorAct::PostChat, T0),
        Ok(())
    );
    assert_eq!(
        visitors.act(
            &registry,
            &HUMAN_A,
            &VisitorAct::Review {
                document: String::from("plan"),
            },
            T0,
        ),
        Err(VisitorError::OutsideCeiling {
            needed: WorldScopes::INPUT,
        })
    );
    assert_eq!(
        visitors.act(
            &registry,
            &HUMAN_A,
            &VisitorAct::Override {
                board: String::from("work"),
                item: 1,
            },
            T0,
        ),
        Err(VisitorError::OwnerOnly)
    );

    // Narrowing the role in the registry takes effect on the very next act.
    let mut narrowed = starter_visitor_role();
    narrowed.ceiling = WorldScopes::JOIN;
    if let Err(err) = registry.upsert(narrowed, OWNER, T0 + 1).decision {
        return Err(format!("upsert narrowed role failed: {err:?}").into());
    }
    assert_eq!(
        visitors.act(&registry, &HUMAN_A, &VisitorAct::PostChat, T0 + 1),
        Err(VisitorError::OutsideCeiling {
            needed: WorldScopes::CHAT,
        })
    );

    // Granting the same key an agent role immediately blocks human visitor acts.
    if let Err(err) = registry
        .grant("participant", AgentId(HUMAN_A), OWNER, T0 + 2)
        .decision
    {
        return Err(format!("promote key to agent failed: {err:?}").into());
    }
    assert_eq!(
        visitors.act(
            &registry,
            &HUMAN_A,
            &VisitorAct::Observe {
                surface: SurfaceId::Document(String::from("plan")),
            },
            T0 + 2,
        ),
        Err(VisitorError::AgentAsHuman)
    );

    assert_eq!(visitors.revoke(OWNER, &HUMAN_A, T0 + 3), Ok(()));
    assert!(!visitors.is_visitor(&HUMAN_A));
    assert_eq!(
        visitors.revoke(OWNER, &HUMAN_A, T0 + 4),
        Err(VisitorError::NotAVisitor)
    );
    Ok(())
}

#[test]
fn no_silent_override_and_audited_owner_override_lifecycle() -> TestResult {
    let registry = build_registry()?;
    let mut surfaces = build_surfaces_with_claim(&registry)?;
    let mut visitors = Visitors::new(WORLD, OWNER);
    assert_eq!(
        visitors.grant(&registry, OWNER, HUMAN_B, "contributor", T0),
        Ok(())
    );
    let worker = SurfaceActor::agent(agent_id(1), "participant");

    // Even with contributor ceiling (WorldScopes::GUEST), agent-held items are refused.
    for op in [ItemOp::Claim, ItemOp::Release, ItemOp::Move] {
        assert_eq!(
            visitors.act(
                &registry,
                &HUMAN_B,
                &VisitorAct::Item {
                    board: String::from("work"),
                    item: 1,
                    op,
                    holder: Some(worker.clone()),
                },
                T0 + 2,
            ),
            Err(VisitorError::AgentWorkHeld {
                holder: worker.clone(),
            })
        );
    }

    // Unheld items are permitted for a contributor.
    assert_eq!(
        visitors.act(
            &registry,
            &HUMAN_B,
            &VisitorAct::Item {
                board: String::from("work"),
                item: 2,
                op: ItemOp::Claim,
                holder: None,
            },
            T0 + 2,
        ),
        Ok(())
    );

    // Owner override rejects non-owner, blank reason, and overlong reason.
    assert_eq!(
        visitors.owner_override(
            &mut surfaces,
            &registry,
            "mallory",
            "work",
            1,
            "stuck",
            T0 + 3,
        ),
        Err(VisitorError::NotOwner)
    );
    assert_eq!(
        visitors.owner_override(&mut surfaces, &registry, OWNER, "work", 1, "   ", T0 + 3),
        Err(VisitorError::BadReason)
    );
    let too_long = "x".repeat(MAX_REASON_BYTES + 1);
    assert_eq!(
        visitors.owner_override(
            &mut surfaces,
            &registry,
            OWNER,
            "work",
            1,
            &too_long,
            T0 + 3
        ),
        Err(VisitorError::BadReason)
    );

    // Valid owner override releases the claim and records the reason.
    assert_eq!(
        visitors.owner_override(
            &mut surfaces,
            &registry,
            OWNER,
            "work",
            1,
            "agent stalled overnight",
            T0 + 4,
        ),
        Ok(())
    );
    let board = surfaces
        .board(&registry, &SurfaceActor::owner(OWNER), "work", T0 + 4)
        .map_err(|err| format!("read board failed: {err:?}"))?;
    assert!(board.items[0].claim.is_none());

    let last = visitors
        .events()
        .last()
        .ok_or("expected owner_override audit event")?;
    assert_eq!(last.kind, EVENT_OWNER_OVERRIDE);
    assert_eq!(last.outcome, "executed");
    assert_eq!(last.note.as_deref(), Some("agent stalled overnight"));

    // Second override on the already-released item propagates SurfaceError::NotHolder.
    assert_eq!(
        visitors.owner_override(&mut surfaces, &registry, OWNER, "work", 1, "again", T0 + 5),
        Err(VisitorError::Surface(SurfaceError::NotHolder))
    );
    Ok(())
}

#[test]
fn presence_roster_enforces_honesty_validation_and_profile_ordering() -> TestResult {
    let registry = build_registry()?;
    let mut roster = PresenceRoster::new(WORLD);

    assert_eq!(
        roster.enter(
            &registry,
            Entrant::Agent(agent_presence(7, "ghost", " ")),
            T0
        ),
        Err(VisitorError::MissingOwner)
    );
    let long_name = "a".repeat(MAX_NAME_BYTES + 1);
    assert_eq!(
        roster.enter(
            &registry,
            Entrant::Human {
                key: HUMAN_A,
                name: long_name,
                role: String::from(VISITOR_ROLE),
            },
            T0,
        ),
        Err(VisitorError::BadName)
    );

    assert_eq!(
        roster.enter(
            &registry,
            Entrant::Agent(agent_presence(1, "indexer", "Ada")),
            T0
        ),
        Ok(())
    );
    assert_eq!(
        roster.enter(
            &registry,
            Entrant::Agent(agent_presence(9, "scribe", "Ada")),
            T0
        ),
        Ok(())
    );

    // Both a registry-granted agent (1) and a live present agent (9) cannot enter as human.
    for key in [[1; 32], [9; 32]] {
        assert_eq!(
            roster.enter(
                &registry,
                Entrant::Human {
                    key,
                    name: String::from("Human Alias"),
                    role: String::from(VISITOR_ROLE),
                },
                T0,
            ),
            Err(VisitorError::AgentAsHuman)
        );
    }

    assert_eq!(
        roster.enter(
            &registry,
            Entrant::Human {
                key: HUMAN_A,
                name: String::from("zara"),
                role: String::from(VISITOR_ROLE),
            },
            T0,
        ),
        Ok(())
    );

    // Agent-majority with presence_emphasis puts humans first despite alphabetical order.
    let maj_view = roster.view(&WorldProfile::agent_majority());
    assert_eq!((maj_view.agents, maj_view.humans), (2, 1));
    assert_eq!(maj_view.lines[0].kind, ParticipantKind::Human);
    assert_eq!(maj_view.lines[0].name, "zara");
    assert_eq!(maj_view.lines[0].display, "zara (visitor)");
    assert_eq!(maj_view.lines[1].kind, ParticipantKind::Agent);
    assert_eq!(maj_view.lines[1].owner.as_deref(), Some("Ada"));
    assert!(maj_view.lines[1].display.contains("agent of Ada"));
    assert_eq!(
        maj_view.agents_by_owner.get("Ada"),
        Some(&vec![String::from("indexer"), String::from("scribe")])
    );

    // Ordinary profile sorts purely by name ("indexer" < "scribe" < "zara").
    let ord_view = roster.view(&WorldProfile::ordinary());
    let ord_names: Vec<&str> = ord_view.lines.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(ord_names, ["indexer", "scribe", "zara"]);

    roster.leave(&HUMAN_A);
    assert_eq!(roster.view(&WorldProfile::ordinary()).humans, 0);
    Ok(())
}

#[test]
fn visitor_summary_renders_audit_delta_refusals_and_stalled_claims() -> TestResult {
    let registry = build_registry()?;
    let mut surfaces = build_surfaces_with_claim(&registry)?;
    let mut visitors = Visitors::new(WORLD, OWNER);
    assert_eq!(
        visitors.grant(&registry, OWNER, HUMAN_A, VISITOR_ROLE, T0),
        Ok(())
    );

    assert_eq!(
        visitors.arrive(&HUMAN_B, surfaces.events(), T0),
        Err(VisitorError::NotAVisitor)
    );

    let first = visitors
        .arrive(&HUMAN_A, surfaces.events(), T0 + 1)
        .map_err(|err| format!("first arrive failed: {err:?}"))?;
    assert_eq!(first.since, None);
    assert!(!first.is_quiet());
    let work_id = SurfaceId::Board(String::from("work"));
    let first_delta = first
        .surfaces
        .get(&work_id)
        .ok_or("expected board work delta on first visit")?;
    assert_eq!(first_delta.executed.values().sum::<u64>(), 3);

    visitors.depart(&HUMAN_A, T0 + 1);
    assert_eq!(visitors.last_seen(&HUMAN_A), Some(T0 + 1));

    let quiet = visitors
        .arrive(&HUMAN_A, surfaces.events(), T0 + 2)
        .map_err(|err| format!("quiet arrive failed: {err:?}"))?;
    assert!(quiet.is_quiet());
    assert_eq!(quiet.to_text(), "nothing changed since your last visit");

    // Expire the claim lease and trigger a refused act after depart.
    let expire_at = T0 + 1 + 3_600;
    surfaces.expire_claims(expire_at);
    let other_agent = SurfaceActor::agent(agent_id(2), "participant");
    assert!(
        surfaces
            .release(&registry, &other_agent, "work", 1, expire_at + 1)
            .is_err()
    );

    let delta = visitors
        .arrive(&HUMAN_A, surfaces.events(), expire_at + 1)
        .map_err(|err| format!("post-expiry arrive failed: {err:?}"))?;
    assert_eq!(delta.since, Some(T0 + 1));
    assert_eq!(
        delta,
        visitor_summary(surfaces.events(), Some(T0 + 1), expire_at + 1)
    );
    let board_delta = delta
        .surfaces
        .get(&work_id)
        .ok_or("expected board work delta after claim expiry")?;
    assert!(board_delta.stalled_items.contains(&1));
    assert_eq!(board_delta.refused, 1);
    let rendered = delta.to_text();
    assert!(rendered.contains("stalled #1"));
    assert!(rendered.contains("1 refused"));
    Ok(())
}
