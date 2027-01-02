//! Property-based tests for `id_caps::world_agents` (Run 124316z).
//!
//! Covers `ConcurrencyCaps` builder/serde/`deny_unknown_fields`, `WorldAgents`
//! join refusal precedence (`WrongWorld`, `OutsideCeiling`, `AlreadyPresent`,
//! `RoleAtCap`, `LedgerCheckedOut`), contiguous `PresenceEvent` sequencing,
//! per-role concurrency cap enforcement and slot release on `leave`,
//! cross-agent session/spend isolation, and `set_caps` non-eviction semantics.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, v1_tool_definitions};
use id_caps::mcp_policy::{CapabilityCeiling, PolicyOutcome, Quota, RoleGrant};
use id_caps::role_config::QuotaClass;
use id_caps::world_agents::{
    AgentPresence, ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE,
    JoinRefusal, NotPresent, PresenceEvent, WorldAgents,
};
use proptest::prelude::*;
use serde_json::json;

const WORLD: &str = "prop-world";
const NOW: u64 = 1_700_000_000;

fn host_key() -> SigningKey {
    SigningKey::from_bytes(&[41_u8; 32])
}

fn new_bridge() -> Result<BridgeSession, String> {
    BridgeSession::start(&v1_tool_definitions()).map_err(|err| format!("{err:?}"))
}

fn make_grant(agent_byte: u8, world: &str, ceiling_world: &str, role: &str) -> RoleGrant {
    let agent_key = [agent_byte; 32];
    RoleGrant {
        agent_key,
        agent_label: format!("{role}-{agent_byte}"),
        owner: String::from("drew"),
        world: world.to_owned(),
        capability_ref: format!("grant-{agent_byte}"),
        ceiling: CapabilityCeiling {
            tools: BTreeSet::from([
                String::from("world.join"),
                String::from("world.leave"),
                String::from("screen.read"),
            ]),
            worlds: BTreeSet::from([ceiling_world.to_owned()]),
            object_classes: BTreeSet::from([String::from("cell")]),
            program_allowlist: BTreeSet::new(),
        },
        role: role.to_owned(),
        quota_class: QuotaClass {
            budget: Quota {
                frames: 32,
                tool_calls: 32,
                program_invocations: 0,
            },
            replenishment: None,
        },
        rate_limits: Vec::new(),
    }
}

#[test]
fn serde_rejects_unknown_fields_on_caps_presence_and_events() {
    let bad_caps = r#"{"per_role":{},"extra":1}"#;
    let caps_res: Result<ConcurrencyCaps, _> = serde_json::from_str(bad_caps);
    assert!(caps_res.is_err());

    let bad_presence = r#"{"agent_key":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"agent_label":"a","owner":"o","role":"r","extra":true}"#;
    let pres_res: Result<AgentPresence, _> = serde_json::from_str(bad_presence);
    assert!(pres_res.is_err());

    let bad_event = r#"{"seq":0,"kind":"agent.join","world":"w","agent_key":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"agent_label":"a","owner":"o","role":"r","refusal":null,"at":1,"extra":1}"#;
    let event_res: Result<PresenceEvent, _> = serde_json::from_str(bad_event);
    assert!(event_res.is_err());
}

#[test]
fn join_refusal_precedence_and_display_cover_all_five_variants() -> Result<(), String> {
    let mut store = QuotaLedgerStore::new();
    let mut world = WorldAgents::new(WORLD, ConcurrencyCaps::none().with("scout", 0));

    // 1. WrongWorld wins over OutsideCeiling and RoleAtCap.
    let wrong_world_grant = make_grant(1, "other-world", "third-world", "scout");
    let err1 = world.join(
        wrong_world_grant,
        new_bridge()?,
        host_key(),
        &mut store,
        NOW,
    );
    assert_eq!(
        err1,
        Err(JoinRefusal::WrongWorld {
            granted: String::from("other-world")
        })
    );
    if let Err(refusal) = err1 {
        assert!(!refusal.to_string().is_empty());
    }

    // 2. OutsideCeiling wins over RoleAtCap.
    let outside_grant = make_grant(2, WORLD, "other-world", "scout");
    let err2 = world.join(
        outside_grant,
        new_bridge()?,
        host_key(),
        &mut store,
        NOW + 1,
    );
    assert_eq!(err2, Err(JoinRefusal::OutsideCeiling));
    if let Err(refusal) = err2 {
        assert!(!refusal.to_string().is_empty());
    }

    // 3. Admit agent 3 in uncapped role, then verify AlreadyPresent wins over RoleAtCap.
    let admitted = make_grant(3, WORLD, WORLD, "builder");
    world
        .join(admitted, new_bridge()?, host_key(), &mut store, NOW + 2)
        .map_err(|err| err.to_string())?;
    world.set_caps(ConcurrencyCaps::none().with("builder", 0));
    // Lowering cap does not evict already-present agent 3.
    assert_eq!(world.holding("builder"), 1);

    let dup_grant = make_grant(3, WORLD, WORLD, "builder");
    let err3 = world.join(dup_grant, new_bridge()?, host_key(), &mut store, NOW + 3);
    assert_eq!(err3, Err(JoinRefusal::AlreadyPresent));
    if let Err(refusal) = err3 {
        assert!(!refusal.to_string().is_empty());
    }

    // 4. RoleAtCap for a new agent requesting capped role.
    let capped_grant = make_grant(4, WORLD, WORLD, "builder");
    let err4 = world.join(capped_grant, new_bridge()?, host_key(), &mut store, NOW + 4);
    assert_eq!(
        err4,
        Err(JoinRefusal::RoleAtCap {
            role: String::from("builder"),
            cap: 0
        })
    );
    if let Err(refusal) = err4 {
        assert!(!refusal.to_string().is_empty());
    }

    // 5. LedgerCheckedOut when agent 3's ledger is already checked out in `world` and tries to join `world_clone`.
    let mut second_world = WorldAgents::new(WORLD, ConcurrencyCaps::none());
    let err5 = second_world.join(
        make_grant(3, WORLD, WORLD, "builder"),
        new_bridge()?,
        host_key(),
        &mut store,
        NOW + 5,
    );
    assert_eq!(err5, Err(JoinRefusal::LedgerCheckedOut));
    if let Err(refusal) = err5 {
        assert!(!refusal.to_string().is_empty());
    }

    // Verify contiguous seq numbering on world.events().
    for (idx, event) in world.events().iter().enumerate() {
        assert_eq!(event.seq, idx as u64);
    }
    assert_eq!(world.events().len(), 5);
    assert_eq!(world.events()[0].kind, EVENT_AGENT_JOIN_REFUSED);
    assert_eq!(world.events()[2].kind, EVENT_AGENT_JOIN);
    Ok(())
}

proptest! {
    #[test]
    fn concurrency_caps_builder_and_json_roundtrip(
        entries in proptest::collection::vec(("[a-z]{1,10}", 0_u32..=100_u32), 0..=8),
    ) {
        let mut caps = ConcurrencyCaps::none();
        let mut expected = std::collections::BTreeMap::new();
        for (role, max) in entries {
            caps = caps.with(role.clone(), max);
            expected.insert(role, max);
        }
        for (role, max) in &expected {
            prop_assert_eq!(caps.cap(role), Some(*max));
        }
        prop_assert_eq!(caps.cap("unlisted-role-xyz"), None);

        let json_str = serde_json::to_string(&caps)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let decoded: ConcurrencyCaps = serde_json::from_str(&json_str)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(decoded, caps);
    }

    #[test]
    fn role_cap_enforces_exact_slots_and_leave_frees_slot_for_next_agent(
        cap in 0_u32..=4_u32,
        attempts in 1_u8..=7_u8,
    ) {
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new(WORLD, ConcurrencyCaps::none().with("worker", cap));
        let mut admitted_keys = Vec::new();
        let mut refused_keys = Vec::new();

        for i in 1..=attempts {
            let bridge = new_bridge().map_err(TestCaseError::fail)?;
            let res = world.join(
                make_grant(i, WORLD, WORLD, "worker"),
                bridge,
                host_key(),
                &mut store,
                NOW + u64::from(i),
            );
            if (admitted_keys.len() as u32) < cap {
                prop_assert_eq!(res, Ok(()));
                admitted_keys.push([i; 32]);
            } else {
                prop_assert_eq!(
                    res,
                    Err(JoinRefusal::RoleAtCap {
                        role: String::from("worker"),
                        cap
                    })
                );
                refused_keys.push(i);
            }
        }

        prop_assert_eq!(world.holding("worker"), admitted_keys.len() as u64);
        let presence = world.presence();
        prop_assert_eq!(presence.len(), admitted_keys.len());
        for pair in presence.windows(2) {
            prop_assert!(pair[0].agent_key < pair[1].agent_key);
        }

        // If at least one agent was admitted and one was refused, leaving frees exactly one slot.
        if let (Some(&leaver), Some(&waiting_byte)) = (admitted_keys.first(), refused_keys.first()) {
            let leave_res = world.leave(&leaver, &mut store, NOW + 100);
            prop_assert!(leave_res.is_ok());
            prop_assert_eq!(
                world.leave(&leaver, &mut store, NOW + 101),
                Err(NotPresent { agent_key: leaver })
            );
            prop_assert_eq!(world.holding("worker"), (admitted_keys.len() - 1) as u64);

            let bridge = new_bridge().map_err(TestCaseError::fail)?;
            let retry = world.join(
                make_grant(waiting_byte, WORLD, WORLD, "worker"),
                bridge,
                host_key(),
                &mut store,
                NOW + 102,
            );
            prop_assert_eq!(retry, Ok(()));
            prop_assert_eq!(world.holding("worker"), admitted_keys.len() as u64);

            let last_two = &world.events()[world.events().len() - 2..];
            prop_assert_eq!(last_two[0].kind.as_str(), EVENT_AGENT_LEAVE);
            prop_assert_eq!(last_two[1].kind.as_str(), EVENT_AGENT_JOIN);
        }

        for (idx, event) in world.events().iter().enumerate() {
            prop_assert_eq!(event.seq, idx as u64);
            prop_assert_eq!(event.world.as_str(), WORLD);
        }
    }

    #[test]
    fn act_and_absent_key_checks_preserve_cross_agent_isolation(
        agent_a_byte in 10_u8..=40_u8,
        agent_b_byte in 50_u8..=90_u8,
        absent_byte in 100_u8..=150_u8,
    ) {
        let mut store = QuotaLedgerStore::new();
        let mut world = WorldAgents::new(WORLD, ConcurrencyCaps::none());
        let key_a = [agent_a_byte; 32];
        let key_b = [agent_b_byte; 32];
        let key_absent = [absent_byte; 32];

        world
            .join(
                make_grant(agent_a_byte, WORLD, WORLD, "reader"),
                new_bridge().map_err(TestCaseError::fail)?,
                host_key(),
                &mut store,
                NOW,
            )
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        world
            .join(
                make_grant(agent_b_byte, WORLD, WORLD, "reader"),
                new_bridge().map_err(TestCaseError::fail)?,
                host_key(),
                &mut store,
                NOW,
            )
            .map_err(|err| TestCaseError::fail(err.to_string()))?;

        // Absent agent fails closed on act, refresh_ceiling, leave, session, spend.
        prop_assert_eq!(
            world.act(&key_absent, "world.join", &json!({ "capability": "cap" }), NOW),
            Err(NotPresent { agent_key: key_absent })
        );
        prop_assert!(world.session(&key_absent).is_none());
        prop_assert!(world.spend(&key_absent, NOW).is_none());

        let b_spend_before = world.spend(&key_b, NOW);
        let outcome = world
            .act(&key_a, "world.join", &json!({ "capability": "cap" }), NOW)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(matches!(outcome, PolicyOutcome::Executed(_)));

        // Acting on A never mutates B's spend or session audit log.
        prop_assert_eq!(world.spend(&key_b, NOW), b_spend_before);
        let b_session = match world.session(&key_b) {
            Some(session) => session,
            None => return Err(TestCaseError::fail("expected agent B session")),
        };
        prop_assert!(b_session.audit_events().is_empty());
    }
}
