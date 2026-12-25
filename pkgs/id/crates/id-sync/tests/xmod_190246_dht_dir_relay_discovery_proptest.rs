//! Cross-module property-based tests for `dht::directory`,
//! `announcement_relay`, and `discovery_client` (Run 20261224-190246).
//!
//! Covers:
//! - `dht::directory::{validate, Directory}` selector syntax enforcement and
//!   explicit service allowlist capacity bounds (`1..=32`).
//! - `announcement_relay::{RelaySinks, PublishReport, SinkOutcome}` URL
//!   normalization, duplicate/query/whitespace refusal, and report outcome
//!   predicates (`succeeded`, `contested`).
//! - `discovery_client::{ClientDiscoveryConfig, pkarr_publishable,
//!   registry_listable, direct_connections_allowed}` subscription idempotency
//!   and visibility/relay-required invariants.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::Visibility;
use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use id_sync::dht::directory::{ALPN, Directory, MAX_PEERS, validate as validate_selector};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use proptest::prelude::*;

fn arb_kind() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("room"),
        Just("server"),
        Just("peer"),
        Just("presence"),
        Just("board"),
        Just("replay"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn dht_directory_selector_validation_and_bounds(
        kind in arb_kind(),
        name in "[a-z0-9_-]{1,64}",
        bad_suffix in "[A-Z/?# ]{1,8}",
    ) {
        prop_assert!(!ALPN.is_empty());
        prop_assert_eq!(MAX_PEERS, 32);

        let selector = format!("{kind}:{name}");
        prop_assert!(validate_selector(&selector).is_ok());
        prop_assert!(Directory::new(vec![selector.clone()]).is_ok());

        // Empty directory is rejected.
        prop_assert!(Directory::new(Vec::new()).is_err());

        // Unknown kind or illegal characters are rejected fail-closed.
        let unknown_selector = format!("unknown:{name}");
        prop_assert!(validate_selector(&unknown_selector).is_err());
        let suffixed_selector = format!("{kind}:{name}{bad_suffix}");
        prop_assert!(validate_selector(&suffixed_selector).is_err());
        prop_assert!(validate_selector(&name).is_err());
    }

    #[test]
    fn announcement_relay_sinks_normalization_and_publish_report_semantics(
        host_a in "[a-z0-9]{2,12}",
        host_b in "[a-z0-9]{2,12}",
        has_accepted in any::<bool>(),
        has_stale in any::<bool>(),
    ) {
        prop_assume!(host_a != host_b);

        // Default relay URL is valid and accepted.
        let default_sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]).expect("default relay");
        prop_assert_eq!(default_sinks.bases(), &[DEVELOPING_TODAY_RELAY.to_owned()]);

        // Trailing slashes are stripped and duplicates after stripping are rejected.
        let url_a = format!("https://{host_a}.example.test/pkarr/");
        let url_a_dup = format!("https://{host_a}.example.test/pkarr");
        let url_b = format!("http://{host_b}.example.test/pkarr");

        let sinks = RelaySinks::new([url_a.clone(), url_b.clone()]).expect("valid sinks");
        prop_assert_eq!(sinks.bases(), &[url_a_dup.clone(), url_b.clone()]);
        prop_assert!(RelaySinks::new([url_a, url_a_dup]).is_err());

        // Non-http(s), query, fragment, and whitespace URLs are rejected.
        let ftp_url = format!("ftp://{host_a}.example.test");
        prop_assert!(RelaySinks::new([ftp_url]).is_err());
        let query_url = format!("https://{host_a}.example.test?x=1");
        prop_assert!(RelaySinks::new([query_url]).is_err());
        let fragment_url = format!("https://{host_a}.example.test#frag");
        prop_assert!(RelaySinks::new([fragment_url]).is_err());
        let whitespace_url = format!("https://{host_a}.example.test /pkarr");
        prop_assert!(RelaySinks::new([whitespace_url]).is_err());

        let mut outcomes = vec![(
            "r0".to_owned(),
            SinkOutcome::Unreachable {
                error: "timeout".to_owned(),
            },
        )];
        if has_accepted {
            outcomes.push(("r1".to_owned(), SinkOutcome::Accepted));
        }
        if has_stale {
            outcomes.push(("r2".to_owned(), SinkOutcome::Stale));
        }
        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), has_accepted);
        prop_assert_eq!(report.contested(), has_stale);
    }

    #[test]
    fn discovery_client_subscriptions_visibility_and_relay_required_invariants(
        curated in prop::array::uniform32(any::<u8>()),
        extra in prop::array::uniform32(any::<u8>()),
        relay_required in any::<bool>(),
    ) {
        prop_assume!(curated != extra);
        prop_assert!(!RELAY_REQUIRED_DISCLOSURE.is_empty());

        let self_host = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(self_host.subscribed_registries.is_empty());
        prop_assert!(!self_host.relay_required);
        prop_assert!(!self_host.facts_required);

        let mut cfg = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(cfg.is_subscribed(&curated));
        prop_assert!(!cfg.is_subscribed(&extra));

        // Subscribing is idempotent and preserves insertion order.
        cfg.subscribe(curated);
        cfg.subscribe(extra);
        cfg.subscribe(extra);
        prop_assert_eq!(cfg.subscribed_registries.clone(), vec![curated, extra]);

        cfg.unsubscribe(&curated);
        prop_assert!(!cfg.is_subscribed(&curated));
        prop_assert!(cfg.is_subscribed(&extra));

        // Visibility and direct-connection invariants.
        prop_assert!(!pkarr_publishable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));

        prop_assert!(!registry_listable(None));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));

        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
    }
}
