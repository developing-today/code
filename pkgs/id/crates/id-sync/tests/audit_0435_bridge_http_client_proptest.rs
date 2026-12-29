//! Property-based audit suite for `id_sync::bridge_http::BridgeHttpClient`
//! transport and log legs (#4406, #25105).
//!
//! Uses a deterministic in-memory `BridgeHttp` transport to audit `base_url`
//! normalization, `challenge` / `log_head` JSON decoding and HTTP refusal
//! mapping, `create_log_group` / `poll_log` / `commit_log` identifier guards,
//! `poll_log` `max` clamping and base64 entry decoding, and all `LogPoll` /
//! `LogCommit` wire variants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;

use anyhow::{Result, bail};
use base64::Engine as _;
use ed25519_dalek::SigningKey;
use id_sync::bridge_http::{
    BridgeHttp, BridgeHttpClient, BridgeHttpError, HttpRequest, HttpResponse, LogCommit, LogEntry,
    LogHead, LogPoll, MAX_LOG_POLL,
};
use proptest::prelude::*;

#[derive(Debug, Default)]
struct MockHttp {
    responses: VecDeque<Result<HttpResponse>>,
    requests: Vec<HttpRequest>,
}

impl MockHttp {
    fn with_response(resp: HttpResponse) -> Self {
        let mut responses = VecDeque::new();
        responses.push_back(Ok(resp));
        Self {
            responses,
            requests: Vec::new(),
        }
    }

    fn json_ok(status: u16, body: &serde_json::Value) -> Self {
        Self::with_response(HttpResponse {
            status,
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: serde_json::to_vec(body).unwrap(),
        })
    }
}

impl BridgeHttp for MockHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        self.requests.push(request);
        match self.responses.pop_front() {
            Some(resp) => resp,
            None => bail!("unexpected HTTP request in MockHttp"),
        }
    }
}

fn make_client(base_url: &str) -> BridgeHttpClient {
    let key = SigningKey::from_bytes(&[7_u8; 32]);
    BridgeHttpClient::new("binding-test", key, base_url)
}

fn run_async<F: std::future::Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(fut)
}

proptest! {
    #[test]
    fn challenge_and_log_head_normalize_trailing_slashes_and_decode_fields(
        slashes in 0_usize..=4_usize,
        nonce in "[0-9a-f]{8,32}",
        expires_at in "[0-9T:Z-]{8,24}",
        head in any::<u64>(),
        ready in any::<bool>(),
    ) {
        let base = format!("https://bridge.example{}", "/".repeat(slashes));
        let client = make_client(&base);

        let mut http = MockHttp::json_ok(
            200,
            &serde_json::json!({ "nonce": nonce, "expires_at": expires_at }),
        );
        let challenge = run_async(client.challenge(&mut http)).unwrap();
        prop_assert_eq!(challenge.nonce, nonce);
        prop_assert_eq!(challenge.expires_at, expires_at);
        prop_assert_eq!(http.requests.len(), 1);
        prop_assert_eq!(http.requests[0].method.as_str(), "GET");
        prop_assert_eq!(
            http.requests[0].url.as_str(),
            "https://bridge.example/v1/bridge/challenge"
        );

        let mut http_head = MockHttp::json_ok(
            200,
            &serde_json::json!({ "head": head, "ready": ready }),
        );
        let log_head: LogHead = run_async(client.log_head(&mut http_head)).unwrap();
        prop_assert_eq!(log_head.head, head);
        prop_assert_eq!(log_head.ready, ready);
        prop_assert_eq!(
            http_head.requests[0].url.as_str(),
            "https://bridge.example/v1/log"
        );
    }

    #[test]
    fn non_2xx_error_responses_surface_bridge_http_error_refused(
        status in 400_u16..=599_u16,
        code in "[a-z0-9_]{1,24}",
        message in "[ -~]{1,40}",
    ) {
        let client = make_client("https://bridge.example");
        let mut http = MockHttp::json_ok(
            status,
            &serde_json::json!({ "error": code, "message": message }),
        );
        let err = run_async(client.log_head(&mut http)).unwrap_err();
        let refused = err.downcast_ref::<BridgeHttpError>().unwrap();
        match refused {
            BridgeHttpError::Refused {
                status: s,
                code: c,
                message: m,
            } => {
                prop_assert_eq!(*s, status);
                prop_assert_eq!(c, &code);
                prop_assert_eq!(m, &message);
            }
        }
    }

    #[test]
    fn create_log_group_rejects_invalid_names_before_hitting_transport(
        bad_prefix in prop_oneof![Just("A"), Just("-"), Just("_"), Just("."), Just(":")],
        suffix in "[a-z0-9_-]{0,12}",
        from in any::<u64>(),
    ) {
        let client = make_client("https://bridge.example");
        let bad_group = format!("{bad_prefix}{suffix}");
        let mut http = MockHttp::default();
        prop_assert!(run_async(client.create_log_group(&mut http, &bad_group, from)).is_err());
        prop_assert!(http.requests.is_empty());

        // Empty and >64-char group names are also rejected before transport.
        prop_assert!(run_async(client.create_log_group(&mut http, "", from)).is_err());
        let too_long = "a".repeat(65);
        prop_assert!(run_async(client.create_log_group(&mut http, &too_long, from)).is_err());
        prop_assert!(http.requests.is_empty());
    }

    #[test]
    fn poll_log_clamps_max_decodes_base64_entries_and_preserves_none_bytes(
        group in "[a-z0-9][a-z0-9:._-]{0,16}",
        member in "[a-zA-Z0-9][a-zA-Z0-9:._-]{0,16}",
        requested_max in 0_usize..=512_usize,
        lease_ms in 1_u64..=120_000_u64,
        offset in any::<u64>(),
        seq in any::<u64>(),
        payload in prop::option::of(prop::collection::vec(any::<u8>(), 0..64)),
    ) {
        let client = make_client("https://bridge.example");
        let encoded_bytes = payload
            .as_ref()
            .map(|b| base64::engine::general_purpose::STANDARD.encode(b));

        let mut http = MockHttp::json_ok(
            200,
            &serde_json::json!({
                "status": "leased",
                "lease_id": "lease-1",
                "from": offset,
                "to": offset,
                "until": 999_999_u64,
                "entries": [{
                    "offset": offset,
                    "kind": if payload.is_some() { "event" } else { "fork" },
                    "author": "aa",
                    "seq": seq,
                    "bytes": encoded_bytes,
                }]
            }),
        );

        let poll = run_async(client.poll_log(&mut http, &group, &member, requested_max, lease_ms))
            .unwrap();
        let req_json: serde_json::Value = serde_json::from_slice(&http.requests[0].body).unwrap();
        prop_assert_eq!(
            req_json["max"].as_u64(),
            Some(requested_max.clamp(1, MAX_LOG_POLL) as u64)
        );
        prop_assert_eq!(req_json["member"].as_str(), Some(member.as_str()));
        prop_assert_eq!(req_json["lease_ms"].as_u64(), Some(lease_ms));

        prop_assert_eq!(
            poll,
            LogPoll::Leased {
                lease_id: "lease-1".to_owned(),
                from: offset,
                to: offset,
                until: 999_999,
                entries: vec![LogEntry {
                    offset,
                    kind: if payload.is_some() {
                        "event".to_owned()
                    } else {
                        "fork".to_owned()
                    },
                    author: "aa".to_owned(),
                    seq,
                    bytes: payload,
                }],
            }
        );
    }

    #[test]
    fn commit_log_maps_all_status_variants_cleanly(
        group in "[a-z0-9][a-z0-9:._-]{0,16}",
        member in "[a-zA-Z0-9][a-zA-Z0-9:._-]{0,16}",
        to in any::<u64>(),
        from in any::<u64>(),
    ) {
        let client = make_client("https://bridge.example");

        let mut http_ok = MockHttp::json_ok(
            200,
            &serde_json::json!({ "status": "committed", "committed": to }),
        );
        prop_assert_eq!(
            run_async(client.commit_log(&mut http_ok, &group, &member, "lease-1", to)).unwrap(),
            LogCommit::Committed { committed: to }
        );

        let mut http_lost = MockHttp::json_ok(409, &serde_json::json!({ "status": "lease_lost" }));
        prop_assert_eq!(
            run_async(client.commit_log(&mut http_lost, &group, &member, "lease-1", to)).unwrap(),
            LogCommit::LeaseLost
        );

        let mut http_oor = MockHttp::json_ok(
            409,
            &serde_json::json!({ "status": "out_of_range", "from": from, "to": to }),
        );
        prop_assert_eq!(
            run_async(client.commit_log(&mut http_oor, &group, &member, "lease-1", to)).unwrap(),
            LogCommit::OutOfRange { from, to }
        );

        let mut http_unk = MockHttp::json_ok(
            404,
            &serde_json::json!({ "error": "unknown_group", "message": "missing" }),
        );
        prop_assert_eq!(
            run_async(client.commit_log(&mut http_unk, &group, &member, "lease-1", to)).unwrap(),
            LogCommit::UnknownGroup
        );
    }
}

#[test]
fn poll_log_handles_unknown_group_not_ready_caught_up_busy_and_bad_base64() {
    let client = make_client("https://bridge.example");

    let mut http_unk = MockHttp::json_ok(
        404,
        &serde_json::json!({ "error": "unknown_group", "message": "none" }),
    );
    assert_eq!(
        run_async(client.poll_log(&mut http_unk, "grp-1", "mem-1", 4, 30_000)).unwrap(),
        LogPoll::UnknownGroup
    );

    let mut http_nr = MockHttp::json_ok(
        503,
        &serde_json::json!({ "error": "log_not_ready", "message": "indexing" }),
    );
    assert_eq!(
        run_async(client.poll_log(&mut http_nr, "grp-1", "mem-1", 4, 30_000)).unwrap(),
        LogPoll::NotReady
    );

    let mut http_cu = MockHttp::json_ok(
        200,
        &serde_json::json!({ "status": "caught_up", "committed": 12, "head": 12 }),
    );
    assert_eq!(
        run_async(client.poll_log(&mut http_cu, "grp-1", "mem-1", 4, 30_000)).unwrap(),
        LogPoll::CaughtUp {
            committed: 12,
            head: 12,
        }
    );

    let mut http_busy = MockHttp::json_ok(
        409,
        &serde_json::json!({ "status": "busy", "holder": "mem-2", "until": 55_000 }),
    );
    assert_eq!(
        run_async(client.poll_log(&mut http_busy, "grp-1", "mem-1", 4, 30_000)).unwrap(),
        LogPoll::Busy {
            holder: "mem-2".to_owned(),
            until: 55_000,
        }
    );

    let mut http_bad_b64 = MockHttp::json_ok(
        200,
        &serde_json::json!({
            "status": "leased",
            "lease_id": "lease-1",
            "from": 1,
            "to": 1,
            "until": 100,
            "entries": [{
                "offset": 1,
                "kind": "event",
                "author": "aa",
                "seq": 0,
                "bytes": "!!!not-valid-base64!!!"
            }]
        }),
    );
    assert!(run_async(client.poll_log(&mut http_bad_b64, "grp-1", "mem-1", 4, 30_000)).is_err());
}
