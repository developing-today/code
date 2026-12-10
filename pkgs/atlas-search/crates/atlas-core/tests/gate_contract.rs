//! Contract tests for `atlas_core::gate`.

use atlas_core::gate::{BatchState, GateStage, GATE_RECORDS_V1_DDL, STRIKE_LIMIT};

#[test]
fn gate_constants_and_stage_roundtrip() {
    assert!(!GATE_RECORDS_V1_DDL.is_empty());
    assert_eq!(STRIKE_LIMIT, 3);
    assert_eq!(GateStage::ALL.len(), 5);

    for stage in GateStage::ALL {
        assert_eq!(GateStage::parse(stage.name()), Some(stage));
        assert_eq!(stage.to_string(), stage.name());
    }
    assert_eq!(GateStage::parse("unknown"), None);
    assert!(GateStage::Write < GateStage::Publish);
}

#[test]
fn batch_state_roundtrip() {
    let states = [
        BatchState::Open,
        BatchState::Closing,
        BatchState::Gated,
        BatchState::Published,
        BatchState::Quarantined,
    ];
    for state in states {
        assert_eq!(BatchState::parse(state.name()), Some(state));
        assert_eq!(state.to_string(), state.name());
    }
    assert_eq!(BatchState::parse("bogus"), None);
}
