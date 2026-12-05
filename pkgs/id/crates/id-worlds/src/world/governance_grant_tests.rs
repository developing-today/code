//! Explicit governance grants (#18842). Every test states its oracle.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn governance_grant_event_is_a_durable_fact() {
    // Oracle: the journal wire vocabulary admits an explicit bootstrap grant.
    let wire = serde_json::json!({
        "entry": "governance_granted", "participant_id": 1,
        "scopes": 128, "delegated_by": null
    });
    let entry: JournalEntry = serde_json::from_value(wire.clone()).expect("grant journal event");
    assert_eq!(serde_json::to_value(entry).unwrap(), wire);
}
