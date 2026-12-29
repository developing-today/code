//! Property-based tests for `id_sync::announcement_relay` (Run 155, Refs #10706).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashMap;
use std::future::Future;

use anyhow::{Result, bail};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{Publisher, z32_encode};
use id_sync::announcement_relay::{
    DEVELOPING_TODAY_RELAY, PublishReport, RelaySinks, SinkOutcome,
};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

const BASE_NOW_US: u64 = 1_763_500_000_000_000;
const BASE_NOW_S: u64 = 1_763_500_000;

fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(future)
}

#[derive(Clone, Debug)]
enum ScriptedReply {
    Status { status: u16, body: Vec<u8> },
    TransportErr(String),
}

#[derive(Default)]
struct ScriptedHttp {
    by_base: HashMap<String, ScriptedReply>,
    requests: Vec<HttpRequest>,
}

impl BridgeHttp for ScriptedHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        self.requests.push(request.clone());
        let base = request
            .url
            .rsplit_once('/')
            .map(|(prefix, _)| prefix.to_owned())
            .unwrap_or_default();
        match self.by_base.get(&base) {
            Some(ScriptedReply::Status { status, body }) => Ok(HttpResponse {
                status: *status,
                headers: Vec::new(),
                body: body.clone(),
            }),
            Some(ScriptedReply::TransportErr(msg)) => bail!("{msg}"),
            None => Ok(HttpResponse {
                status: 404,
                headers: Vec::new(),
                body: b"not found".to_vec(),
            }),
        }
    }
}

fn sample_world(seed: [u8; 32]) -> (SigningKey, Announcement) {
    let key = SigningKey::from_bytes(&seed);
    let node_key = SigningKey::from_bytes(&[9u8; 32]);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "relay-audit-world".to_owned(),
        description: String::new(),
        subject: Subject::Endpoint {
            node_id: node_key.verifying_key().to_bytes(),
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Unlisted,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    };
    (key, ann)
}

fn arb_scheme() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just("https://"), Just("http://")]
}

fn arb_outcome() -> impl Strategy<Value = SinkOutcome> {
    prop_oneof![
        Just(SinkOutcome::Accepted),
        Just(SinkOutcome::Stale),
        (400u16..599u16, "[a-z0-9 ]{0,16}")
            .prop_filter("non-409", |(s, _)| *s != 409)
            .prop_map(|(status, message)| SinkOutcome::Refused { status, message }),
        "[a-z0-9 ]{1,16}".prop_map(|error| SinkOutcome::Unreachable { error }),
    ]
}

fn arb_scripted_reply() -> impl Strategy<Value = ScriptedReply> {
    prop_oneof![
        (200u16..300u16).prop_map(|status| ScriptedReply::Status {
            status,
            body: Vec::new(),
        }),
        Just(ScriptedReply::Status {
            status: 409,
            body: b"stale".to_vec(),
        }),
        (400u16..600u16)
            .prop_filter("non-409", |s| *s != 409)
            .prop_map(|status| ScriptedReply::Status {
                status,
                body: format!("err-{status}").into_bytes(),
            }),
        "[a-z]{3,12}".prop_map(ScriptedReply::TransportErr),
    ]
}

proptest! {
    #[test]
    fn prop_relay_sinks_normalises_trailing_slashes_and_preserves_order(
        entries in prop::collection::vec(
            (arb_scheme(), "[a-z0-9]{1,10}", 0usize..4usize),
            0..6,
        ),
    ) {
        let mut raw_bases = Vec::new();
        let mut expected = Vec::new();
        for (idx, (scheme, host, slashes)) in entries.into_iter().enumerate() {
            let norm = format!("{scheme}{host}-{idx}.example.net/pkarr");
            let raw = format!("{norm}{}", "/".repeat(slashes));
            raw_bases.push(raw);
            expected.push(norm);
        }
        let sinks = RelaySinks::new(raw_bases).unwrap();
        prop_assert_eq!(sinks.bases(), expected.as_slice());
    }

    #[test]
    fn prop_relay_sinks_rejects_invalid_and_duplicate_bases(
        host in "[a-z0-9]{1,10}",
        slashes in 0usize..4usize,
    ) {
        let base_a = format!("https://{host}.example.net");
        let base_b = format!("{base_a}{}", "/".repeat(slashes));
        prop_assert!(RelaySinks::new([base_a.clone(), base_b]).is_err());

        prop_assert!(RelaySinks::new([format!("{host}.example.net")]).is_err(), "expected the asserted condition to hold");
        prop_assert!(RelaySinks::new([format!("ftp://{host}.example.net")]).is_err(), "expected the asserted condition to hold");
        prop_assert!(RelaySinks::new([format!("https://{host}.example.net?x=1")]).is_err(), "expected the asserted condition to hold");
        prop_assert!(RelaySinks::new([format!("https://{host}.example.net#frag")]).is_err(), "expected the asserted condition to hold");
        prop_assert!(RelaySinks::new([format!("https://{host}.example.net/a b")]).is_err(), "expected the asserted condition to hold");
        prop_assert!(RelaySinks::new(["https://"]).is_err());
        prop_assert!(RelaySinks::new(["http:///path"]).is_err());
    }

    #[test]
    fn prop_publish_report_succeeded_and_contested_predicates(
        outcomes in prop::collection::vec(("[a-z]{1,8}", arb_outcome()), 0..8),
    ) {
        let expected_succeeded = outcomes
            .iter()
            .any(|(_, o)| matches!(o, SinkOutcome::Accepted));
        let expected_contested = outcomes
            .iter()
            .any(|(_, o)| matches!(o, SinkOutcome::Stale));

        let report = PublishReport { outcomes };
        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }

    #[test]
    fn prop_publish_maps_http_status_codes_and_preserves_order(
        seed in any::<[u8; 32]>(),
        replies in prop::collection::vec(arb_scripted_reply(), 1..6),
    ) {
        let (key, ann) = sample_world(seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, 3600).unwrap();
        let item = publisher.publish(&ann, BASE_NOW_US).unwrap();

        let mut bases = Vec::with_capacity(replies.len());
        let mut http = ScriptedHttp::default();
        for (idx, reply) in replies.iter().enumerate() {
            let base = format!("https://relay-{idx}.example.net/pkarr");
            bases.push(base.clone());
            http.by_base.insert(base, reply.clone());
        }
        let sinks = RelaySinks::new(bases.clone()).unwrap();
        let report = block_on(sinks.publish(&mut http, &world_key, &item));

        prop_assert_eq!(report.outcomes.len(), bases.len());
        prop_assert_eq!(http.requests.len(), bases.len());

        let expected_suffix = z32_encode(&world_key);
        for (idx, ((out_base, outcome), reply)) in
            report.outcomes.iter().zip(replies.iter()).enumerate()
        {
            prop_assert_eq!(out_base, &bases[idx]);
            prop_assert_eq!(&http.requests[idx].method, "PUT");
            prop_assert_eq!(
                &http.requests[idx].url,
                &format!("{}/{expected_suffix}", bases[idx])
            );
            match reply {
                ScriptedReply::Status { status, .. } if (200..300).contains(status) => {
                    prop_assert_eq!(outcome, &SinkOutcome::Accepted);
                }
                ScriptedReply::Status { status: 409, .. } => {
                    prop_assert_eq!(outcome, &SinkOutcome::Stale);
                }
                ScriptedReply::Status { status, body } => {
                    prop_assert_eq!(
                        outcome,
                        &SinkOutcome::Refused {
                            status: *status,
                            message: String::from_utf8_lossy(body).into_owned(),
                        }
                    );
                }
                ScriptedReply::TransportErr(msg) => {
                    match outcome {
                        SinkOutcome::Unreachable { error } => prop_assert!(error.contains(msg)),
                        other => prop_assert!(false, "expected Unreachable, got {other:?}"),
                    }
                }
            }
        }
    }

    #[test]
    fn prop_fetch_payloads_preserves_order_and_requires_200(
        key in any::<[u8; 32]>(),
        statuses in prop::collection::vec(100u16..599u16, 1..6),
    ) {
        let mut bases = Vec::with_capacity(statuses.len());
        let mut http = ScriptedHttp::default();
        for (idx, status) in statuses.iter().enumerate() {
            let base = format!("https://fetch-{idx}.example.net/pkarr");
            bases.push(base.clone());
            http.by_base.insert(
                base,
                ScriptedReply::Status {
                    status: *status,
                    body: vec![idx as u8, 42],
                },
            );
        }
        let sinks = RelaySinks::new(bases.clone()).unwrap();
        let results = block_on(sinks.fetch_payloads(&mut http, &key));
        prop_assert_eq!(results.len(), bases.len());
        for (idx, ((out_base, res), status)) in
            results.into_iter().zip(statuses.iter()).enumerate()
        {
            prop_assert_eq!(&out_base, &bases[idx]);
            prop_assert_eq!(&http.requests[idx].method, "GET");
            if *status == 200 {
                prop_assert_eq!(res.unwrap(), vec![idx as u8, 42]);
            } else {
                prop_assert!(res.is_err());
            }
        }
    }

    #[test]
    fn prop_fetch_selects_highest_seq_valid_and_skips_corrupt(
        seed in any::<[u8; 32]>(),
        delta_us in 1u64..10_000_000u64,
        corrupt_first in any::<bool>(),
    ) {
        let (key, ann) = sample_world(seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, 3600).unwrap();
        let older = publisher.publish(&ann, BASE_NOW_US).unwrap();
        let newer = publisher.publish(&ann, BASE_NOW_US + delta_us).unwrap();

        let mut corrupt = newer.to_relay_payload();
        if let Some(last) = corrupt.last_mut() {
            *last ^= 0xff;
        }

        let bases = vec![
            "https://r0.example.net/pkarr".to_owned(),
            "https://r1.example.net/pkarr".to_owned(),
            "https://r2.example.net/pkarr".to_owned(),
        ];
        let mut http = ScriptedHttp::default();
        if corrupt_first {
            http.by_base.insert(
                bases[0].clone(),
                ScriptedReply::Status { status: 200, body: corrupt },
            );
            http.by_base.insert(
                bases[1].clone(),
                ScriptedReply::Status { status: 200, body: older.to_relay_payload() },
            );
            http.by_base.insert(
                bases[2].clone(),
                ScriptedReply::Status { status: 200, body: newer.to_relay_payload() },
            );
        } else {
            http.by_base.insert(
                bases[0].clone(),
                ScriptedReply::Status { status: 200, body: newer.to_relay_payload() },
            );
            http.by_base.insert(
                bases[1].clone(),
                ScriptedReply::Status { status: 503, body: b"down".to_vec() },
            );
            http.by_base.insert(
                bases[2].clone(),
                ScriptedReply::Status { status: 200, body: older.to_relay_payload() },
            );
        }

        let sinks = RelaySinks::new(bases).unwrap();
        let fetched = block_on(sinks.fetch(&mut http, &world_key, BASE_NOW_S + 60)).unwrap();
        prop_assert_eq!(fetched.announcement.seq, newer.timestamp_us);
    }
}

#[test]
fn default_relay_constant_is_accepted_by_relay_sinks() {
    let sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY]).unwrap();
    assert_eq!(sinks.bases(), [DEVELOPING_TODAY_RELAY]);
}
