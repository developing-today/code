//! Property-based tests for `id_sync::bridge_http::BridgeHttpClient::pull` and
//! `pull_window`: batch decoding, `x-bridge-heads-at-end` hints, `x-bridge-more` and
//! `x-bridge-next-from` pagination, `x-bridge-heads-omitted` fallback to `/v1/bridge/heads`,
//! missing-header rejection, and `BridgeLimits` response enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;

use ed25519_dalek::SigningKey;
use id_sync::bridge::{BridgeLimits, Head, encode_batch};
use id_sync::bridge_http::{BridgeHttp, BridgeHttpClient, HttpRequest, HttpResponse, PullPosition};
use proptest::prelude::*;

struct MockHttp {
    responses: VecDeque<HttpResponse>,
    recorded: Vec<HttpRequest>,
}

impl MockHttp {
    fn new(responses: Vec<HttpResponse>) -> Self {
        Self {
            responses: responses.into(),
            recorded: Vec::new(),
        }
    }
}

impl BridgeHttp for MockHttp {
    async fn request(&mut self, request: HttpRequest) -> anyhow::Result<HttpResponse> {
        self.recorded.push(request);
        self.responses
            .pop_front()
            .ok_or_else(|| anyhow::anyhow!("mock http queue exhausted"))
    }
}

fn json_ok(body: serde_json::Value, headers: Vec<(String, String)>) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers,
        body: serde_json::to_vec(&body).expect("serialize mock json"),
    }
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(any::<u8>(), 32).prop_map(|bytes| {
        let mut s = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(&mut s, "{b:02x}");
        }
        s
    })
}

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("build current-thread runtime")
        .block_on(fut)
}

proptest! {
    #[test]
    fn pull_window_round_trips_events_heads_and_window_metadata(
        seed in any::<[u8; 32]>(),
        nonce in hex64_strategy(),
        events in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..=32), 0..=4),
        more in any::<bool>(),
        next_seq in 0u64..10_000,
        max_events in prop::option::of(1u32..=64u32),
        next_from in prop::option::of("[a-f0-9]{8}"),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let client = BridgeHttpClient::new("bind-pull", key, "https://bridge.example");
        let head = Head {
            author: "22".repeat(32),
            next_seq,
            head: Some("33".repeat(32)),
        };
        let pos = PullPosition::from(&head);

        let mut resp_headers = vec![(
            "x-bridge-heads".to_owned(),
            serde_json::to_string(&vec![head.clone()]).expect("serialize heads header"),
        )];
        if more {
            resp_headers.push(("x-bridge-more".to_owned(), "1".to_owned()));
        }
        if let Some(ref nf) = next_from {
            resp_headers.push(("x-bridge-next-from".to_owned(), nf.clone()));
        }

        let mut http = MockHttp::new(vec![
            json_ok(
                serde_json::json!({ "nonce": nonce, "expires_at": "2026-12-31T06:00:00Z" }),
                Vec::new(),
            ),
            HttpResponse {
                status: 200,
                headers: resp_headers,
                body: encode_batch(&events),
            },
        ]);

        let pulled = block_on(client.pull_window(
            &mut http,
            &[pos],
            max_events,
            Some("00"),
            Some("ff"),
        ))
        .expect("pull_window succeeds");

        prop_assert_eq!(pulled.events, events);
        prop_assert_eq!(pulled.more, more);
        prop_assert_eq!(pulled.heads, vec![head]);
        prop_assert_eq!(pulled.next_from, next_from);

        // Verify pull leg sent x-bridge-heads-at-end: 1 and window JSON body.
        prop_assert_eq!(http.recorded.len(), 2);
        prop_assert_eq!(
            http.recorded[1].url.as_str(),
            "https://bridge.example/v1/bridge/pull"
        );
        prop_assert!(http.recorded[1]
            .headers
            .iter()
            .any(|(k, v)| k == "x-bridge-heads-at-end" && v == "1"));
        let sent_body: serde_json::Value =
            serde_json::from_slice(&http.recorded[1].body).expect("parse pull body");
        prop_assert_eq!(sent_body["from"].as_str(), Some("00"));
        prop_assert_eq!(sent_body["until"].as_str(), Some("ff"));
    }

    #[test]
    fn pull_omitted_heads_skips_heads_when_more_and_fetches_on_last_page(
        seed in any::<[u8; 32]>(),
        nonce1 in hex64_strategy(),
        handed_nonce in hex64_strategy(),
        event in prop::collection::vec(any::<u8>(), 1..=24),
        next_seq in 0u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let client = BridgeHttpClient::new("bind-omitted", key, "https://bridge.example");
        let head = Head {
            author: "44".repeat(32),
            next_seq,
            head: None,
        };

        // Page 1: more=1 + x-bridge-heads-omitted=1 -> returns empty heads, no /v1/bridge/heads call.
        let mut http_more = MockHttp::new(vec![
            json_ok(
                serde_json::json!({ "nonce": nonce1.clone(), "expires_at": "2026-12-31T06:00:00Z" }),
                Vec::new(),
            ),
            HttpResponse {
                status: 200,
                headers: vec![
                    ("x-bridge-more".to_owned(), "1".to_owned()),
                    ("x-bridge-heads-omitted".to_owned(), "1".to_owned()),
                ],
                body: encode_batch(&[event.clone()]),
            },
        ]);
        let page1 = block_on(client.pull(&mut http_more, &[], None)).expect("page 1 succeeds");
        prop_assert!(page1.more);
        prop_assert!(page1.heads.is_empty());
        prop_assert_eq!(page1.events, vec![event.clone()]);
        prop_assert_eq!(http_more.recorded.len(), 2);

        // Last page: more=0 + x-bridge-heads-omitted=1 + x-id-next-nonce -> falls back to /v1/bridge/heads
        // reusing the handed nonce (3 total HTTP requests: challenge, pull, heads).
        let mut http_last = MockHttp::new(vec![
            json_ok(
                serde_json::json!({ "nonce": nonce1, "expires_at": "2026-12-31T06:00:00Z" }),
                Vec::new(),
            ),
            HttpResponse {
                status: 200,
                headers: vec![
                    ("x-bridge-heads-omitted".to_owned(), "1".to_owned()),
                    ("x-id-next-nonce".to_owned(), handed_nonce),
                ],
                body: encode_batch(&[event]),
            },
            json_ok(serde_json::json!({ "heads": [&head] }), Vec::new()),
        ]);
        let last = block_on(client.pull(&mut http_last, &[], None)).expect("last page succeeds");
        prop_assert!(!last.more);
        prop_assert_eq!(last.heads, vec![head]);
        prop_assert_eq!(http_last.recorded.len(), 3);
        prop_assert_eq!(
            http_last.recorded[2].url.as_str(),
            "https://bridge.example/v1/bridge/heads"
        );
    }

    #[test]
    fn pull_rejects_missing_heads_header_and_over_limit_batch(
        seed in any::<[u8; 32]>(),
        nonce in hex64_strategy(),
        payload in prop::collection::vec(any::<u8>(), 8..=32),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let client = BridgeHttpClient::new("bind-err", key, "https://bridge.example");

        // Missing both x-bridge-heads and x-bridge-heads-omitted -> Err.
        let mut http_missing = MockHttp::new(vec![
            json_ok(
                serde_json::json!({ "nonce": nonce.clone(), "expires_at": "2026-12-31T06:00:00Z" }),
                Vec::new(),
            ),
            HttpResponse {
                status: 200,
                headers: Vec::new(),
                body: encode_batch(&[]),
            },
        ]);
        prop_assert!(block_on(client.pull(&mut http_missing, &[], None)).is_err());

        // Encoded response exceeding tight max_event_bytes -> Err from decode_batch.
        let tight = BridgeHttpClient::new(
            "bind-tight",
            SigningKey::from_bytes(&seed),
            "https://bridge.example",
        )
        .with_limits(BridgeLimits {
            max_event_bytes: 4,
            max_batch_events: 8,
            max_batch_bytes: 1024,
            max_want_ids: 16,
        });
        let mut http_over = MockHttp::new(vec![
            json_ok(
                serde_json::json!({ "nonce": nonce, "expires_at": "2026-12-31T06:00:00Z" }),
                Vec::new(),
            ),
            HttpResponse {
                status: 200,
                headers: vec![("x-bridge-heads".to_owned(), "[]".to_owned())],
                body: encode_batch(&[payload]),
            },
        ]);
        prop_assert!(block_on(tight.pull(&mut http_over, &[], None)).is_err());
    }
}
