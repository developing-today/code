//! Contract tests for `fleet_agent::next`.

use fleet_agent::next::{
    AGENT_CLAIM_LEASE_SECONDS, BUSY_LABELS, GH_ROUTE_ENV, GhRoute, HANDS_MARKER, HARD_STOP_ISSUES,
    HARD_STOP_REPO, HOLD_LABELS, NOT_WORK_LABELS, OWNER_PARK_LABELS, PUSH_WORK_RULE,
};

#[test]
fn gh_route_name_and_parse_roundtrip() {
    assert_eq!(GhRoute::Fleet.name(), "fleet");
    assert_eq!(GhRoute::Plain.name(), "plain");

    assert_eq!(GhRoute::parse("fleet"), Some(GhRoute::Fleet));
    assert_eq!(GhRoute::parse("  fleet \n"), Some(GhRoute::Fleet));
    assert_eq!(GhRoute::parse("plain"), Some(GhRoute::Plain));
    assert_eq!(GhRoute::parse(" plain "), Some(GhRoute::Plain));
    assert_eq!(GhRoute::parse("unknown"), None);
    assert_eq!(GhRoute::parse(""), None);
}

#[test]
fn intake_constants_and_label_tables_are_well_formed() {
    assert!(!PUSH_WORK_RULE.is_empty());
    assert_eq!(HARD_STOP_REPO, "developing-today/code");
    assert_eq!(HARD_STOP_ISSUES.len(), 15);
    assert!(HARD_STOP_ISSUES.iter().all(|&n| n > 0));
    assert_eq!(HOLD_LABELS.len(), 3);
    assert!(HOLD_LABELS.contains(&"held"));
    assert_eq!(NOT_WORK_LABELS.len(), 2);
    assert_eq!(BUSY_LABELS.len(), 5);
    assert_eq!(OWNER_PARK_LABELS.len(), 2);
    assert_eq!(HANDS_MARKER, "<!-- hands:v1 ");
    assert_eq!(AGENT_CLAIM_LEASE_SECONDS, 14_400);
    assert_eq!(GH_ROUTE_ENV, "FLEET_AGENT_GH");
}
