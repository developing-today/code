#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::dht::DhtPolicy;

#[test]
fn default_and_from_server_policy_states() {
    assert_eq!(DhtPolicy::default(), DhtPolicy::Off);
    assert!(!DhtPolicy::Off.is_on());
    assert_eq!(DhtPolicy::from_server(false), DhtPolicy::Off);

    let server = DhtPolicy::from_server(true);
    assert_eq!(server, DhtPolicy::Server);
    assert!(server.is_on());
    assert_eq!(server.opted_in().count(), 0);
}

#[test]
fn from_worlds_empty_iterator_yields_off() {
    let empty: [&str; 0] = [];
    let policy = DhtPolicy::from_worlds(empty);
    assert_eq!(policy, DhtPolicy::Off);
    assert!(!policy.is_on());
}

#[test]
fn from_worlds_deduplicates_and_orders_opted_in_worlds() {
    let policy = DhtPolicy::from_worlds(["world-b", "world-a", "world-b"]);
    assert!(policy.is_on());
    let worlds: Vec<&str> = policy.opted_in().collect();
    assert_eq!(worlds, vec!["world-a", "world-b"]);
}
