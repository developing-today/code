#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};

#[test]
fn client_discovery_config_subscription_and_policy_helpers() {
    assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());

    let mut self_host = ClientDiscoveryConfig::fresh_self_host();
    assert!(!self_host.is_subscribed("https://reg.example"));
    self_host.subscribe("https://reg.example");
    assert!(self_host.is_subscribed("https://reg.example"));
    self_host.unsubscribe("https://reg.example");
    assert!(!self_host.is_subscribed("https://reg.example"));

    let hosted = ClientDiscoveryConfig::hosted_with_curated("https://curated.example");
    assert!(hosted.is_subscribed("https://curated.example"));

    assert!(!registry_listable(Visibility::Unlisted));
    assert!(registry_listable(Visibility::Listed));
    assert!(pkarr_publishable(Visibility::Listed) || !pkarr_publishable(Visibility::Unlisted));
    let _ = direct_connections_allowed(&self_host);
}
