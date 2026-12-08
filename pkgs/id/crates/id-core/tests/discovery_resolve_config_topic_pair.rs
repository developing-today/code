#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::discovery::{DEFAULT_TOPIC, DEFAULT_TOPIC_SECRET, resolve_config};

#[test]
fn resolve_config_requires_topic_and_secret_as_a_pair() {
    assert!(resolve_config(&[], Some("custom-topic"), None, true, true).is_err());
    assert!(resolve_config(&[], None, Some("custom-secret"), true, true).is_err());

    let custom =
        resolve_config(&[], Some("custom-topic"), Some("custom-secret"), true, true).unwrap();
    assert_eq!(custom.topic, "custom-topic");
    assert_eq!(custom.topic_secret, b"custom-secret");

    let fallback = resolve_config(&[], None, None, true, true).unwrap();
    assert_eq!(fallback.topic, DEFAULT_TOPIC);
    assert_eq!(fallback.topic_secret, DEFAULT_TOPIC_SECRET);
}
