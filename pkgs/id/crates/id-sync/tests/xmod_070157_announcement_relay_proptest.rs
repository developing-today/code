//! Property-based invariants for `id_sync::announcement_relay` (#10706, #18843).
//!
//! Covers:
//! - `RelaySinks::new` URL normalization (trailing slash stripping), order preservation,
//!   duplicate rejection, and invalid-URL rejection (scheme, host, query, fragment, whitespace).
//! - `RelaySinks::publish` HTTP status classification (`200..300` -> `Accepted`, `409` -> `Stale`,
//!   other -> `Refused`, transport error -> `Unreachable`), `PublishReport::succeeded`/`contested`,
//!   and request wire shape (`PUT`, z32 URL suffix, content-type header).
//! - `RelaySinks::fetch` highest-`seq` selection across permutations of healthy, stale, malformed,
//!   404, and unreachable relays.
//! - `RelaySinks::fetch_payloads` order preservation and HTTP 200 gating, plus empty-sink bounds.

use std::collections::{BTreeSet, HashMap};

use anyhow::{Result, bail, ensure};
use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::announcement_pkarr::{Publisher, z32_encode};
use id_sync::announcement_relay::{DEVELOPING_TODAY_RELAY, RelaySinks, SinkOutcome};
use id_sync::bridge_http::{BridgeHttp, HttpRequest, HttpResponse};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;
const NOW_US: u64 = 1_763_500_000_000_000;

fn arb_label() -> impl Strategy<Value = String> {
    proptest::collection::vec(b'a'..=b'z', 2..=10)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_default())
}

#[derive(Clone, Debug)]
enum ScriptedReply {
    Status(u16, String),
    TransportErr(String),
}

fn arb_scripted_reply() -> impl Strategy<Value = ScriptedReply> {
    prop_oneof![
        (200u16..300u16).prop_map(|s| ScriptedReply::Status(s, String::new())),
        Just(ScriptedReply::Status(409, "stale".to_owned())),
        prop_oneof![
            Just(400u16),
            Just(403u16),
            Just(404u16),
            Just(500u16),
            Just(503u16)
        ]
        .prop_flat_map(|s| arb_label().prop_map(move |m| ScriptedReply::Status(s, m))),
        arb_label().prop_map(ScriptedReply::TransportErr),
    ]
}

struct ScriptedHttp {
    replies: HashMap<String, ScriptedReply>,
    seen: Vec<HttpRequest>,
}

impl BridgeHttp for ScriptedHttp {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let base = request
            .url
            .rsplit_once('/')
            .map_or(request.url.as_str(), |(prefix, _)| prefix)
            .to_owned();
        self.seen.push(request);
        match self.replies.get(&base) {
            Some(ScriptedReply::Status(status, body)) => Ok(HttpResponse {
                status: *status,
                headers: Vec::new(),
                body: body.as_bytes().to_vec(),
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

struct PayloadHttp {
    by_base: HashMap<String, Result<HttpResponse, String>>,
}

impl BridgeHttp for PayloadHttp {
    #[allow(clippy::unused_async_trait_impl)]
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        let base = request
            .url
            .rsplit_once('/')
            .map_or(request.url.as_str(), |(prefix, _)| prefix)
            .to_owned();
        match self.by_base.get(&base) {
            Some(Ok(resp)) => Ok(resp.clone()),
            Some(Err(msg)) => bail!("{msg}"),
            None => Ok(HttpResponse {
                status: 404,
                headers: Vec::new(),
                body: Vec::new(),
            }),
        }
    }
}

fn sample_world(seed: u8) -> (SigningKey, Announcement) {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "harbor".to_owned(),
        description: "quiet".to_owned(),
        subject: Subject::Endpoint {
            node_id: [0x42; 32],
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sailing".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 0,
        expires_at: 1,
        seq: 0,
        facts_hash: None,
    };
    (key, ann)
}

proptest! {
    #[test]
    fn relay_sinks_new_normalizes_trailing_slashes_preserves_order_and_rejects_duplicates(
        specs in proptest::collection::vec((any::<bool>(), arb_label(), 0usize..=4usize), 1..=6),
    ) {
        let mut raw_urls = Vec::new();
        let mut expected_normalized = Vec::new();
        let mut seen = BTreeSet::new();

        for (use_https, label, slash_count) in specs {
            let scheme = if use_https { "https" } else { "http" };
            let canonical = format!("{scheme}://{label}.example/pkarr");
            if !seen.insert(canonical.clone()) {
                continue;
            }
            let with_slashes = format!("{canonical}{}", "/".repeat(slash_count));
            raw_urls.push(with_slashes);
            expected_normalized.push(canonical);
        }

        let sinks = RelaySinks::new(raw_urls.clone())
            .map_err(|e| TestCaseError::fail(format!("valid relay URLs rejected: {e}")))?;
        prop_assert_eq!(sinks.bases(), expected_normalized.as_slice());

        // Adding a duplicate of the first entry with an extra trailing slash must fail.
        if let Some(first) = expected_normalized.first() {
            let mut dup = raw_urls;
            dup.push(format!("{first}/"));
            prop_assert!(RelaySinks::new(dup).is_err());
        }
    }

    #[test]
    fn relay_sinks_new_rejects_invalid_urls(label in arb_label(), extra in arb_label()) {
        let invalid = [
            format!("{label}.example"),
            format!("ftp://{label}.example"),
            "https://".to_owned(),
            "http:///path".to_owned(),
            format!("https://{label}.example/?q={extra}"),
            format!("https://{label}.example/#{extra}"),
            format!("https://{label}.example/ {extra}"),
            format!("https://{label}.example/\t{extra}"),
        ];
        for bad in invalid {
            prop_assert!(
                RelaySinks::new([bad.as_str()]).is_err(),
                "expected invalid relay URL to be rejected: {bad}"
            );
        }
    }

    #[test]
    fn publish_classifies_statuses_and_computes_report_predicates(
        world_seed in 1u8..=100u8,
        replies in proptest::collection::vec(arb_scripted_reply(), 1..=6),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|e| TestCaseError::fail(format!("runtime build failed: {e}")))?;

        let (key, ann) = sample_world(world_seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, 3_600)
            .map_err(|e| TestCaseError::fail(format!("publisher new failed: {e}")))?;
        let item = publisher
            .publish(&ann, NOW_US)
            .map_err(|e| TestCaseError::fail(format!("publish item failed: {e}")))?;

        let mut bases = Vec::with_capacity(replies.len());
        let mut reply_map = HashMap::new();
        for (idx, reply) in replies.iter().enumerate() {
            let base = format!("https://relay-{idx}.example/pkarr");
            reply_map.insert(base.clone(), reply.clone());
            bases.push(base);
        }

        let sinks = RelaySinks::new(bases.clone())
            .map_err(|e| TestCaseError::fail(format!("sinks new failed: {e}")))?;
        let mut http = ScriptedHttp {
            replies: reply_map,
            seen: Vec::new(),
        };

        let report = rt.block_on(sinks.publish(&mut http, &world_key, &item));
        prop_assert_eq!(report.outcomes.len(), bases.len());
        prop_assert_eq!(http.seen.len(), bases.len());

        let expected_suffix = z32_encode(&world_key);
        let mut expected_succeeded = false;
        let mut expected_contested = false;

        for ((base, reply), ((out_base, outcome), req)) in bases
            .iter()
            .zip(replies.iter())
            .zip(report.outcomes.iter().zip(http.seen.iter()))
        {
            prop_assert_eq!(out_base, base);
            prop_assert_eq!(req.method.as_str(), "PUT");
            let expected_url = format!("{base}/{expected_suffix}");
            prop_assert_eq!(req.url.as_str(), expected_url.as_str());
            prop_assert!(req.headers.iter().any(|(k, v)| {
                k == "content-type" && v == "application/pkarr.org/relays#payload"
            }), "expected pkarr relay content-type header");

            match reply {
                ScriptedReply::Status(status, _) if (200..300).contains(status) => {
                    expected_succeeded = true;
                    prop_assert_eq!(outcome, &SinkOutcome::Accepted);
                }
                ScriptedReply::Status(409, _) => {
                    expected_contested = true;
                    prop_assert_eq!(outcome, &SinkOutcome::Stale);
                }
                ScriptedReply::Status(status, msg) => {
                    prop_assert_eq!(
                        outcome,
                        &SinkOutcome::Refused {
                            status: *status,
                            message: msg.clone(),
                        }
                    );
                }
                ScriptedReply::TransportErr(msg) => {
                    prop_assert!(matches!(
                        outcome,
                        SinkOutcome::Unreachable { error } if error.contains(msg)
                    ), "expected Unreachable outcome containing transport error message");
                }
            }
        }

        prop_assert_eq!(report.succeeded(), expected_succeeded);
        prop_assert_eq!(report.contested(), expected_contested);
    }

    #[test]
    fn fetch_picks_highest_valid_seq_across_relay_orderings(
        world_seed in 1u8..=100u8,
        step1 in 1u64..=10_000u64,
        step2 in 1u64..=10_000u64,
        rotation in 0usize..10usize,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .map_err(|e| TestCaseError::fail(format!("runtime build failed: {e}")))?;

        let (key, ann) = sample_world(world_seed);
        let world_key = key.verifying_key().to_bytes();
        let mut publisher = Publisher::new(key, 3_600)
            .map_err(|e| TestCaseError::fail(format!("publisher new failed: {e}")))?;

        let ts1 = NOW_US;
        let ts2 = ts1.saturating_add(step1);
        let ts3 = ts2.saturating_add(step2);

        let item1 = publisher
            .publish(&ann, ts1)
            .map_err(|e| TestCaseError::fail(format!("publish 1 failed: {e}")))?;
        let item2 = publisher
            .publish(&ann, ts2)
            .map_err(|e| TestCaseError::fail(format!("publish 2 failed: {e}")))?;
        let item3 = publisher
            .publish(&ann, ts3)
            .map_err(|e| TestCaseError::fail(format!("publish 3 failed: {e}")))?;

        let mut altered = item3.to_relay_payload();
        if let Some(last) = altered.last_mut() {
            *last ^= 0x01;
        }

        let mut bases = vec![
            "https://r1.example/pkarr".to_owned(),
            "https://r2.example/pkarr".to_owned(),
            "https://r3.example/pkarr".to_owned(),
            "https://r4.example/pkarr".to_owned(),
            "https://r5.example/pkarr".to_owned(),
        ];
        let shift = rotation % bases.len();
        bases.rotate_left(shift);

        let mut by_base = HashMap::new();
        by_base.insert(
            "https://r1.example/pkarr".to_owned(),
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: item1.to_relay_payload(),
            }),
        );
        by_base.insert(
            "https://r2.example/pkarr".to_owned(),
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: item3.to_relay_payload(),
            }),
        );
        by_base.insert(
            "https://r3.example/pkarr".to_owned(),
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: altered,
            }),
        );
        by_base.insert(
            "https://r4.example/pkarr".to_owned(),
            Ok(HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: item2.to_relay_payload(),
            }),
        );
        by_base.insert(
            "https://r5.example/pkarr".to_owned(),
            Err("connection refused".to_owned()),
        );

        let sinks = RelaySinks::new(bases)
            .map_err(|e| TestCaseError::fail(format!("sinks new failed: {e}")))?;
        let mut http = PayloadHttp { by_base };
        let fetched = rt
            .block_on(sinks.fetch(&mut http, &world_key, NOW.saturating_add(60)))
            .map_err(|e| TestCaseError::fail(format!("fetch failed: {e}")))?;

        prop_assert_eq!(fetched.announcement.seq, ts3);
    }
}

#[test]
fn developing_today_relay_constant_is_valid() -> Result<()> {
    let sinks = RelaySinks::new([DEVELOPING_TODAY_RELAY])?;
    ensure!(sinks.bases() == [DEVELOPING_TODAY_RELAY]);
    Ok(())
}

#[tokio::test]
async fn empty_sinks_publish_and_fetch_boundaries() -> Result<()> {
    let (key, ann) = sample_world(17);
    let world_key = key.verifying_key().to_bytes();
    let mut publisher = Publisher::new(key, 3_600)?;
    let item = publisher.publish(&ann, NOW_US)?;

    let sinks = RelaySinks::new(Vec::<String>::new())?;
    let mut http = PayloadHttp {
        by_base: HashMap::new(),
    };

    let report = sinks.publish(&mut http, &world_key, &item).await;
    ensure!(report.outcomes.is_empty());
    ensure!(!report.succeeded());
    ensure!(!report.contested());

    let Err(err) = sinks.fetch(&mut http, &world_key, NOW).await else {
        bail!("expected empty sinks fetch to error");
    };
    ensure!(
        err.to_string().contains("no pkarr relay is configured"),
        "unexpected error: {err:#}"
    );
    Ok(())
}

#[tokio::test]
async fn fetch_payloads_preserves_order_and_requires_http_200() -> Result<()> {
    let sinks = RelaySinks::new([
        "https://ok.example/pkarr",
        "https://created.example/pkarr",
        "https://down.example/pkarr",
    ])?;
    let mut by_base = HashMap::new();
    by_base.insert(
        "https://ok.example/pkarr".to_owned(),
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: b"raw-bytes".to_vec(),
        }),
    );
    by_base.insert(
        "https://created.example/pkarr".to_owned(),
        Ok(HttpResponse {
            status: 201,
            headers: Vec::new(),
            body: b"non-200".to_vec(),
        }),
    );
    by_base.insert(
        "https://down.example/pkarr".to_owned(),
        Err("timeout".to_owned()),
    );

    let mut http = PayloadHttp { by_base };
    let world_key = SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes();
    let payloads = sinks.fetch_payloads(&mut http, &world_key).await;
    ensure!(payloads.len() == 3);
    ensure!(payloads[0].0 == "https://ok.example/pkarr");
    ensure!(payloads[0].1.as_ref().is_ok_and(|b| b == b"raw-bytes"));
    ensure!(payloads[1].0 == "https://created.example/pkarr");
    ensure!(payloads[1].1.is_err());
    ensure!(payloads[2].0 == "https://down.example/pkarr");
    ensure!(payloads[2].1.is_err());
    Ok(())
}
