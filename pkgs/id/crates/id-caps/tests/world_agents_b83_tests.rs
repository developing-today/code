#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::world_agents::{
    ConcurrencyCaps, EVENT_AGENT_JOIN, EVENT_AGENT_JOIN_REFUSED, EVENT_AGENT_LEAVE, JoinRefusal,
    WorldAgents,
};

#[test]
fn concurrency_caps_builder_and_lookup() {
    let caps = ConcurrencyCaps::none()
        .with("builder", 2)
        .with("observer", 5);
    assert_eq!(caps.cap("builder"), Some(2));
    assert_eq!(caps.cap("observer"), Some(5));
    assert_eq!(caps.cap("unknown"), None);
}

#[test]
fn world_agents_initial_presence_and_cap_update() {
    let mut agents = WorldAgents::new("world-agents-b83", ConcurrencyCaps::none());
    assert_eq!(agents.world(), "world-agents-b83");
    assert_eq!(agents.holding("builder"), 0);
    assert!(agents.presence().is_empty());
    assert!(agents.events().is_empty());

    agents.set_caps(ConcurrencyCaps::none().with("builder", 3));
    assert_eq!(agents.caps().cap("builder"), Some(3));
}

#[test]
fn join_refusal_display_and_event_kind_constants() {
    assert_eq!(EVENT_AGENT_JOIN, "agent.join");
    assert_eq!(EVENT_AGENT_JOIN_REFUSED, "agent.join_refused");
    assert_eq!(EVENT_AGENT_LEAVE, "agent.leave");

    let r1 = JoinRefusal::WrongWorld {
        granted: "other-world".to_owned(),
    };
    let r2 = JoinRefusal::RoleAtCap {
        role: "builder".to_owned(),
        cap: 1,
    };
    assert!(!r1.to_string().is_empty());
    assert!(!r2.to_string().is_empty());
    assert_ne!(r1, JoinRefusal::AlreadyPresent);
}
