//! Cross-module property-based tests for `announcement`, `announcement_relay`,
//! and `discovery_join`.
//!
//! Producer batch `20261223-201327` (Rank #1, seed `fb7f7b4a016b1a5c`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_TAGS, Occupancy, SignedAnnouncement,
    Subject, Visibility,
};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use proptest::prelude::*;

fn arb_occupancy() -> impl Strategy<Value = Occupancy> {
    prop_oneof![
        Just(Occupancy::HasRoom),
        Just(Occupancy::NearFull),
        Just(Occupancy::Full),
    ]
}

fn arb_visibility() -> impl Strategy<Value = Visibility> {
    prop_oneof![Just(Visibility::Unlisted), Just(Visibility::Listed)]
}

proptest! {
    #[test]
    fn signed_announcement_roundtrip_monotone_seq_and_lifetime_bounds(
        key_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9 _-]{1,32}",
        description in "[a-zA-Z0-9 .,_-]{0,80}",
        tags in prop::collection::vec("[a-z0-9-]{1,12}", 0..=MAX_TAGS),
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        issued_at in 1_000u64..1_000_000,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let world_id = sk.verifying_key().to_bytes();
        let ann = Announcement {
            world_id,
            name,
            description,
            subject: Subject::Endpoint {
                node_id,
                relay: Some("https://relay.example.com".to_owned()),
            },
            occupancy,
            tags,
            visibility,
            issued_at,
            expires_at: issued_at + lifetime,
            seq,
            facts_hash: None,
        };

        prop_assert!(ann.validate().is_ok());
        prop_assert!(ann.validate_at(issued_at).is_ok());
        prop_assert!(ann.validate_at(issued_at + lifetime + 1).is_err());

        let signed = SignedAnnouncement::sign(&sk, ann.clone()).expect("valid announcement signs");
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());

        let bytes = signed.to_bytes().expect("signed announcement serializes");
        let decoded = SignedAnnouncement::from_bytes(&bytes).expect("signed announcement deserializes");
        prop_assert_eq!(&decoded, &signed);
        prop_assert!(decoded.verify().is_ok());

        // Monotonicity: same or lower seq must be rejected after `ann`.
        prop_assert!(ann.accepts_after(Some(&ann)).is_err());
        let mut next = ann.clone();
        next.seq = seq + 1;
        prop_assert!(next.accepts_after(Some(&ann)).is_ok());

        // Lifetime beyond MAX_LIFETIME_SECONDS must fail validation.
        let mut too_long = ann;
        too_long.expires_at = issued_at + MAX_LIFETIME_SECONDS + 1;
        prop_assert!(too_long.validate().is_err());
    }

    #[test]
    fn announcement_oversized_name_or_excess_tags_rejected(
        key_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        extra_chars in 1usize..16,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let world_id = sk.verifying_key().to_bytes();

        let bad_name = Announcement {
            world_id,
            name: "a".repeat(MAX_NAME_CHARS + extra_chars),
            description: String::new(),
            subject: Subject::Endpoint { node_id, relay: None },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Unlisted,
            issued_at: 100,
            expires_at: 200,
            seq: 1,
            facts_hash: None,
        };
        prop_assert!(bad_name.validate().is_err());

        let too_many_tags = Announcement {
            world_id,
            name: "ok".to_owned(),
            description: String::new(),
            subject: Subject::Endpoint { node_id, relay: None },
            occupancy: Occupancy::HasRoom,
            tags: (0..=MAX_TAGS).map(|i| format!("t{i}")).collect(),
            visibility: Visibility::Listed,
            issued_at: 100,
            expires_at: 200,
            seq: 1,
            facts_hash: None,
        };
        prop_assert!(too_many_tags.validate().is_err());
    }

    #[test]
    fn relay_sinks_normalization_dedup_and_publish_report_semantics(
        host_a in "[a-z0-9]{2,10}",
        host_b in "[a-z0-9]{2,10}",
        slashes in 0usize..4,
        has_accepted in any::<bool>(),
        has_stale in any::<bool>(),
    ) {
        prop_assume!(host_a != host_b);
        let trailing = "/".repeat(slashes);
        let url_a = format!("https://{host_a}.example.com/pkarr{trailing}");
        let url_b = format!("http://{host_b}.example.com/pkarr");

        let sinks = RelaySinks::new([url_a.as_str(), url_b.as_str()]).expect("valid sinks");
        prop_assert_eq!(sinks.bases().len(), 2);
        prop_assert!(!sinks.bases()[0].ends_with('/'));

        // Duplicate after slash normalization must fail.
        let dup = RelaySinks::new([
            format!("https://{host_a}.example.com/pkarr"),
            format!("https://{host_a}.example.com/pkarr/"),
        ]);
        prop_assert!(dup.is_err());

        // Non-http(s) or query/fragment URLs must fail.
        prop_assert!(RelaySinks::new([format!("ftp://{host_a}.example.com")]).is_err(), "condition must hold");
        prop_assert!(RelaySinks::new([format!("https://{host_a}.example.com?q=1")]).is_err(), "condition must hold");

        let mut outcomes = vec![("r0".to_owned(), SinkOutcome::Unreachable { error: "down".to_owned() })];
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
    fn discovery_join_route_for_and_absent_facts_state_bridge(
        key_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        relay_host in prop::option::of("[a-z0-9]{2,12}"),
        relay_required in any::<bool>(),
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let relay = relay_host.map(|h| format!("https://{h}.example.com"));
        let ann = Announcement {
            world_id: sk.verifying_key().to_bytes(),
            name: "world".to_owned(),
            description: "desc".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: relay.clone(),
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["sync".to_owned()],
            visibility: Visibility::Listed,
            issued_at: 1000,
            expires_at: 2000,
            seq: 1,
            facts_hash: None,
        };

        let cfg = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };

        let res = route_for(&cfg, relay.as_deref());
        match (relay_required, relay) {
            (true, None) => prop_assert!(res.is_err()),
            (true, Some(r)) => {
                let route = res.expect("relay-only route succeeds");
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, r) => {
                let route = res.expect("direct-allowed route succeeds");
                prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay: r });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }

        let fs = facts_state(&ann, None);
        prop_assert_eq!(fs.clone(), FactsState::Absent);
        prop_assert!(!fs.is_verified());
        prop_assert_eq!(fs.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }
}
