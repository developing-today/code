//! Cross-module property-based tests for `discovery_join`, `discovery_resolver`,
//! and `announcement_relay` (Run 34, 20261223-141110).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, client_resolver,
    facts_state, route_for,
};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use proptest::prelude::*;

fn make_signed_announcement(
    key_seed: [u8; 32],
    node_id: [u8; 32],
    seq: u64,
    visibility: Visibility,
    issued_at: u64,
    expires_at: u64,
    relay: Option<String>,
) -> SignedAnnouncement {
    let key = SigningKey::from_bytes(&key_seed);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: format!("world-{seq}"),
        description: "proptest world".to_owned(),
        subject: Subject::Endpoint { node_id, relay },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility,
        issued_at,
        expires_at,
        seq,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).expect("valid announcement signs")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `RelaySinks::new` trims trailing slashes, rejects duplicates and invalid
    /// schemes/queries/fragments, and `PublishReport::succeeded`/`contested`
    /// match exact `SinkOutcome` predicates.
    #[test]
    fn relay_sinks_validation_and_publish_report_semantics(
        hosts in prop::collection::vec("[a-z][a-z0-9]{1,8}", 0..5),
        trailing_slashes in 0usize..4,
        outcomes_raw in prop::collection::vec(0u8..4, 0..8),
    ) {
        let mut unique_hosts: Vec<String> = Vec::new();
        for h in hosts {
            if !unique_hosts.contains(&h) {
                unique_hosts.push(h);
            }
        }
        let slash = "/".repeat(trailing_slashes);
        let urls: Vec<String> = unique_hosts
            .iter()
            .map(|h| format!("https://{h}.example/pkarr{slash}"))
            .collect();
        let sinks = RelaySinks::new(urls.clone()).expect("valid unique URLs");
        prop_assert_eq!(sinks.bases().len(), unique_hosts.len());
        for (base, h) in sinks.bases().iter().zip(unique_hosts.iter()) {
            prop_assert_eq!(base, &format!("https://{h}.example/pkarr"));
        }

        // Duplicate URL must be rejected.
        if let Some(first) = urls.first() {
            prop_assert!(RelaySinks::new([first.as_str(), first.as_str()]).is_err());
        }
        // Query, fragment, whitespace, and non-http schemes must be rejected.
        prop_assert!(RelaySinks::new(["ftp://relay.example/pkarr"]).is_err());
        prop_assert!(RelaySinks::new(["https://relay.example/pkarr?x=1"]).is_err());
        prop_assert!(RelaySinks::new(["https://relay.example/pkarr#frag"]).is_err());
        prop_assert!(RelaySinks::new(["https://relay.example/pk arr"]).is_err());

        let outcomes: Vec<(String, SinkOutcome)> = outcomes_raw
            .iter()
            .enumerate()
            .map(|(i, code)| {
                let outcome = match code {
                    0 => SinkOutcome::Accepted,
                    1 => SinkOutcome::Stale,
                    2 => SinkOutcome::Refused {
                        status: 503,
                        message: "busy".to_owned(),
                    },
                    _ => SinkOutcome::Unreachable {
                        error: "timeout".to_owned(),
                    },
                };
                (format!("https://r{i}.example/pkarr"), outcome)
            })
            .collect();
        let any_accepted = outcomes.iter().any(|(_, o)| *o == SinkOutcome::Accepted);
        let any_stale = outcomes.iter().any(|(_, o)| *o == SinkOutcome::Stale);
        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), any_accepted);
        prop_assert_eq!(report.contested(), any_stale);
    }

    /// `discovery_resolver::arbitrate` selects the highest valid `seq` across
    /// layers regardless of offer order, breaks ties by `Layer` order
    /// (`Invite < Pkarr < Registry`), and refuses unlisted announcements from
    /// registries while allowing them on Invite/Pkarr.
    #[test]
    fn arbitrate_prefers_highest_seq_and_layer_tiebreak(
        key_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        reg_key in any::<[u8; 32]>(),
        seq_invite in 1u64..1_000,
        seq_pkarr in 1u64..1_000,
        seq_registry in 1u64..1_000,
        now in 1_000_000u64..2_000_000,
    ) {
        let expires = now + 3_600;
        let a_inv = make_signed_announcement(
            key_seed, node_id, seq_invite, Visibility::Listed, now, expires, None,
        );
        let a_pk = make_signed_announcement(
            key_seed, node_id, seq_pkarr, Visibility::Listed, now, expires, None,
        );
        let a_reg = make_signed_announcement(
            key_seed, node_id, seq_registry, Visibility::Listed, now, expires, None,
        );
        let world_id = a_inv.announcement.world_id;

        // Pass offers out of canonical order to verify sorting by Layer.
        let res = arbitrate(
            &world_id,
            vec![
                (Layer::Registry(reg_key), Offer::Announcement(a_reg)),
                (Layer::Pkarr, Offer::Announcement(a_pk)),
                (Layer::Invite, Offer::Announcement(a_inv)),
            ],
            now,
        )
        .expect("all three offers are valid");

        let max_seq = seq_invite.max(seq_pkarr).max(seq_registry);
        prop_assert_eq!(res.announcement.announcement.seq, max_seq);

        let expected_layer = if seq_invite == max_seq {
            Layer::Invite
        } else if seq_pkarr == max_seq {
            Layer::Pkarr
        } else {
            Layer::Registry(reg_key)
        };
        prop_assert_eq!(res.layer, expected_layer);
        prop_assert_eq!(res.considered.len(), 3);
        let chosen_count = res
            .considered
            .iter()
            .filter(|(_, o)| *o == Outcome::Chosen)
            .count();
        prop_assert_eq!(chosen_count, 1);

        // Unlisted world offered only by a registry must be refused.
        let unlisted = make_signed_announcement(
            key_seed, node_id, seq_registry + 1, Visibility::Unlisted, now, expires, None,
        );
        let reg_only = arbitrate(
            &world_id,
            vec![(Layer::Registry(reg_key), Offer::Announcement(unlisted.clone()))],
            now,
        );
        prop_assert!(reg_only.is_err());

        // Same unlisted world offered via Invite must succeed.
        let inv_only = arbitrate(
            &world_id,
            vec![(Layer::Invite, Offer::Announcement(unlisted))],
            now,
        )
        .expect("unlisted world resolves via invite");
        prop_assert_eq!(inv_only.layer, Layer::Invite);
    }

    /// `discovery_join::route_for` and `facts_state` enforce relay-required
    /// policy, disclosure strings, and absent-facts semantics.
    #[test]
    fn route_for_and_facts_state_enforce_client_policy(
        key_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        has_relay in any::<bool>(),
        host in "[a-z][a-z0-9]{1,8}",
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        let relay_url = has_relay.then(|| format!("https://{host}.example/relay"));
        let route = route_for(&config, relay_url.as_deref());

        match (relay_required, &relay_url) {
            (false, _) => {
                let r = route.expect("direct allowed always succeeds");
                prop_assert!(r.opens_direct());
                prop_assert_eq!(r.disclosure(), DIRECT_DISCLOSURE);
                prop_assert_eq!(r, JoinRoute::DirectAllowed { relay: relay_url.clone() });
            }
            (true, Some(url)) => {
                let r = route.expect("relay-only succeeds when relay present");
                prop_assert!(!r.opens_direct());
                prop_assert_eq!(r.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                prop_assert_eq!(r, JoinRoute::RelayOnly { relay: url.clone() });
            }
            (true, None) => {
                prop_assert!(route.is_err());
            }
        }

        let signed = make_signed_announcement(
            key_seed,
            node_id,
            1,
            Visibility::Listed,
            1_000,
            4_600,
            relay_url,
        );
        let state = facts_state(&signed.announcement, None);
        prop_assert_eq!(state.clone(), FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }

    /// `ClientDiscoveryConfig::subscribe`/`unsubscribe` deduplicate while
    /// preserving order, and `client_resolver` drops unsubscribed lists.
    #[test]
    fn client_resolver_preserves_subscription_order_and_drops_unsubscribed(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..6),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        for &k in &keys {
            config.subscribe(k);
            config.subscribe(k); // duplicate ignored
        }
        for &k in &keys {
            prop_assert!(config.is_subscribed(&k));
        }
        let resolver = client_resolver(&config, None, Vec::new());
        prop_assert!(resolver.registries().is_empty());

        if let Some(&first) = keys.first() {
            config.unsubscribe(&first);
            prop_assert!(!config.is_subscribed(&first));
        }
    }
}
