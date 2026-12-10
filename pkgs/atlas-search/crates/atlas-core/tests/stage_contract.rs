//! Contract tests for `atlas_core::stage`.

use atlas_core::stage::{
    CensusKind, ShardCounts, UnitState, CENSUS_STALE_AFTER_SECS, CENSUS_STALE_CODE,
    REGISTRY_V1_DDL, STAGE_SCHEMA_VERSION, STAGE_V1_DDL, STAGE_V1_TABLES,
};

#[test]
fn stage_constants_and_state_roundtrips() {
    assert_eq!(STAGE_SCHEMA_VERSION, 1);
    assert!(!STAGE_V1_DDL.is_empty());
    assert!(!REGISTRY_V1_DDL.is_empty());
    assert_eq!(STAGE_V1_TABLES.len(), 5);
    assert_eq!(CENSUS_STALE_CODE, "runbook/census-stale");
    assert_eq!(CENSUS_STALE_AFTER_SECS, 7 * 86_400);

    for state in [UnitState::Open, UnitState::Closing, UnitState::Merged] {
        assert_eq!(UnitState::parse(state.name()), Some(state));
        assert_eq!(state.to_string(), state.name());
    }
    assert_eq!(UnitState::parse("archived"), None);

    for kind in [CensusKind::Promote, CensusKind::Manual] {
        assert_eq!(CensusKind::parse(kind.name()), Some(kind));
    }
    assert_eq!(CensusKind::parse("auto"), None);

    let counts = ShardCounts::default();
    assert_eq!(counts.sessions + counts.messages + counts.chunks, 0);
}
