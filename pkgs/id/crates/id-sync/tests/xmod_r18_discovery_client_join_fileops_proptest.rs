//! Cross-module property-based tests for `discovery_client`, `discovery_join`, and `fileops`
//! (Run 18 audit slice: `discovery_client+discovery_join+fileops`).

use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, route_for,
};
use id_sync::fileops::{FileOpError, FileOps, archive_tag_timestamp};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn client_discovery_config_subscribe_unsubscribe_is_idempotent(
        keys in proptest::collection::vec(any::<[u8; 32]>(), 0..=12),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(cfg.subscribed_registries.is_empty());
        prop_assert!(!cfg.relay_required);
        prop_assert!(!cfg.facts_required);

        for &k in &keys {
            cfg.subscribe(k);
            cfg.subscribe(k);
            prop_assert!(cfg.is_subscribed(&k));
        }

        // Every entry in subscribed_registries must be unique.
        let unique_count = keys
            .iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        prop_assert_eq!(cfg.subscribed_registries.len(), unique_count);

        for &k in &keys {
            cfg.unsubscribe(&k);
            prop_assert!(!cfg.is_subscribed(&k));
        }
        prop_assert!(cfg.subscribed_registries.is_empty());
    }

    #[test]
    fn route_for_respects_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay in proptest::option::of("https://relay-[a-z0-9]{1,12}\\.example"),
    ) {
        let cfg = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);

        let result = route_for(&cfg, relay.as_deref());
        match (relay_required, &relay) {
            (false, _) => {
                let route = result.map_err(|err| {
                    TestCaseError::fail(format!("route_for failed when direct allowed: {err}"))
                })?;
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
                prop_assert_eq!(route, JoinRoute::DirectAllowed { relay });
            }
            (true, Some(r)) => {
                let route = result.map_err(|err| {
                    TestCaseError::fail(format!("route_for failed with relay present: {err}"))
                })?;
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                prop_assert_eq!(route, JoinRoute::RelayOnly { relay: r.clone() });
            }
            (true, None) => {
                prop_assert!(result.is_err());
            }
        }
    }

    #[test]
    fn fileops_archive_tag_timestamp_and_validate_name_invariants(
        stem in "[a-zA-Z0-9_-]{1,24}",
        ts in any::<u64>(),
    ) {
        let archive_name = format!("{stem}.archive.{ts}");
        prop_assert_eq!(archive_tag_timestamp(&archive_name), Some(ts));

        // Reserved archive names must be refused by FileOps::validate_name.
        prop_assert!(matches!(
            FileOps::validate_name(&archive_name),
            Err(FileOpError::ReservedArchiveName(_))
        ));

        // Plain non-archive relative name is accepted.
        prop_assert!(FileOps::validate_name(&stem).is_ok());

        // Leading/trailing whitespace, rooted paths, and parent-dir segments are rejected.
        prop_assert!(matches!(
            FileOps::validate_name(&format!(" {stem}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("/{stem}")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
        prop_assert!(matches!(
            FileOps::validate_name(&format!("{stem}/../other")),
            Err(FileOpError::InvalidName(_))
        ), "expected Err(InvalidName)");
    }

    #[test]
    fn archive_tag_timestamp_rejects_empty_stem_or_non_digit_suffix(
        ts in any::<u64>(),
        bad_suffix in "[a-zA-Z_-]{1,12}",
    ) {
        prop_assert_eq!(archive_tag_timestamp(&format!(".archive.{ts}")), None);
        prop_assert_eq!(archive_tag_timestamp(&format!("doc.archive.{bad_suffix}")), None);
    }
}

#[test]
fn visibility_and_facts_absent_invariants() {
    assert!(!pkarr_publishable(None));
    assert!(pkarr_publishable(Some(Visibility::Unlisted)));
    assert!(pkarr_publishable(Some(Visibility::Listed)));

    assert!(!registry_listable(None));
    assert!(!registry_listable(Some(Visibility::Unlisted)));
    assert!(registry_listable(Some(Visibility::Listed)));

    assert!(!FactsState::Absent.is_verified());
    assert_eq!(FactsState::Absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
    assert!(matches!(
        FileOps::validate_name("   "),
        Err(FileOpError::EmptyName)
    ));
    assert!(matches!(
        FileOps::validate_name("C:foo"),
        Err(FileOpError::InvalidName(_))
    ));
}
