//! Property-based tests for `id_sync::announcement_relay`
//! (Run 148 audit, Refs #10706, #18843, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use futures_lite::future::block_on;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{Publisher, z32_encode};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum ScriptedReply {
    Status(u16, Vec<u8>),
    Error(String),
}

struct MockRelayHttp {
    replies: BTreeMap<String, ScriptedReply>,
    seen: Vec<HttpRequest>,
}

impl MockRelayHttp {
    fn new(replies: BTreeMap<String, ScriptedReply>) -> Self {
        Self {
            replies,
            seen: Vec::new(),
        }
    }
}

impl BridgeHttp for MockRelayHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        self.seen.push(request.clone());
        let base = request
            .url
            .rsplit_once('/')
            .map_or(request.url.as_str(), |(b, _)| b);
        match self.replies.get(base) {
            Some(ScriptedReply::Status(status, body)) => Ok(HttpResponse {
                status: *status,
                headers: Vec::new(),
                body: body.clone(),
            }),
            Some(ScriptedReply::Error(msg)) => bail!("{msg}"),
            None => Ok(HttpResponse {
                status: 404,
                headers: Vec::new(),
                body: b"not found".to_vec(),
            }),
        }
    }
}

fn sample_announcement(key: &SigningKey) -> Announcement {
    Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "relay-test-world".to_owned(),
        description: "proptest relay announcement".to_owned(),
        subject: Subject::Endpoint {
            node_id: [0x22_u8; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    }
}

fn arb_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400_u16..600_u16).prop_map(|status| SinkOutcome::Refused {
            status,
            message: "err".to_owned(),
        }),
        Just(SinkOutcome::Unreachable {
            error: "timeout".to_owned(),
        }),
    ]
}

proptest! {
    #[test]
    fn relay_sinks_normalizes_trailing_slashes_and_rejects_invalid_or_duplicate_urls(
        host in "[a-z]{3,10}\\.[a-z]{2,5}",
        use_https in any::<bool>(),
        slashes in 0_usize..=4,
    ) {
        let scheme = if use_https { "https://" } else { "http://" };
        let canonical = format!("{scheme}{host}/pkarr");
        let with_slashes = format!("{canonical}{}", "/".repeat(slashes));

        let sinks = RelaySinks::new([with_slashes.clone()]).unwrap();
        prop_assert_eq!(sinks.bases(), &[canonical.clone()]);

        // Normalized duplicates are rejected.
        prop_assert!(RelaySinks::new([canonical.clone(), format!("{canonical}/")]).is_err(), "expected the asserted condition to hold");

        // Missing scheme, empty host, query, fragment, and whitespace are rejected.
        prop_assert!(RelaySinks::new([host.clone()]).is_err());
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new([format!("{canonical}?x=1")]).is_err(), "expected the asserted condition to hold");
        prop_assert!(RelaySinks::new([format!("{canonical}#frag")]).is_err(), "expected the asserted condition to hold");
        prop_assert!(RelaySinks::new([format!("{canonical} bad")]).is_err(), "expected the asserted condition to hold");
    }

    #[test]
    fn publish_report_succeeded_and_contested_match_outcome_predicates(
        outcomes in prop::collection::vec(arb_outcome(), 0..=8)
    ) {
        let has_accepted = outcomes.iter().any(|o| *o == SinkOutcome::Accepted);
        let has_stale = outcomes.iter().any(|o| *o == SinkOutcome::Stale);
        let report = PublishReport {
            outcomes: outcomes
                .into_iter()
                .enumerate()
                .map(|(i, o)| (format!("https://r{i}.example"), o))
                .collect(),
        };
        prop_assert_eq!(report.succeeded(), has_accepted);
        prop_assert_eq!(report.contested(), has_stale);
    }

    #[test]
    fn publish_maps_statuses_and_errors_in_order_with_z32_url(
        seed in any::<[u8; 32]>(),
        codes in prop::collection::vec(0_u8..4, 1..=6),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let fields = sample_announcement(&key);
        let mut publisher = Publisher::new(key, 3600).unwrap();
        let item = publisher.publish(&fields, 1_763_500_000_000_000).unwrap();

        let mut bases = Vec::new();
        let mut replies = BTreeMap::new();
        for (idx, code) in codes.iter().enumerate() {
            let base = format!("https://relay{idx}.example/pkarr");
            bases.push(base.clone());
            let reply = match code {
                0 => ScriptedReply::Status(204, Vec::new()),
                1 => ScriptedReply::Status(409, b"stale".to_vec()),
                2 => ScriptedReply::Status(503, b"busy".to_vec()),
                _ => ScriptedReply::Error("refused".to_owned()),
            };
            replies.insert(base, reply);
        }

        let sinks = RelaySinks::new(bases.clone()).unwrap();
        let mut http = MockRelayHttp::new(replies);
        let report = block_on(sinks.publish(&mut http, &world_key, &item));

        prop_assert_eq!(report.outcomes.len(), bases.len());
        prop_assert_eq!(http.seen.len(), bases.len());
        let encoded_key = z32_encode(&world_key);
        for ((idx, code), ((base, outcome), req)) in codes
            .iter()
            .enumerate()
            .zip(report.outcomes.iter().zip(http.seen.iter()))
        {
            prop_assert_eq!(base, &bases[idx]);
            prop_assert_eq!(&req.method, "PUT");
            prop_assert_eq!(&req.url, &format!("{base}/{encoded_key}"));
            match code {
                0 => prop_assert_eq!(outcome, &SinkOutcome::Accepted),
                1 => prop_assert_eq!(outcome, &SinkOutcome::Stale),
                2 => prop_assert!(matches!(outcome, SinkOutcome::Refused { status: 503, .. }), "expected SinkOutcome::Refused"),
                _ => prop_assert!(matches!(outcome, SinkOutcome::Unreachable { .. }), "expected SinkOutcome::Unreachable"),
            }
        }
    }

    #[test]
    fn fetch_selects_highest_seq_valid_announcement_ignoring_bad_relays(
        seed in any::<[u8; 32]>(),
        delta_us in 1_u64..10_000_000,
        flip_order in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let fields = sample_announcement(&key);
        let base_us: u64 = 1_763_500_000_000_000;
        let now_s: u64 = 1_763_500_060;

        let mut publisher = Publisher::new(key, 3600).unwrap();
        let older = publisher.publish(&fields, base_us).unwrap();
        let newer = publisher.publish(&fields, base_us + delta_us).unwrap();

        let mut corrupt = newer.to_relay_payload();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0xFF;
        }

        let mut replies = BTreeMap::new();
        let (b_old, b_new) = if flip_order {
            ("https://r2.example", "https://r1.example")
        } else {
            ("https://r1.example", "https://r2.example")
        };
        replies.insert(b_old.to_owned(), ScriptedReply::Status(200, older.to_relay_payload()));
        replies.insert(b_new.to_owned(), ScriptedReply::Status(200, newer.to_relay_payload()));
        replies.insert("https://r3.example".to_owned(), ScriptedReply::Status(200, corrupt));
        replies.insert("https://r4.example".to_owned(), ScriptedReply::Error("down".to_owned()));

        let sinks = RelaySinks::new([
            "https://r1.example",
            "https://r2.example",
            "https://r3.example",
            "https://r4.example",
        ])
        .unwrap();
        let mut http = MockRelayHttp::new(replies);
        let fetched = block_on(sinks.fetch(&mut http, &world_key, now_s)).unwrap();
        prop_assert_eq!(fetched.announcement.seq, newer.timestamp_us);
    }

    #[test]
    fn empty_sinks_or_all_failing_relays_fail_cleanly(
        seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let world_key = key.verifying_key().to_bytes();
        let fields = sample_announcement(&key);
        let mut publisher = Publisher::new(key, 3600).unwrap();
        let item = publisher.publish(&fields, 1_763_500_000_000_000).unwrap();

        let empty = RelaySinks::new(Vec::<String>::new()).unwrap();
        let mut http = MockRelayHttp::new(BTreeMap::new());
        let report = block_on(empty.publish(&mut http, &world_key, &item));
        prop_assert!(!report.succeeded());
        prop_assert!(!report.contested());
        prop_assert!(block_on(empty.fetch(&mut http, &world_key, 1_763_500_060)).is_err());

        let failing = RelaySinks::new(["https://missing.example"]).unwrap();
        prop_assert!(block_on(failing.fetch(&mut http, &world_key, 1_763_500_060)).is_err());
    }
}
