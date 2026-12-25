use fleet_queue::work::selection::exploration::{
    ExplorationError, HISTORICAL_V0, MAX_CANDIDATES, PROFILES, ProfileUse, RNG_ALGORITHM,
};

#[test]
fn exploration_constants_and_historical_profile_invariants() {
    assert_eq!(MAX_CANDIDATES, 8);
    assert_eq!(RNG_ALGORITHM, "xoshiro256starstar-v1");
    assert_eq!(HISTORICAL_V0.profile_id, "historical");
    assert_eq!(HISTORICAL_V0.profile_version, "v0");
    assert_eq!(HISTORICAL_V0.use_class, ProfileUse::SimulationOnly);
    assert!(HISTORICAL_V0.candidate_count <= MAX_CANDIDATES);
    assert!(HISTORICAL_V0.exploration_probability > 0.0);
    assert!(HISTORICAL_V0.exploration_probability < 1.0);
    assert!(
        PROFILES
            .iter()
            .any(|p| p.profile_id == "historical" && p.profile_version == "v0")
    );
}

#[test]
fn exploration_error_variants_carry_non_empty_codes() {
    let errors = [
        ExplorationError::UnknownProfile {
            profile_id: "missing".to_string(),
            profile_version: "v1".to_string(),
        },
        ExplorationError::InvalidProfile {
            field: "candidate_count",
        },
        ExplorationError::ProfileNotLive {
            profile_id: "historical".to_string(),
            profile_version: "v0".to_string(),
        },
    ];
    for err in errors {
        assert!(!err.code().is_empty());
    }
}
