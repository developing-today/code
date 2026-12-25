//! Property-based tests for `id_sync::announcement_relay` covering
//! `RelaySinks` URL validation/normalization, `PublishReport` predicates, and
//! `publish`/`fetch` invariants over an in-memory `BridgeHttp` mock (#4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use anyhow::{Result, anyhow};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{PkarrItem, z32_encode};
use id_sync::announcement_relay::{PublishReport, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

struct MockRelayHttp {
    put_responses: BTreeMap<String, Result<HttpResponse>>,
    get_responses: BTreeMap<String, Result<HttpResponse>>,
}

impl MockRelayHttp {
    fn new() -> Self {
        Self {
            put_responses: BTreeMap::new(),
            get_responses: BTreeMap::new(),
        }
    }
}

impl BridgeHttp for MockRelayHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let table = match request.method.as_str() {
            "PUT" => &self.put_responses,
            "GET" => &self.get_responses,
            other => return Err(anyhow!("unexpected method {other}")),
        };
        match table.get(&request.url) {
            Some(Ok(resp)) => Ok(resp.clone()),
            Some(Err(err)) => Err(anyhow!("{err}")),
            None => Ok(HttpResponse {
                status: 404,
                headers: Vec::new(),
                body: b"not found".to_vec(),
            }),
        }
    }
}

fn sink_outcome_strategy() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..599u16)
            .prop_filter("exclude 409", |&s| s != 409)
            .prop_map(|status| SinkOutcome::Refused {
                status,
                message: "refused".to_owned(),
            }),
        Just(SinkOutcome::Unreachable {
            error: "timeout".to_owned(),
        }),
    ]
}

fn make_signed_item(
    world_sk: &SigningKey,
    issued_at: u64,
    lifetime: u64,
    seq: u64,
) -> (SignedAnnouncement, PkarrItem) {
    let body = Announcement {
        world_id: world_sk.verifying_key().to_bytes(),
        name: "relay-audit".to_owned(),
        description: "announcement relay test".to_owned(),
        subject: Subject::Endpoint {
            node_id: world_sk.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["audit".to_owned()],
        visibility: Visibility::Listed,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq,
        facts_hash: None,
    };
    let signed = SignedAnnouncement::sign(world_sk, body).unwrap();
    let item = PkarrItem::sign(world_sk, &signed).unwrap();
    (signed, item)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `RelaySinks::new` strips trailing slashes, preserves order, rejects
    /// duplicates after normalization, and rejects bad schemes, empty hosts,
    /// queries, fragments, and whitespace.
    #[test]
    fn relay_sinks_validation_and_normalization(
        hosts in prop::collection::btree_set(r"[a-z0-9]{1,8}\.example\.com", 0..=4),
        trailing_slashes in 0usize..=3,
        use_https in any::<bool>(),
    ) {
        let scheme = if use_https { "https://" } else { "http://" };
        let slash = "/".repeat(trailing_slashes);
        let raw_urls: Vec<String> = hosts
            .iter()
            .map(|h| format!("{scheme}{h}/pkarr{slash}"))
            .collect();
        let expected: Vec<String> = hosts
            .iter()
            .map(|h| format!("{scheme}{h}/pkarr"))
            .collect();

        let sinks = RelaySinks::new(raw_urls.clone()).unwrap();
        prop_assert_eq!(sinks.bases(), expected.as_slice());

        // Duplicate after trailing-slash normalization fails closed.
        if let Some(first) = expected.first() {
            let dup = vec![first.clone(), format!("{first}///")];
            prop_assert!(RelaySinks::new(dup).is_err());
        }

        // Invalid URLs fail closed.
        prop_assert!(RelaySinks::new(["ftp://relay.example.com"]).is_err());
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["https:///path"]).is_err());
        prop_assert!(RelaySinks::new(["https://relay.example.com?q=1"]).is_err());
        prop_assert!(RelaySinks::new(["https://relay.example.com#frag"]).is_err());
        prop_assert!(RelaySinks::new(["https://relay.example.com/a b"]).is_err());
    }

    /// `PublishReport::succeeded` and `contested` match exact existential
    /// predicates over arbitrary outcome lists.
    #[test]
    fn publish_report_predicates(
        outcomes in prop::collection::vec(sink_outcome_strategy(), 0..=8),
    ) {
        let report = PublishReport {
            outcomes: outcomes
                .iter()
                .enumerate()
                .map(|(i, o)| (format!("https://r{i}.example.com"), o.clone()))
                .collect(),
        };
        let has_accepted = outcomes.iter().any(|o| *o == SinkOutcome::Accepted);
        let has_stale = outcomes.iter().any(|o| *o == SinkOutcome::Stale);
        prop_assert_eq!(report.succeeded(), has_accepted);
        prop_assert_eq!(report.contested(), has_stale);
    }

    /// `publish` classifies 2xx/409/other/error per relay in order, and
    /// `fetch` selects the valid announcement with the highest `seq` while
    /// skipping broken or unreachable relays.
    #[test]
    fn publish_classification_and_fetch_highest_seq_winner(
        world_seed in any::<[u8; 32]>(),
        issued_at in 10_000u64..1_000_000,
        lifetime in 60u64..3_600,
        seqs in prop::collection::vec(1u64..10_000, 2..=4),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let world_sk = SigningKey::from_bytes(&world_seed);
        let world_key = world_sk.verifying_key().to_bytes();
        let z32 = z32_encode(&world_key);
        let now = issued_at.saturating_add(10);

        let mut bases = Vec::new();
        let mut mock = MockRelayHttp::new();
        let mut max_seq = 0u64;

        for (i, &seq) in seqs.iter().enumerate() {
            let base = format!("https://r{i}.example.com/pkarr");
            let url = format!("{base}/{z32}");
            bases.push(base);
            let (_signed, item) = make_signed_item(&world_sk, issued_at, lifetime, seq);
            max_seq = max_seq.max(seq);

            let put_resp = match i % 4 {
                0 => Ok(HttpResponse { status: 200, headers: vec![], body: vec![] }),
                1 => Ok(HttpResponse { status: 409, headers: vec![], body: b"stale".to_vec() }),
                2 => Ok(HttpResponse { status: 503, headers: vec![], body: b"busy".to_vec() }),
                _ => Err(anyhow!("offline")),
            };
            mock.put_responses.insert(url.clone(), put_resp);
            mock.get_responses.insert(
                url,
                Ok(HttpResponse {
                    status: 200,
                    headers: vec![],
                    body: item.to_relay_payload(),
                }),
            );
        }

        // Add one unreachable relay that should be skipped by fetch.
        let bad_base = "https://bad.example.com/pkarr".to_owned();
        let bad_url = format!("{bad_base}/{z32}");
        bases.push(bad_base);
        mock.put_responses.insert(bad_url.clone(), Err(anyhow!("down")));
        mock.get_responses.insert(bad_url, Err(anyhow!("down")));

        let sinks = RelaySinks::new(bases).unwrap();
        let (_signed_pub, item_pub) = make_signed_item(&world_sk, issued_at, lifetime, max_seq);

        let (report, fetched) = rt.block_on(async {
            let report = sinks.publish(&mut mock, &world_key, &item_pub).await;
            let fetched = sinks.fetch(&mut mock, &world_key, now).await.unwrap();
            (report, fetched)
        });

        prop_assert!(report.succeeded());
        prop_assert!(report.contested());
        prop_assert_eq!(report.outcomes.len(), seqs.len() + 1);
        prop_assert_eq!(fetched.announcement.seq, max_seq);

        // Empty relay list fails cleanly on fetch.
        let empty = RelaySinks::new(Vec::<String>::new()).unwrap();
        let empty_res = rt.block_on(empty.fetch(&mut mock, &world_key, now));
        prop_assert!(empty_res.is_err());
    }
}
