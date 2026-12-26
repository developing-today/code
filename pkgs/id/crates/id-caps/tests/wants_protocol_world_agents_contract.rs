//! WANTS_PROTOCOL.md drift-check contract tests for `id_caps::world_agents`.
//!
//! `pkgs/id/crates/id-caps/src/world_agents.rs` (1,139 lines) defines multi-agent
//! world presence, concurrency caps, join refusal taxonomy, per-agent session
//! isolation, owner-side ceiling refresh, and one-shot owner review hooks, yet
//! currently has 0 mentions in `pkgs/id/crates/id-caps/WANTS_PROTOCOL.md`.
//!
//! These contract tests pin the live wire shapes, event constants, refusal
//! precedence, session isolation, and serde invariants until `WANTS_PROTOCOL.md`
//! documents `world_agents` normatively.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_caps::agent_quota_ledger::QuotaLedgerStore;
use id_caps::mcp_bridge::{BridgeSession, ToolAction, v1_tool_definitions};
use id_caps::mcp_policy::{
    CapabilityCeiling, PolicyOutcome, PolicyRefusal, Quota, RefusalKind, RoleGrant,
};
use id_caps::owner_review::{ReviewError, ReviewQueue};
use id_caps::role_config::{QuotaClass, ReviewPolicy};
use id_caps::world_agents::{
    AgentPresence, ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE,
    JoinRefusal, NotPresent, PresenceEvent, WorldAgents,
};
use proptest::prelude::*;
use serde_json::json;

const NOW: u64 = 1_700_000_000;
const WORLD: &str = "contract-world";
const AGENT_A: [u8; 32] = [11; 32];
const AGENT_B: [u8; 32] = [22; 32];
const AGENT_C: [u8; 32] = [33; 32];

fn host_key() -> SigningKey {
    SigningKey::from_bytes(&[9; 32])
}

fn bridge() -> Result<BridgeSession, String> {
    BridgeSession::start(&v1_tool_definitions())
        .map_err(|err| format!("failed to start v1 bridge session: {err:?}"))
}

fn make_grant(agent: [u8; 32], role: &str, tools: &[&str]) -> RoleGrant {
    RoleGrant {
        agent_key: agent,
        agent_label: format!("{role}-label"),
        owner: "owner-1".to_owned(),
        world: WORLD.to_owned(),
        capability_ref: format!("cap-ref-{}", agent[0]),
        ceiling: CapabilityCeiling {
            tools: tools.iter().map(|tool| (*tool).to_owned()).collect(),
            worlds: BTreeSet::from([WORLD.to_owned()]),
            object_classes: BTreeSet::from(["cell".to_owned()]),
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
fn world_agents_constants_and_serde_wire_contract() -> Result<(), String> {
    if EVENT_AGENT_JOIN != "agent.join" {
        return Err(format!("unexpected EVENT_AGENT_JOIN: {EVENT_AGENT_JOIN}"));
    }
    if EVENT_AGENT_JOIN_REFUSED != "agent.join_refused" {
        return Err(format!(
            "unexpected EVENT_AGENT_JOIN_REFUSED: {EVENT_AGENT_JOIN_REFUSED}"
        ));
    }
    if EVENT_AGENT_LEAVE != "agent.leave" {
        return Err(format!("unexpected EVENT_AGENT_LEAVE: {EVENT_AGENT_LEAVE}"));
    }

    let caps = ConcurrencyCaps::none()
        .with("participant", 2)
        .with("editor", 1);
    if caps.cap("participant") != Some(2)
        || caps.cap("editor") != Some(1)
        || caps.cap("observer").is_some()
    {
        return Err(format!("unexpected ConcurrencyCaps lookup: {caps:?}"));
    }

    let caps_json = serde_json::to_string(&caps)
        .map_err(|err| format!("failed to serialize ConcurrencyCaps: {err}"))?;
    let caps_rt: ConcurrencyCaps = serde_json::from_str(&caps_json)
        .map_err(|err| format!("failed to deserialize ConcurrencyCaps: {err}"))?;
    if caps_rt != caps {
        return Err(format!("ConcurrencyCaps roundtrip mismatch: {caps_rt:?}"));
    }

    // ConcurrencyCaps enforces #[serde(deny_unknown_fields)].
    let unknown_field = serde_json::from_str::<ConcurrencyCaps>(
        r#"{"per_role":{"participant":1},"extra_field":true}"#,
    );
    if unknown_field.is_ok() {
        return Err("ConcurrencyCaps must reject unknown JSON fields".to_owned());
    }

    let refusals = [
        (
            JoinRefusal::WrongWorld {
                granted: "other-world".to_owned(),
            },
            "wrong_world",
        ),
        (JoinRefusal::OutsideCeiling, "outside_ceiling"),
        (JoinRefusal::AlreadyPresent, "already_present"),
        (
            JoinRefusal::RoleAtCap {
                role: "participant".to_owned(),
                cap: 1,
            },
            "role_at_cap",
        ),
        (JoinRefusal::LedgerCheckedOut, "ledger_checked_out"),
    ];

    for (refusal, expected_tag) in refusals {
        let value = serde_json::to_value(&refusal)
            .map_err(|err| format!("failed to serialize JoinRefusal: {err}"))?;
        let actual_tag = value.get("reason").and_then(serde_json::Value::as_str);
        if actual_tag != Some(expected_tag) {
            return Err(format!(
                "expected JoinRefusal reason tag {expected_tag}, got {actual_tag:?}"
            ));
        }
        let rt: JoinRefusal = serde_json::from_value(value)
            .map_err(|err| format!("failed to deserialize JoinRefusal: {err}"))?;
        if rt != refusal {
            return Err(format!(
                "JoinRefusal roundtrip mismatch: {rt:?} != {refusal:?}"
            ));
        }
        let rendered = format!("{refusal}");
        if rendered.is_empty() {
            return Err(format!("JoinRefusal Display was empty for {refusal:?}"));
        }
    }

    let presence = AgentPresence {
        agent_key: AGENT_A,
        agent_label: "archivist-label".to_owned(),
        owner: "owner-1".to_owned(),
        role: "archivist".to_owned(),
    };
    let presence_json = serde_json::to_string(&presence)
        .map_err(|err| format!("failed to serialize AgentPresence: {err}"))?;
    let presence_rt: AgentPresence = serde_json::from_str(&presence_json)
        .map_err(|err| format!("failed to deserialize AgentPresence: {err}"))?;
    if presence_rt != presence {
        return Err(format!("AgentPresence roundtrip mismatch: {presence_rt:?}"));
    }

    let event = PresenceEvent {
        seq: 0,
        kind: EVENT_AGENT_JOIN.to_owned(),
        world: WORLD.to_owned(),
        agent_key: AGENT_A,
        agent_label: "archivist-label".to_owned(),
        owner: "owner-1".to_owned(),
        role: "archivist".to_owned(),
        refusal: None,
        at: NOW,
    };
    let event_json = serde_json::to_string(&event)
        .map_err(|err| format!("failed to serialize PresenceEvent: {err}"))?;
    let event_rt: PresenceEvent = serde_json::from_str(&event_json)
        .map_err(|err| format!("failed to deserialize PresenceEvent: {err}"))?;
    if event_rt != event {
        return Err(format!("PresenceEvent roundtrip mismatch: {event_rt:?}"));
    }

    let not_present = NotPresent { agent_key: AGENT_C };
    if format!("{not_present}").is_empty() {
        return Err("NotPresent Display must be non-empty".to_owned());
    }

    Ok(())
}

#[test]
fn world_agents_join_refusal_precedence_and_caps_update_contract() -> Result<(), String> {
    let mut store = QuotaLedgerStore::new();
    let mut world = WorldAgents::new(WORLD, ConcurrencyCaps::none().with("participant", 1));
    if world.world() != WORLD {
        return Err(format!("unexpected world id: {}", world.world()));
    }
    if world.caps().cap("participant") != Some(1) {
        return Err(format!("unexpected initial caps: {:?}", world.caps()));
    }

    // 1. WrongWorld takes precedence even if ceiling worlds is empty.
    let mut wrong_world = make_grant(AGENT_A, "participant", &["world.join"]);
    wrong_world.world = "other-world".to_owned();
    wrong_world.ceiling.worlds.clear();
    let err = world.join(wrong_world, bridge()?, host_key(), &mut store, NOW);
    if err
        != Err(JoinRefusal::WrongWorld {
            granted: "other-world".to_owned(),
        })
    {
        return Err(format!("expected WrongWorld, got {err:?}"));
    }

    // 2. OutsideCeiling when world matches grant.world but not grant.ceiling.worlds.
    let mut outside = make_grant(AGENT_A, "participant", &["world.join"]);
    outside.ceiling.worlds.clear();
    let err = world.join(outside, bridge()?, host_key(), &mut store, NOW + 1);
    if err != Err(JoinRefusal::OutsideCeiling) {
        return Err(format!("expected OutsideCeiling, got {err:?}"));
    }

    // 3. Valid join succeeds and increments holding("participant") to 1.
    world
        .join(
            make_grant(AGENT_A, "participant", &["world.join", "screen.read"]),
            bridge()?,
            host_key(),
            &mut store,
            NOW + 2,
        )
        .map_err(|err| format!("expected AGENT_A join to succeed: {err}"))?;
    if world.holding("participant") != 1 {
        return Err(format!(
            "expected holding == 1, got {}",
            world.holding("participant")
        ));
    }

    // 4. AlreadyPresent takes precedence over RoleAtCap for the same agent key.
    let err = world.join(
        make_grant(AGENT_A, "participant", &["world.join"]),
        bridge()?,
        host_key(),
        &mut store,
        NOW + 3,
    );
    if err != Err(JoinRefusal::AlreadyPresent) {
        return Err(format!("expected AlreadyPresent, got {err:?}"));
    }

    // 5. RoleAtCap refuses a distinct agent when the role is at its concurrency cap.
    let err = world.join(
        make_grant(AGENT_B, "participant", &["world.join"]),
        bridge()?,
        host_key(),
        &mut store,
        NOW + 4,
    );
    if err
        != Err(JoinRefusal::RoleAtCap {
            role: "participant".to_owned(),
            cap: 1,
        })
    {
        return Err(format!("expected RoleAtCap, got {err:?}"));
    }

    // 6. LedgerCheckedOut refuses opening the same agent's ledger in a twin WorldAgents table.
    let mut twin = WorldAgents::new(WORLD, ConcurrencyCaps::none());
    let err = twin.join(
        make_grant(AGENT_A, "participant", &["world.join"]),
        bridge()?,
        host_key(),
        &mut store,
        NOW + 5,
    );
    if err != Err(JoinRefusal::LedgerCheckedOut) {
        return Err(format!("expected LedgerCheckedOut, got {err:?}"));
    }

    // 7. set_caps governs subsequent joins without evicting already-present agents.
    world.set_caps(ConcurrencyCaps::none().with("participant", 2));
    world
        .join(
            make_grant(AGENT_B, "participant", &["world.join", "chat.post"]),
            bridge()?,
            host_key(),
            &mut store,
            NOW + 6,
        )
        .map_err(|err| format!("expected AGENT_B join after cap raise: {err}"))?;
    if world.holding("participant") != 2 {
        return Err(format!(
            "expected holding == 2, got {}",
            world.holding("participant")
        ));
    }

    // Verify monotonic event seqs 0..N on world.events().
    for (idx, ev) in world.events().iter().enumerate() {
        if ev.seq != u64::try_from(idx).map_err(|err| format!("index overflow: {err}"))? {
            return Err(format!("non-monotonic presence seq at {idx}: {ev:?}"));
        }
    }

    Ok(())
}

#[test]
fn world_agents_isolation_refresh_and_leave_rejoin_contract() -> Result<(), String> {
    let mut store = QuotaLedgerStore::new();
    let mut world = WorldAgents::new(WORLD, ConcurrencyCaps::none());

    world
        .join(
            make_grant(AGENT_A, "observer", &["world.join", "screen.read"]),
            bridge()?,
            host_key(),
            &mut store,
            NOW,
        )
        .map_err(|err| format!("AGENT_A join failed: {err}"))?;
    world
        .join(
            make_grant(
                AGENT_B,
                "participant",
                &["world.join", "screen.read", "chat.post"],
            ),
            bridge()?,
            host_key(),
            &mut store,
            NOW,
        )
        .map_err(|err| format!("AGENT_B join failed: {err}"))?;

    // Presence is ordered by agent_key (BTreeMap).
    let keys: Vec<[u8; 32]> = world.presence().iter().map(|p| p.agent_key).collect();
    if keys != vec![AGENT_A, AGENT_B] {
        return Err(format!("unexpected presence ordering: {keys:?}"));
    }

    // Absent agent calls return NotPresent.
    if world.act(&AGENT_C, "screen.read", &json!({}), NOW) != Err(NotPresent { agent_key: AGENT_C })
    {
        return Err("act for absent agent must return NotPresent".to_owned());
    }
    if world.session(&AGENT_C).is_some() || world.spend(&AGENT_C, NOW).is_some() {
        return Err("absent agent must have None session and spend".to_owned());
    }

    // Observe a frame across all present agents.
    world.observe_frame(&json!({ "tick": 1 }));

    // Join frames and execute chat.post for AGENT_B.
    let join_a = world
        .act(&AGENT_A, "world.join", &json!({ "capability": "c-a" }), NOW)
        .map_err(|err| format!("AGENT_A world.join failed: {err}"))?;
    if !matches!(join_a, PolicyOutcome::Executed(_)) {
        return Err(format!(
            "expected Executed for AGENT_A world.join: {join_a:?}"
        ));
    }
    let join_b = world
        .act(&AGENT_B, "world.join", &json!({ "capability": "c-b" }), NOW)
        .map_err(|err| format!("AGENT_B world.join failed: {err}"))?;
    if !matches!(join_b, PolicyOutcome::Executed(_)) {
        return Err(format!(
            "expected Executed for AGENT_B world.join: {join_b:?}"
        ));
    }

    let chat_ok = world
        .act(&AGENT_B, "chat.post", &json!({ "text": "hi" }), NOW)
        .map_err(|err| format!("AGENT_B chat.post failed: {err}"))?;
    if !matches!(chat_ok, PolicyOutcome::Executed(ToolAction::SendFrame(_))) {
        return Err(format!(
            "expected SendFrame for AGENT_B chat.post: {chat_ok:?}"
        ));
    }

    // Owner-side refresh_ceiling removes chat.post for AGENT_B alone.
    let mut lowered = world
        .session(&AGENT_B)
        .ok_or_else(|| "missing AGENT_B session".to_owned())?
        .grant()
        .ceiling
        .clone();
    lowered.tools.remove("chat.post");
    world
        .refresh_ceiling(&AGENT_B, lowered)
        .map_err(|err| format!("AGENT_B missing on refresh_ceiling: {err}"))?
        .map_err(|err| format!("refresh_ceiling unexpectedly refused: {err:?}"))?;

    let chat_refused = world
        .act(
            &AGENT_B,
            "chat.post",
            &json!({ "text": "blocked" }),
            NOW + 1,
        )
        .map_err(|err| format!("AGENT_B post-refresh act failed: {err}"))?;
    if !matches!(
        chat_refused,
        PolicyOutcome::Refused(PolicyRefusal {
            kind: RefusalKind::Ceiling,
            ..
        })
    ) {
        return Err(format!(
            "expected Ceiling refusal after refresh: {chat_refused:?}"
        ));
    }

    // Leave hands back the ledger and returns audit events; rejoin preserves spend.
    let spend_before_leave = world
        .spend(&AGENT_B, NOW + 2)
        .ok_or_else(|| "missing AGENT_B spend".to_owned())?;
    let audit = world
        .leave(&AGENT_B, &mut store, NOW + 2)
        .map_err(|err| format!("AGENT_B leave failed: {err}"))?;
    if audit.is_empty() {
        return Err("expected non-empty audit log on leave".to_owned());
    }
    if world.leave(&AGENT_B, &mut store, NOW + 3) != Err(NotPresent { agent_key: AGENT_B }) {
        return Err("second leave for AGENT_B must return NotPresent".to_owned());
    }

    world
        .join(
            make_grant(AGENT_B, "participant", &["world.join", "screen.read"]),
            bridge()?,
            host_key(),
            &mut store,
            NOW + 4,
        )
        .map_err(|err| format!("AGENT_B rejoin failed: {err}"))?;
    let spend_after_rejoin = world
        .spend(&AGENT_B, NOW + 4)
        .ok_or_else(|| "missing AGENT_B spend after rejoin".to_owned())?;
    if spend_after_rejoin != spend_before_leave {
        return Err(format!(
            "rejoin spend mismatch: {spend_after_rejoin:?} != {spend_before_leave:?}"
        ));
    }

    Ok(())
}

#[test]
fn world_agents_owner_review_and_absent_error_contract() -> Result<(), String> {
    let mut store = QuotaLedgerStore::new();
    let mut world = WorldAgents::new(WORLD, ConcurrencyCaps::none());
    world
        .join(
            make_grant(AGENT_A, "participant", &["world.join", "screen.read"]),
            bridge()?,
            host_key(),
            &mut store,
            NOW,
        )
        .map_err(|err| format!("AGENT_A join failed: {err}"))?;
    let _ = world
        .act(&AGENT_A, "world.join", &json!({ "capability": "c-a" }), NOW)
        .map_err(|err| format!("AGENT_A world.join failed: {err}"))?;

    let policy = ReviewPolicy {
        queue_above_ceiling: true,
        digest_every_refusals: 4,
    };
    let mut queue = ReviewQueue::default();
    let sub_args = json!({ "event_classes": ["chat_posted"] });

    // Offering review for an absent agent returns Err(NotPresent).
    if world.offer_review(
        &mut queue,
        &AGENT_C,
        &policy,
        "screen.subscribe",
        &sub_args,
        NOW,
    ) != Err(NotPresent { agent_key: AGENT_C })
    {
        return Err("offer_review for absent agent must return NotPresent".to_owned());
    }

    // Approving an unknown request returns ReviewError::NotPending.
    if world.approve_review(&mut queue, 999, "owner-1", NOW)
        != Err(ReviewError::NotPending { request_id: 999 })
    {
        return Err("approve_review for unknown id must return NotPending".to_owned());
    }

    // Refuse above-ceiling call, queue it, and approve once.
    let refused = world
        .act(&AGENT_A, "screen.subscribe", &sub_args, NOW + 1)
        .map_err(|err| format!("AGENT_A screen.subscribe act failed: {err}"))?;
    if !matches!(
        refused,
        PolicyOutcome::Refused(PolicyRefusal {
            kind: RefusalKind::Ceiling,
            ..
        })
    ) {
        return Err(format!("expected Ceiling refusal: {refused:?}"));
    }

    let req_id = world
        .offer_review(
            &mut queue,
            &AGENT_A,
            &policy,
            "screen.subscribe",
            &sub_args,
            NOW + 1,
        )
        .map_err(|err| format!("offer_review NotPresent: {err}"))?
        .map_err(|err| format!("offer_review refused: {err:?}"))?;

    let approved = world
        .approve_review(&mut queue, req_id, "owner-1", NOW + 2)
        .map_err(|err| format!("approve_review failed: {err:?}"))?;
    if !matches!(approved, PolicyOutcome::Executed(ToolAction::SendFrame(_))) {
        return Err(format!(
            "expected Executed SendFrame on approval: {approved:?}"
        ));
    }

    let review = world.review(8);
    let summary = review
        .agent(&AGENT_A)
        .ok_or_else(|| "missing AGENT_A in WorldReview".to_owned())?;
    if summary.owner_approved != 1 {
        return Err(format!(
            "expected owner_approved == 1, got {}",
            summary.owner_approved
        ));
    }

    // Queue another request, then have AGENT_A leave -> approve_review must fail with AgentNotPresent.
    let _ = world
        .act(&AGENT_A, "screen.subscribe", &sub_args, NOW + 3)
        .map_err(|err| format!("second refusal act failed: {err}"))?;
    let late_id = world
        .offer_review(
            &mut queue,
            &AGENT_A,
            &policy,
            "screen.subscribe",
            &sub_args,
            NOW + 3,
        )
        .map_err(|err| format!("late offer_review NotPresent: {err}"))?
        .map_err(|err| format!("late offer_review refused: {err:?}"))?;
    let _ = world
        .leave(&AGENT_A, &mut store, NOW + 4)
        .map_err(|err| format!("AGENT_A leave failed: {err}"))?;

    if world.approve_review(&mut queue, late_id, "owner-1", NOW + 5)
        != Err(ReviewError::AgentNotPresent {
            request_id: late_id,
        })
    {
        return Err("approve_review after agent leave must return AgentNotPresent".to_owned());
    }

    Ok(())
}

fn arb_join_refusal() -> impl Strategy<Value = JoinRefusal> {
    prop_oneof![
        "[a-z0-9_-]{1,16}".prop_map(|granted| JoinRefusal::WrongWorld { granted }),
        Just(JoinRefusal::OutsideCeiling),
        Just(JoinRefusal::AlreadyPresent),
        ("[a-z0-9_-]{1,16}", 0u32..100u32)
            .prop_map(|(role, cap)| JoinRefusal::RoleAtCap { role, cap }),
        Just(JoinRefusal::LedgerCheckedOut),
    ]
}

proptest! {
    #[test]
    fn prop_concurrency_caps_and_join_refusal_serde_roundtrip(
        entries in proptest::collection::btree_map("[a-z]{1,10}", 0u32..64u32, 0..8),
        refusal in arb_join_refusal(),
    ) {
        let mut caps = ConcurrencyCaps::none();
        for (role, max) in &entries {
            caps = caps.with(role.clone(), *max);
        }
        prop_assert_eq!(caps.per_role.len(), entries.len());
        for (role, max) in &entries {
            prop_assert_eq!(caps.cap(role), Some(*max));
        }

        let caps_json = serde_json::to_string(&caps)
            .map_err(|err| TestCaseError::fail(format!("caps serialize error: {err}")))?;
        let caps_rt: ConcurrencyCaps = serde_json::from_str(&caps_json)
            .map_err(|err| TestCaseError::fail(format!("caps deserialize error: {err}")))?;
        prop_assert_eq!(caps_rt, caps);

        let refusal_json = serde_json::to_string(&refusal)
            .map_err(|err| TestCaseError::fail(format!("refusal serialize error: {err}")))?;
        let refusal_rt: JoinRefusal = serde_json::from_str(&refusal_json)
            .map_err(|err| TestCaseError::fail(format!("refusal deserialize error: {err}")))?;
        prop_assert_eq!(refusal_rt, refusal);
    }
}
