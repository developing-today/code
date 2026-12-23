#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{
    CoordinatorJournalEntry, JournalEntry, TrustBasis, TrustDecision,
};

#[test]
fn journal_entry_created_round_trips_through_json() {
    let entry = JournalEntry::Created {
        version: 1,
        world_id: "world-serde".to_owned(),
    };
    let json = serde_json::to_string(&entry).unwrap();
    let back: JournalEntry = serde_json::from_str(&json).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), json);
}

#[test]
fn coordinator_journal_entry_and_trust_decision_round_trip() {
    let coord = CoordinatorJournalEntry::HandoffCancelled {
        handoff_id: "h-1".to_owned(),
        entity_ref: "ent-1".to_owned(),
        reason: "timeout".to_owned(),
    };
    let json = serde_json::to_string(&coord).unwrap();
    let back: CoordinatorJournalEntry = serde_json::from_str(&json).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), json);

    let trust = TrustDecision {
        basis: TrustBasis::ServerCompiled,
        publisher: None,
    };
    let tjson = serde_json::to_string(&trust).unwrap();
    let tback: TrustDecision = serde_json::from_str(&tjson).unwrap();
    assert_eq!(tback, trust);
}
