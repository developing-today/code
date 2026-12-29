#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::intranet::{StepUpEvent, StepUpPolicy, StepUpState};

#[test]
fn new_network_remembers_seen_contexts_per_subject() {
    let policy = StepUpPolicy {
        events: std::iter::once(StepUpEvent::NewNetwork).collect(),
        window_seconds: 60,
    };
    let mut state = StepUpState::default();

    // Without context, NewNetwork does not trigger.
    assert!(!state.step_up_required(&policy, "alice", StepUpEvent::NewNetwork, None, 100));

    // Unseen context triggers.
    assert!(state.step_up_required(
        &policy,
        "alice",
        StepUpEvent::NewNetwork,
        Some("office-lan"),
        100
    ));
    state
        .complete_step_up(
            &policy,
            1,
            "alice",
            StepUpEvent::NewNetwork,
            Some("office-lan"),
            100,
        )
        .expect("step-up recorded");

    // Even after the window expires, the seen context does not re-trigger.
    assert!(!state.step_up_required(
        &policy,
        "alice",
        StepUpEvent::NewNetwork,
        Some("office-lan"),
        500
    ));
    // A different context for Alice still triggers.
    assert!(state.step_up_required(
        &policy,
        "alice",
        StepUpEvent::NewNetwork,
        Some("hotel-wifi"),
        500
    ));
    // Another subject has independent context memory.
    assert!(state.step_up_required(
        &policy,
        "bob",
        StepUpEvent::NewNetwork,
        Some("office-lan"),
        500
    ));
}
