#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::mcp_policy::{
    CapabilityCeiling, ParkEvent, QUOTA_PARK_EVENT, Quota, RateLimit,
};

#[test]
fn quota_zero_and_default_match() {
    let q = Quota::zero();
    assert_eq!(q, Quota::default());
    assert_eq!(q.frames, 0);
    assert_eq!(q.tool_calls, 0);
    assert_eq!(q.program_invocations, 0);
    assert_eq!(QUOTA_PARK_EVENT, "agent parked, quota exhausted");
}

#[test]
fn capability_ceiling_defaults_empty_and_round_trips() {
    let mut ceiling = CapabilityCeiling::default();
    assert!(ceiling.tools.is_empty());
    assert!(ceiling.worlds.is_empty());
    assert!(ceiling.object_classes.is_empty());
    assert!(ceiling.program_allowlist.is_empty());

    ceiling.tools = BTreeSet::from(["chat.post".to_owned()]);
    ceiling.worlds = BTreeSet::from(["world-alpha".to_owned()]);
    let json = serde_json::to_string(&ceiling).unwrap();
    let decoded: CapabilityCeiling = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, ceiling);
}

#[test]
fn rate_limit_and_park_event_serde_round_trip() {
    let rl = RateLimit {
        tool: "chat.post".to_owned(),
        max_calls: 10,
        window_secs: 60,
    };
    let rl_json = serde_json::to_string(&rl).unwrap();
    assert_eq!(serde_json::from_str::<RateLimit>(&rl_json).unwrap(), rl);

    let ev = ParkEvent {
        kind: "agent_parked".to_owned(),
        reason: "quota_exhausted".to_owned(),
        message: QUOTA_PARK_EVENT.to_owned(),
        agent_key: [3u8; 32],
        world: "world-alpha".to_owned(),
        at: 1_700_000_000,
        quota_spent: Quota {
            frames: 5,
            tool_calls: 5,
            program_invocations: 0,
        },
        quota_budget: Quota {
            frames: 5,
            tool_calls: 5,
            program_invocations: 1,
        },
        replenishes_at: Some(1_700_003_600),
    };
    let ev_json = serde_json::to_string(&ev).unwrap();
    assert_eq!(serde_json::from_str::<ParkEvent>(&ev_json).unwrap(), ev);
}
