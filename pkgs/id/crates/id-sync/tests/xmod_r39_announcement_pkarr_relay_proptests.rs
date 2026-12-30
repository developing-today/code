//! Run 39 cross-module property-based tests for `announcement`, `announcement_pkarr`,
//! and `announcement_relay` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_DESCRIPTION_CHARS, MAX_LIFETIME_SECONDS, MAX_NAME_CHARS, MAX_TAGS, Occupancy,
    SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, PkarrItem, Publisher, resolve, z32_encode,
};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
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

fn make_announcement(
    world_id: [u8; 32],
    node_id: [u8; 32],
    name: String,
    description: String,
    occupancy: Occupancy,
    visibility: Visibility,
    tags: Vec<String>,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
    facts_hash: Option<[u8; 32]>,
) -> Announcement {
    Announcement {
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
        facts_hash,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `SignedAnnouncement` validates field bounds, roundtrips through canonical
    /// bytes, enforces expiry and tamper checks, and requires strictly monotone `seq`.
    #[test]
    fn announcement_sign_verify_bytes_roundtrip_and_monotonic_seq_invariants(
        key_seed in prop::array::uniform32(any::<u8>()),
        node_id in prop::array::uniform32(any::<u8>()),
        facts_hash in prop::option::of(prop::array::uniform32(any::<u8>())),
        name in "[a-zA-Z0-9 _-]{1,24}",
        description in "[a-zA-Z0-9 _.,-]{0,48}",
        tags in prop::collection::vec("[a-z0-9-]{1,12}", 0..=4),
        occupancy in arb_occupancy(),
        visibility in arb_visibility(),
        issued_at in 1_000u64..10_000_000,
        lifetime in 60u64..=MAX_LIFETIME_SECONDS,
        seq in 1u64..10_000,
    ) {
        prop_assert!(MAX_NAME_CHARS >= 24);
        prop_assert!(MAX_DESCRIPTION_CHARS >= 48);
        prop_assert!(MAX_TAGS >= 4);

        let sk = SigningKey::from_bytes(&key_seed);
        let world_id = sk.verifying_key().to_bytes();
        let ann = make_announcement(
            world_id,
            node_id,
            name,
            description,
            occupancy,
            visibility,
            tags,
            issued_at,
            lifetime,
            seq,
            facts_hash,
        );

        let signed = SignedAnnouncement::sign(&sk, ann.clone()).expect("valid announcement signs");
        prop_assert!(signed.verify().is_ok());
        prop_assert!(signed.verify_at(issued_at).is_ok());
        prop_assert!(signed.verify_at(issued_at + lifetime + 1).is_err());

        let bytes = signed.to_bytes().expect("to_bytes succeeds");
        let decoded = SignedAnnouncement::from_bytes(&bytes).expect("from_bytes succeeds");
        prop_assert_eq!(&decoded, &signed);

        // Monotonic seq enforcement: higher seq accepted, equal or lower rejected.
        let mut next = ann.clone();
        next.seq = seq + 1;
        prop_assert!(next.accepts_after(Some(&ann)).is_ok());
        prop_assert!(ann.accepts_after(Some(&ann)).is_err());

        // Lifetime above MAX_LIFETIME_SECONDS fails validation.
        let mut too_long = ann;
        too_long.expires_at = issued_at + MAX_LIFETIME_SECONDS + 1;
        prop_assert!(too_long.validate().is_err());
    }

    /// `announcement_pkarr` encodes 32-byte keys as 52-char z32 strings,
    /// roundtrips `PkarrItem` relay payloads, resolves back to the signed
    /// `Announcement`, and drives `Publisher` heartbeat scheduling.
    #[test]
    fn announcement_pkarr_dns_bep44_relay_payload_and_resolve_invariants(
        key_seed in prop::array::uniform32(any::<u8>()),
        node_id in prop::array::uniform32(any::<u8>()),
        name in "[a-zA-Z0-9_-]{1,16}",
        description in "[a-zA-Z0-9 _-]{0,32}",
        issued_at in 10_000u64..10_000_000,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let world_id = sk.verifying_key().to_bytes();
        prop_assert_eq!(z32_encode(&world_id).len(), 52);

        let ann = make_announcement(
            world_id,
            node_id,
            name,
            description,
            Occupancy::HasRoom,
            Visibility::Listed,
            vec!["lan".to_owned()],
            issued_at,
            DEFAULT_LIFETIME_SECONDS,
            1,
            None,
        );
        let signed = SignedAnnouncement::sign(&sk, ann.clone()).expect("sign announcement");
        let item = PkarrItem::sign(&sk, &signed).expect("sign pkarr item");
        prop_assert!(item.verify(&world_id).is_ok());

        let payload = item.to_relay_payload();
        let decoded_item = PkarrItem::from_relay_payload(&payload).expect("decode relay payload");
        prop_assert_eq!(&decoded_item, &item);

        let resolved = resolve(&world_id, &payload, issued_at).expect("resolve succeeds");
        prop_assert_eq!(&resolved, &signed);

        // Publisher schedules heartbeats and mints valid PkarrItems.
        let mut publisher =
            Publisher::new(sk, DEFAULT_LIFETIME_SECONDS).expect("valid publisher");
        prop_assert!(publisher.heartbeat_seconds() > 0);
        prop_assert!(publisher.due(issued_at));
        let pub_item = publisher
            .publish(&ann, issued_at.saturating_mul(1_000_000))
            .expect("publish succeeds");
        prop_assert!(pub_item.verify(&world_id).is_ok());
        prop_assert!(publisher.next_heartbeat_at().is_some());
    }

    /// `RelaySinks` validates base URL lists and `PublishReport` reflects
    /// `succeeded()` and `contested()` accurately across `SinkOutcome` mixes.
    #[test]
    fn announcement_relay_sinks_and_publish_report_invariants(
        has_accepted in any::<bool>(),
        has_stale in any::<bool>(),
        status in 400u16..599,
    ) {
        // Production `announcement_relay.rs`: "An empty list is valid and
        // publishes nowhere" — the empty sink list is no longer an error.
        let empty_sinks = RelaySinks::new(Vec::<String>::new()).expect("empty sink list is valid");
        prop_assert!(empty_sinks.bases().is_empty());
        let sinks = RelaySinks::new(["https://pkarr.example.com/pkarr"])
            .expect("valid https relay sink");
        prop_assert_eq!(sinks.bases().len(), 1);

        let mut outcomes = vec![(
            "https://r0.example".to_owned(),
            SinkOutcome::Refused {
                status,
                message: "err".to_owned(),
            },
        )];
        if has_accepted {
            outcomes.push(("https://r1.example".to_owned(), SinkOutcome::Accepted));
        }
        if has_stale {
            outcomes.push(("https://r2.example".to_owned(), SinkOutcome::Stale));
        }

        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), has_accepted);
        prop_assert_eq!(report.contested(), has_stale);
    }
}
