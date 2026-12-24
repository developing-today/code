#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};

#[test]
fn client_discovery_config_subscription_and_policy_helpers() {
    assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());

    // Registry subscriptions are keyed by the registry's [u8; 32] key, not a URL.
    let registry_key = [7u8; 32];
    let curated_key = [9u8; 32];
    let mut self_host = ClientDiscoveryConfig::fresh_self_host();
    assert!(!self_host.is_subscribed(&registry_key));
    self_host.subscribe(registry_key);
    assert!(self_host.is_subscribed(&registry_key));
    self_host.unsubscribe(&registry_key);
    assert!(!self_host.is_subscribed(&registry_key));

    let hosted = ClientDiscoveryConfig::hosted_with_curated(curated_key);
    assert!(hosted.is_subscribed(&curated_key));

    assert!(!registry_listable(Some(Visibility::Unlisted)));
    assert!(registry_listable(Some(Visibility::Listed)));
    assert!(
        pkarr_publishable(Some(Visibility::Listed))
            || !pkarr_publishable(Some(Visibility::Unlisted))
    );
    assert_eq!(
        direct_connections_allowed(self_host.relay_required),
        !self_host.relay_required
    );
}
