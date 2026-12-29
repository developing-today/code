#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use id_core::connectivity::RelayPolicy;
use id_core::discovery::{
    ANNOUNCE_INTERVAL, DEFAULT_TOPIC, DEFAULT_TOPIC_SECRET, Defaults, DefaultsMode,
    MAX_PEER_NAME_BYTES, MAX_PEERS, STALE_CHECK_INTERVAL, STALE_THRESHOLD, defaults,
};

#[test]
fn discovery_constants_and_default_struct_match_contract() {
    assert_eq!(DEFAULT_TOPIC, "id-peer-discovery-v1");
    assert_eq!(DEFAULT_TOPIC_SECRET, b"id-public-discovery-v1");
    assert_eq!(ANNOUNCE_INTERVAL, Duration::from_secs(30));
    assert_eq!(STALE_THRESHOLD, Duration::from_secs(120));
    assert_eq!(STALE_CHECK_INTERVAL, Duration::from_secs(60));
    assert_eq!(MAX_PEERS, 1_000);
    assert_eq!(MAX_PEER_NAME_BYTES, 256);

    let d = Defaults::default();
    assert_eq!(d.bootstrap, [] as [std::string::String; 0]);
    assert!(d.topic.is_none());
    assert!(d.topic_secret.is_none());
    assert_eq!(d.web_bindings, [] as [std::string::String; 0]);
    assert_eq!(d.relay, RelayPolicy::N0);
    assert!(d.gossip);
    assert_eq!(d.mode, DefaultsMode::Append);

    // Embedded defaults are parseable without panicking.
    let _embedded = defaults();
}
