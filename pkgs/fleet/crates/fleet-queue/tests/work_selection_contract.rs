use fleet_queue::work::selection::{
    BoundedShareFairness, FairCandidate, FairnessState, LaneFairnessPolicy, NoFairness,
};

fn cand(id: &str, lane: &str, urgency: i64, urgent: bool) -> FairCandidate {
    FairCandidate {
        work_id: id.to_string(),
        lane_id: lane.to_string(),
        effective_urgency: urgency,
        urgent,
    }
}

#[test]
fn fairness_state_tracks_per_lane_service_counts() {
    let mut state = FairnessState::new();
    assert_eq!(state.served_count("lane-a"), 0);
    state.record_service("lane-a");
    state.record_service("lane-a");
    state.record_service("lane-b");
    assert_eq!(state.served_count("lane-a"), 2);
    assert_eq!(state.served_count("lane-b"), 1);
}

#[test]
fn no_fairness_preserves_candidate_index_order() {
    let candidates = [
        cand("1", "lane-a", 10, false),
        cand("2", "lane-b", 20, false),
        cand("3", "lane-a", 30, false),
    ];
    let state = FairnessState::new();
    assert_eq!(NoFairness.service_order(&candidates, &state), vec![0, 1, 2]);
}

#[test]
fn bounded_share_fairness_returns_valid_permutation_favoring_underserved_lane() {
    let candidates = [
        cand("1", "lane-a", 50, false),
        cand("2", "lane-a", 50, false),
        cand("3", "lane-b", 50, false),
    ];
    let mut state = FairnessState::new();
    for _ in 0..5 {
        state.record_service("lane-a");
    }
    let order = BoundedShareFairness.service_order(&candidates, &state);
    assert_eq!(order.len(), 3);
    let mut sorted = order.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, vec![0, 1, 2]);
    assert_eq!(order[0], 2);
}
