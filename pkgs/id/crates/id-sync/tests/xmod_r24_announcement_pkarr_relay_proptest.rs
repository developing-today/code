//! Cross-module property-based tests for `announcement`, `announcement_pkarr`,
//! and `announcement_relay` (Run 24).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::announcement_pkarr::{
    DHT_RETENTION_SECONDS, PkarrItem, Publisher, resolve, z32_encode,
};
use id_sync::announcement_relay::{RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

fn arb_name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _-]{1,24}"
}

fn arb_desc() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 ._-]{0,48}"
}

fn arb_tags() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec("[a-z0-9-]{1,12}", 0..=4)
}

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
    tags: Vec<String>,
    visibility: Visibility,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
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
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    }
}

struct MockRelayHttp {
    responses: VecDeque<Result<HttpResponse>>,
    requests: Vec<HttpRequest>,
}

impl MockRelayHttp {
    fn new(responses: Vec<Result<HttpResponse>>) -> Self {
        Self {
            responses: responses.into(),
            requests: Vec::new(),
        }
    }
}

impl BridgeHttp for MockRelayHttp {
    fn request(
        &mut self,
        request: HttpRequest,
    ) -> impl std::future::Future<Output = Result<HttpResponse>> + Send {
        self.requests.push(request);
        let next = self
            .responses
            .pop_front()
            .unwrap_or_else(|| bail!("no mock response configured"));
        std::future::ready(next)
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Signed announcements round-trip through wire bytes, PkarrItem, and
    /// `resolve`, preserving every field and respecting expiry bounds.
    #[test]
    fn signed_announcement_pkarr_resolve_round_trip(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        name in arb_name(),
        description in arb_desc(),
        occupancy in arb_occupancy(),
        tags in arb_tags(),
        visibility in arb_visibility(),
        issued_at in 1_000_000_u64..2_000_000_000_u64,
        lifetime in 10_u64..=MAX_LIFETIME_SECONDS,
        seq in 1_u64..1_000_000_u64,
    ) {
        let world_key = SigningKey::from_bytes(&world_seed);
        let world_id = world_key.verifying_key().to_bytes();
        let mut node_id = node_seed;
        if node_id == world_id {
            node_id[0] ^= 0xff;
        }

        let ann = make_announcement(
            world_id,
            node_id,
            name,
            description,
            occupancy,
            tags,
            visibility,
            issued_at,
            lifetime,
            seq,
        );
        ann.validate().unwrap();
        ann.validate_at(issued_at).unwrap();

        let signed = SignedAnnouncement::sign(&world_key, ann.clone()).unwrap();
        signed.verify().unwrap();
        signed.verify_at(issued_at).unwrap();

        let wire = signed.to_bytes().unwrap();
        let decoded = SignedAnnouncement::from_bytes(&wire).unwrap();
        prop_assert_eq!(&decoded, &signed);

        let item = PkarrItem::sign(&world_key, &signed).unwrap();
        item.verify(&world_id).unwrap();
        let payload = item.to_relay_payload();
        let item_rt = PkarrItem::from_relay_payload(&payload).unwrap();
        prop_assert_eq!(&item_rt, &item);

        let resolved = resolve(&world_id, &payload, issued_at).unwrap();
        prop_assert_eq!(resolved.announcement, ann);

        // Resolving past expires_at must fail closed.
        let expired = resolve(&world_id, &payload, issued_at.saturating_add(lifetime).saturating_add(1));
        prop_assert!(expired.is_err());
    }

    /// `Announcement::accepts_after` enforces strict monotonic `seq` per world
    /// and rejects cross-world replacements.
    #[test]
    fn accepts_after_enforces_strict_seq_monotonicity(
        world_a in any::<[u8; 32]>(),
        world_b in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        seq_a in 1_u64..100_000_u64,
        seq_b in 1_u64..100_000_u64,
    ) {
        let prev = make_announcement(
            world_a,
            node_id,
            "world".to_owned(),
            "desc".to_owned(),
            Occupancy::HasRoom,
            vec![],
            Visibility::Listed,
            1_700_000_000,
            3600,
            seq_a,
        );
        let next_same_world = make_announcement(
            world_a,
            node_id,
            "world".to_owned(),
            "desc".to_owned(),
            Occupancy::NearFull,
            vec![],
            Visibility::Listed,
            1_700_000_100,
            3600,
            seq_b,
        );

        let ok = next_same_world.accepts_after(Some(&prev)).is_ok();
        prop_assert_eq!(ok, seq_b > seq_a);

        if world_b != world_a {
            let other_world = make_announcement(
                world_b,
                node_id,
                "other".to_owned(),
                "desc".to_owned(),
                Occupancy::HasRoom,
                vec![],
                Visibility::Listed,
                1_700_000_100,
                3600,
                seq_a.saturating_add(1),
            );
            prop_assert!(other_world.accepts_after(Some(&prev)).is_err());
        }
    }

    /// `Publisher` advances BEP44 timestamps strictly monotonically even when
    /// the wall clock regresses, and schedules heartbeats at `min(lifetime, DHT_RETENTION) / 2`.
    #[test]
    fn publisher_heartbeat_and_monotone_timestamps(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        lifetime in 2_u64..=MAX_LIFETIME_SECONDS,
        t1_sec in 1_000_000_u64..1_900_000_000_u64,
        delta_us in -5_000_000_i64..5_000_000_i64,
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let mut node_id = node_seed;
        if node_id == world_id {
            node_id[0] ^= 0x01;
        }

        let mut publisher = Publisher::new(key, lifetime).unwrap();
        let expected_hb = (lifetime.min(DHT_RETENTION_SECONDS) / 2).max(1);
        prop_assert_eq!(publisher.heartbeat_seconds(), expected_hb);
        prop_assert!(publisher.due(t1_sec));
        prop_assert_eq!(publisher.next_heartbeat_at(), None);

        let template = make_announcement(
            world_id,
            node_id,
            "alpha".to_owned(),
            "heartbeat test".to_owned(),
            Occupancy::HasRoom,
            vec!["test".to_owned()],
            Visibility::Listed,
            0,
            lifetime,
            0,
        );

        let t1_us = t1_sec * 1_000_000;
        let first = publisher.publish(&template, t1_us).unwrap();
        prop_assert_eq!(first.timestamp_us, t1_us);
        prop_assert_eq!(publisher.next_heartbeat_at(), Some(t1_sec + expected_hb));
        prop_assert!(!publisher.due(t1_sec + expected_hb - 1));
        prop_assert!(publisher.due(t1_sec + expected_hb));

        let t2_us = if delta_us >= 0 {
            t1_us.saturating_add(delta_us as u64)
        } else {
            t1_us.saturating_sub(delta_us.unsigned_abs())
        };
        let second = publisher.publish(&template, t2_us).unwrap();
        prop_assert!(second.timestamp_us > first.timestamp_us);
    }

    /// `RelaySinks::publish` classifies HTTP 2xx, 409, other statuses, and
    /// transport failures consistently, and `PublishReport` flags match.
    #[test]
    fn relay_sinks_publish_outcome_classification(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        status_codes in prop::collection::vec(
            prop_oneof![Just(200_u16), Just(204_u16), Just(409_u16), Just(500_u16), Just(0_u16)],
            1..=4,
        ),
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let mut node_id = node_seed;
        if node_id == world_id {
            node_id[0] ^= 0x55;
        }
        let ann = make_announcement(
            world_id,
            node_id,
            "relay-world".to_owned(),
            "desc".to_owned(),
            Occupancy::HasRoom,
            vec![],
            Visibility::Listed,
            1_700_000_000,
            3600,
            1,
        );
        let signed = SignedAnnouncement::sign(&key, ann).unwrap();
        let item = PkarrItem::sign(&key, &signed).unwrap();

        let bases: Vec<String> = (0..status_codes.len())
            .map(|i| format!("https://relay-{i}.example.test/pkarr/"))
            .collect();
        let sinks = RelaySinks::new(bases).unwrap();
        prop_assert_eq!(sinks.bases().len(), status_codes.len());
        for b in sinks.bases() {
            prop_assert!(!b.ends_with('/'));
        }

        let responses: Vec<Result<HttpResponse>> = status_codes
            .iter()
            .map(|&code| {
                if code == 0 {
                    bail!("connection reset")
                } else {
                    Ok(HttpResponse {
                        status: code,
                        headers: vec![],
                        body: b"resp".to_vec(),
                    })
                }
            })
            .collect();

        let mut http = MockRelayHttp::new(responses);
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let report = rt.block_on(sinks.publish(&mut http, &world_id, &item));

        prop_assert_eq!(report.outcomes.len(), status_codes.len());
        prop_assert_eq!(http.requests.len(), status_codes.len());
        let expected_suffix = format!("/{}", z32_encode(&world_id));
        for req in &http.requests {
            prop_assert_eq!(&req.method, "PUT");
            prop_assert!(req.url.ends_with(&expected_suffix));
        }

        let any_2xx = status_codes.iter().any(|&c| (200..300).contains(&c));
        let any_409 = status_codes.contains(&409);
        prop_assert_eq!(report.succeeded(), any_2xx);
        prop_assert_eq!(report.contested(), any_409);

        for ((_, outcome), &code) in report.outcomes.iter().zip(status_codes.iter()) {
            match code {
                0 => prop_assert!(matches!(outcome, SinkOutcome::Unreachable { .. }), "expected Unreachable"),
                200..=299 => prop_assert_eq!(outcome, &SinkOutcome::Accepted),
                409 => prop_assert_eq!(outcome, &SinkOutcome::Stale),
                other => prop_assert!(matches!(outcome, SinkOutcome::Refused { status, .. } if *status == other), "expected Refused"),
            }
        }
    }
}
