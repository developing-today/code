//! Contract tests for `fleet_agent::kinds`.

use fleet_agent::kinds::{kind, names, table, Seat, KINDS};

#[test]
fn seat_ids_are_stable() {
    assert_eq!(Seat::Binary.id(), "binary");
    assert_eq!(Seat::Http.id(), "http");
    assert_eq!(Seat::Connector.id(), "connector");
}

#[test]
fn kinds_registry_is_non_empty_and_lookup_matches_names() {
    assert!(!KINDS.is_empty());
    let all_names = names();
    assert_eq!(all_names.len(), KINDS.len());

    for entry in KINDS {
        assert!(all_names.contains(&entry.name));
        let looked_up = kind(entry.name).expect("registered kind must resolve");
        assert_eq!(looked_up.name, entry.name);
        assert_eq!(looked_up.seat, entry.seat);
        assert!(!looked_up.summary.is_empty());
    }

    assert!(kind("nonexistent-agent-kind-xyz").is_none());
}

#[test]
fn table_returns_structured_json() {
    let val = table();
    assert!(val.is_object() || val.is_array());
    let rendered = val.to_string();
    for name in names() {
        assert!(
            rendered.contains(name),
            "table() JSON should mention kind {name}"
        );
    }
}
