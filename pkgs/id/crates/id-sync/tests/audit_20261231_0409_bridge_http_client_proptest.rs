//! Property-based tests for `id_sync::bridge_http::BridgeHttpClient`:
//! URL normalization, `Debug` key redaction, `challenge`, `heads` nonce handoff and
//! single proof-refusal retry, and `push` / `push_for_batch` local `BridgeLimits` bounds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;

use ed25519_dalek::SigningKey;
use id_sync::bridge::{BridgeLimits, Head, encode_batch};
use id_sync::bridge_http::{
    BridgeHttp, BridgeHttpClient, BridgeHttpError, HttpRequest, HttpResponse, PushOutcome,
};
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

fn json_err(status: u16, code: &str, message: &str) -> HttpResponse {
    HttpResponse {
        status,
        headers: Vec::new(),
        body: serde_json::to_vec(&serde_json::json!({
            "error": code,
            "message": message,
        }))
        .expect("serialize mock error"),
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
    fn client_debug_redacts_key_and_strips_trailing_slashes(
        seed in any::<[u8; 32]>(),
        binding_id in "[a-z0-9-]{1,16}",
        slashes in 0usize..=4,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let base_url = format!("https://bridge.example{}", "/".repeat(slashes));
        let client = BridgeHttpClient::new(binding_id.clone(), key, base_url);

        let dbg = format!("{client:?}");
        prop_assert!(dbg.contains(&binding_id));
        prop_assert!(dbg.contains("https://bridge.example"));
        prop_assert!(!dbg.contains("key:"));

        let mut http = MockHttp::new(vec![json_ok(
            serde_json::json!({
                "nonce": "aa".repeat(32),
                "expires_at": "2026-12-31T05:00:00Z",
            }),
            Vec::new(),
        )]);
        let challenge = block_on(client.challenge(&mut http)).expect("challenge succeeds");
        prop_assert_eq!(challenge.nonce, "aa".repeat(32));
        prop_assert_eq!(http.recorded.len(), 1);
        prop_assert_eq!(http.recorded[0].method.as_str(), "GET");
        prop_assert_eq!(
            http.recorded[0].url.as_str(),
            "https://bridge.example/v1/bridge/challenge"
        );
    }

    #[test]
    fn heads_reuses_handed_nonce_and_retries_once_on_stale_proof_refusal(
        seed in any::<[u8; 32]>(),
        nonce1 in hex64_strategy(),
        handed_nonce in hex64_strategy(),
        nonce2 in hex64_strategy(),
        next_seq in 0u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let client = BridgeHttpClient::new("bind-1", key, "https://bridge.example");
        let head = Head {
            author: "11".repeat(32),
            next_seq,
            head: None,
        };

        // Leg 1: challenge + heads (returns x-id-next-nonce).
        // Leg 2: skips challenge, reuses handed_nonce, gets 403 bridge_proof_invalid,
        //        fetches fresh challenge (nonce2) and retries once to succeed.
        let mut http = MockHttp::new(vec![
            json_ok(
                serde_json::json!({ "nonce": nonce1, "expires_at": "2026-12-31T05:00:00Z" }),
                Vec::new(),
            ),
            json_ok(
                serde_json::json!({ "heads": [&head] }),
                vec![("x-id-next-nonce".to_owned(), handed_nonce.clone())],
            ),
            json_err(403, "bridge_proof_invalid", "stale nonce"),
            json_ok(
                serde_json::json!({ "nonce": nonce2, "expires_at": "2026-12-31T05:01:00Z" }),
                Vec::new(),
            ),
            json_ok(serde_json::json!({ "heads": [&head] }), Vec::new()),
        ]);

        let h1 = block_on(client.heads(&mut http)).expect("first heads succeeds");
        prop_assert_eq!(h1, vec![head.clone()]);
        prop_assert_eq!(http.recorded.len(), 2);

        let h2 = block_on(client.heads(&mut http)).expect("retried heads succeeds");
        prop_assert_eq!(h2, vec![head]);
        prop_assert_eq!(http.recorded.len(), 5);

        // Request 2 (0-indexed) attempted the handed nonce without an intervening challenge.
        let reused_hdr = http.recorded[2]
            .headers
            .iter()
            .find(|(k, _)| k == "x-id-nonce")
            .map(|(_, v)| v.as_str());
        prop_assert_eq!(reused_hdr, Some(handed_nonce.as_str()));

        // Request 3 was the fallback challenge, and request 4 used nonce2.
        prop_assert_eq!(
            http.recorded[3].url.as_str(),
            "https://bridge.example/v1/bridge/challenge"
        );
        let retry_hdr = http.recorded[4]
            .headers
            .iter()
            .find(|(k, _)| k == "x-id-nonce")
            .map(|(_, v)| v.as_str());
        prop_assert_eq!(retry_hdr, Some(nonce2.as_str()));
    }

    #[test]
    fn push_enforces_local_bridge_limits_before_sending_http(
        seed in any::<[u8; 32]>(),
        max_events in 1usize..=4,
        max_event_bytes in 4usize..=32,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let limits = BridgeLimits {
            max_event_bytes,
            max_batch_events: max_events,
            max_batch_bytes: 256,
            max_want_ids: 16,
        };
        let client = BridgeHttpClient::new("bind-limits", key, "https://bridge.example")
            .with_limits(limits);

        // Too many events -> local error, zero HTTP calls.
        let over_count: Vec<Vec<u8>> = (0..=max_events).map(|_| vec![1u8; 2]).collect();
        let mut http = MockHttp::new(Vec::new());
        prop_assert!(block_on(client.push(&mut http, &over_count)).is_err());
        prop_assert!(http.recorded.is_empty());

        // Single event over max_event_bytes -> local error, zero HTTP calls.
        let over_event = vec![vec![2u8; max_event_bytes + 1]];
        let mut http2 = MockHttp::new(Vec::new());
        prop_assert!(block_on(client.push(&mut http2, &over_event)).is_err());
        prop_assert!(http2.recorded.is_empty());

        // Encoded batch over max_batch_bytes -> local error, zero HTTP calls.
        let tight_limits = BridgeLimits {
            max_event_bytes: 64,
            max_batch_events: 8,
            max_batch_bytes: 2,
            max_want_ids: 16,
        };
        let tight_client =
            BridgeHttpClient::new("bind-tight", SigningKey::from_bytes(&seed), "https://bridge.example")
                .with_limits(tight_limits);
        let small_batch = vec![vec![3u8; 4]];
        prop_assert!(encode_batch(&small_batch).len() > 2);
        let mut http3 = MockHttp::new(Vec::new());
        prop_assert!(block_on(tight_client.push(&mut http3, &small_batch)).is_err());
        prop_assert!(http3.recorded.is_empty());
    }

    #[test]
    fn push_for_batch_sets_heads_hint_and_parses_outcomes_and_refusals(
        seed in any::<[u8; 32]>(),
        nonce in hex64_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..=24),
        status in 400u16..=599u16,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let client = BridgeHttpClient::new("bind-push", key, "https://bridge.example");
        let events = vec![payload];

        // push_for_batch attaches x-bridge-heads-for: batch and parses PushOutcome.
        let mut http = MockHttp::new(vec![
            json_ok(
                serde_json::json!({ "nonce": nonce, "expires_at": "2026-12-31T05:00:00Z" }),
                Vec::new(),
            ),
            json_ok(
                serde_json::json!({
                    "outcomes": [
                        { "kind": "accepted", "id": "ev-1", "released": ["ev-2"] },
                        { "kind": "duplicate", "id": "ev-3" },
                        { "kind": "waiting", "id": "ev-4" }
                    ],
                    "heads": []
                }),
                Vec::new(),
            ),
        ]);

        let result = block_on(client.push_for_batch(&mut http, &events)).expect("push_for_batch ok");
        prop_assert_eq!(result.outcomes.len(), 3);
        let expected_outcome = PushOutcome::Accepted {
            id: "ev-1".to_owned(),
            released: vec!["ev-2".to_owned()],
        };
        prop_assert_eq!(&result.outcomes[0], &expected_outcome);
        prop_assert!(http.recorded[1]
            .headers
            .iter()
            .any(|(k, v)| k == "x-bridge-heads-for" && v == "batch"));

        // HTTP error status maps to BridgeHttpError::Refused with matching status & code.
        let mut err_http = MockHttp::new(vec![json_err(status, "rate_limited", "slow down")]);
        let err = block_on(client.challenge(&mut err_http)).expect_err("non-2xx refused");
        let refused = err
            .downcast_ref::<BridgeHttpError>()
            .expect("downcasts to BridgeHttpError");
        match refused {
            BridgeHttpError::Refused {
                status: got_status,
                code,
                message,
            } => {
                prop_assert_eq!(*got_status, status);
                prop_assert_eq!(code.as_str(), "rate_limited");
                prop_assert_eq!(message.as_str(), "slow down");
            }
        }
    }
}
