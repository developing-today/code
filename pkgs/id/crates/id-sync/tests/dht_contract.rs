#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::dht::DhtPolicy;

#[test]
fn dht_policy_modes_and_world_opt_in() {
    assert_eq!(DhtPolicy::default(), DhtPolicy::Off);
    assert!(!DhtPolicy::Off.is_on());
    assert_eq!(DhtPolicy::Off.opted_in().count(), 0);

    assert_eq!(DhtPolicy::from_server(false), DhtPolicy::Off);
    let server = DhtPolicy::from_server(true);
    assert_eq!(server, DhtPolicy::Server);
    assert!(server.is_on());
    assert_eq!(server.opted_in().count(), 0);

    let empty_worlds = DhtPolicy::from_worlds(Vec::<String>::new());
    assert_eq!(empty_worlds, DhtPolicy::Off);

    let worlds = DhtPolicy::from_worlds(["world-b", "world-a", "world-b"]);
    assert!(worlds.is_on());
    let collected: Vec<&str> = worlds.opted_in().collect();
    assert_eq!(collected, vec!["world-a", "world-b"]);
}
