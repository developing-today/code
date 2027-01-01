//! Property-based tests for `id_sync::bridge_http::BridgeHttpClient` log routes:
//! `log_head`, `create_log_group`, `poll_log`, and `commit_log` — covering group/member
//! identifier validation, `max` clamping, base64 entry decoding, and status/error mapping.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::VecDeque;

use base64::Engine as _;
use ed25519_dalek::SigningKey;
use id_sync::bridge_http::{
    BridgeHttp, BridgeHttpClient, HttpRequest, HttpResponse, LogCommit, LogEntry, LogGroup,
    LogHead, LogPoll, MAX_LOG_POLL,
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

fn json_resp(status: u16, body: serde_json::Value) -> HttpResponse {
    HttpResponse {
        status,
        headers: Vec::new(),
        body: serde_json::to_vec(&body).expect("serialize mock json"),
    }
}

fn group_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9:._-]{0,23}"
}

fn member_id_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9:._-]{0,23}"
}

fn block_on<F: std::future::Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("build current-thread runtime")
        .block_on(fut)
}

proptest! {
    #[test]
    fn log_head_and_create_log_group_parse_and_validate(
        seed in any::<[u8; 32]>(),
        head in 0u64..1_000_000,
        ready in any::<bool>(),
        group in group_name_strategy(),
        from in 0u64..1000,
        created in any::<bool>(),
    ) {
        let client = BridgeHttpClient::new(
            "bind-log",
            SigningKey::from_bytes(&seed),
            "https://bridge.example",
        );

        let mut http = MockHttp::new(vec![json_resp(
            200,
            serde_json::json!({ "head": head, "ready": ready }),
        )]);
        let got_head = block_on(client.log_head(&mut http)).expect("log_head ok");
        prop_assert_eq!(got_head, LogHead { head, ready });
        prop_assert_eq!(http.recorded[0].method.as_str(), "GET");
        prop_assert_eq!(http.recorded[0].url.as_str(), "https://bridge.example/v1/log");

        // Invalid group names fail locally without issuing any HTTP request.
        for bad in ["", "UPPER", "-leading-dash", "has space", &"a".repeat(65)] {
            let mut empty_http = MockHttp::new(Vec::new());
            prop_assert!(block_on(client.create_log_group(&mut empty_http, bad, 0)).is_err());
            prop_assert!(empty_http.recorded.is_empty());
        }

        // Valid create_log_group maps 201 -> created=true, 200 -> created=false.
        let status = if created { 201 } else { 200 };
        let expected_group = LogGroup {
            group: group.clone(),
            committed: from,
            head: from + 5,
            lag: 5,
            lease_holder: None,
            lease_until: None,
        };
        let mut group_http = MockHttp::new(vec![json_resp(
            status,
            serde_json::json!({
                "group": {
                    "group": expected_group.group,
                    "committed": expected_group.committed,
                    "head": expected_group.head,
                    "lag": expected_group.lag,
                    "lease_holder": null,
                    "lease_until": null
                }
            }),
        )]);
        let (was_created, got_group) =
            block_on(client.create_log_group(&mut group_http, &group, from))
                .expect("create_log_group ok");
        prop_assert_eq!(was_created, created);
        prop_assert_eq!(got_group, Some(expected_group));
        prop_assert_eq!(group_http.recorded[0].method.as_str(), "PUT");
        prop_assert_eq!(
            group_http.recorded[0].url.as_str(),
            format!("https://bridge.example/v1/log/groups/{group}")
        );
    }

    #[test]
    fn poll_log_clamps_max_decodes_base64_and_maps_all_variants(
        seed in any::<[u8; 32]>(),
        group in group_name_strategy(),
        member in member_id_strategy(),
        requested_max in 0usize..256usize,
        raw_bytes in prop::collection::vec(any::<u8>(), 0..=48),
        offset in 1u64..10_000,
    ) {
        let client = BridgeHttpClient::new(
            "bind-poll",
            SigningKey::from_bytes(&seed),
            "https://bridge.example",
        );

        // Invalid member fails locally with zero HTTP requests.
        let mut bad_http = MockHttp::new(Vec::new());
        prop_assert!(
            block_on(client.poll_log(&mut bad_http, &group, "-bad", 1, 1000)).is_err()
        );
        prop_assert!(bad_http.recorded.is_empty());

        let encoded = base64::engine::general_purpose::STANDARD.encode(&raw_bytes);
        let mut http = MockHttp::new(vec![
            json_resp(
                200,
                serde_json::json!({
                    "status": "leased",
                    "lease_id": "lease-1",
                    "from": offset,
                    "to": offset + 1,
                    "until": 99_000u64,
                    "entries": [
                        {
                            "offset": offset,
                            "kind": "event",
                            "author": "aa",
                            "seq": 1u64,
                            "bytes": encoded
                        },
                        {
                            "offset": offset + 1,
                            "kind": "fork",
                            "author": "bb",
                            "seq": 2u64
                        }
                    ]
                }),
            ),
            json_resp(
                200,
                serde_json::json!({
                    "status": "caught_up",
                    "committed": offset + 1,
                    "head": offset + 1
                }),
            ),
            json_resp(
                409,
                serde_json::json!({
                    "status": "busy",
                    "holder": "peer-2",
                    "until": 123_456u64
                }),
            ),
            json_resp(
                404,
                serde_json::json!({ "error": "unknown_group", "message": "missing" }),
            ),
            json_resp(
                503,
                serde_json::json!({ "error": "log_not_ready", "message": "numbering" }),
            ),
            json_resp(
                200,
                serde_json::json!({
                    "status": "leased",
                    "lease_id": "lease-bad",
                    "from": 1u64,
                    "to": 1u64,
                    "until": 99_000u64,
                    "entries": [{
                        "offset": 1u64,
                        "kind": "event",
                        "author": "cc",
                        "seq": 0u64,
                        "bytes": "!!!not-base64!!!"
                    }]
                }),
            ),
        ]);

        let leased = block_on(client.poll_log(&mut http, &group, &member, requested_max, 30_000))
            .expect("leased poll ok");
        prop_assert_eq!(
            leased,
            LogPoll::Leased {
                lease_id: "lease-1".to_owned(),
                from: offset,
                to: offset + 1,
                until: 99_000,
                entries: vec![
                    LogEntry {
                        offset,
                        kind: "event".to_owned(),
                        author: "aa".to_owned(),
                        seq: 1,
                        bytes: Some(raw_bytes),
                    },
                    LogEntry {
                        offset: offset + 1,
                        kind: "fork".to_owned(),
                        author: "bb".to_owned(),
                        seq: 2,
                        bytes: None,
                    },
                ],
            }
        );

        // Verify requested_max was clamped into 1..=MAX_LOG_POLL.
        let sent: serde_json::Value =
            serde_json::from_slice(&http.recorded[0].body).expect("parse poll request");
        prop_assert_eq!(
            sent["max"].as_u64(),
            Some(requested_max.clamp(1, MAX_LOG_POLL) as u64)
        );

        let caught_up =
            block_on(client.poll_log(&mut http, &group, &member, 4, 30_000)).expect("caught_up ok");
        prop_assert_eq!(
            caught_up,
            LogPoll::CaughtUp {
                committed: offset + 1,
                head: offset + 1,
            }
        );

        let busy =
            block_on(client.poll_log(&mut http, &group, &member, 4, 30_000)).expect("busy ok");
        prop_assert_eq!(
            busy,
            LogPoll::Busy {
                holder: "peer-2".to_owned(),
                until: 123_456,
            }
        );

        let unknown =
            block_on(client.poll_log(&mut http, &group, &member, 4, 30_000)).expect("unknown ok");
        prop_assert_eq!(unknown, LogPoll::UnknownGroup);

        let not_ready =
            block_on(client.poll_log(&mut http, &group, &member, 4, 30_000)).expect("not_ready ok");
        prop_assert_eq!(not_ready, LogPoll::NotReady);

        // Malformed base64 entry payload yields Err.
        prop_assert!(block_on(client.poll_log(&mut http, &group, &member, 4, 30_000)).is_err());
    }

    #[test]
    fn commit_log_maps_all_status_variants_and_validates_locally(
        seed in any::<[u8; 32]>(),
        group in group_name_strategy(),
        member in member_id_strategy(),
        from in 1u64..1000,
        span in 1u64..100,
    ) {
        let client = BridgeHttpClient::new(
            "bind-commit",
            SigningKey::from_bytes(&seed),
            "https://bridge.example",
        );

        let mut bad_http = MockHttp::new(Vec::new());
        prop_assert!(
            block_on(client.commit_log(&mut bad_http, "", &member, "l1", from)).is_err()
        );
        prop_assert!(bad_http.recorded.is_empty());

        let to = from + span;
        let mut http = MockHttp::new(vec![
            json_resp(200, serde_json::json!({ "status": "committed", "committed": to })),
            json_resp(409, serde_json::json!({ "status": "lease_lost" })),
            json_resp(
                409,
                serde_json::json!({ "status": "out_of_range", "from": from, "to": to }),
            ),
            json_resp(
                404,
                serde_json::json!({ "error": "unknown_group", "message": "gone" }),
            ),
        ]);

        let c1 = block_on(client.commit_log(&mut http, &group, &member, "l1", to))
            .expect("committed ok");
        prop_assert_eq!(c1, LogCommit::Committed { committed: to });

        let c2 = block_on(client.commit_log(&mut http, &group, &member, "l1", to))
            .expect("lease_lost ok");
        prop_assert_eq!(c2, LogCommit::LeaseLost);

        let c3 = block_on(client.commit_log(&mut http, &group, &member, "l1", to + 1))
            .expect("out_of_range ok");
        prop_assert_eq!(c3, LogCommit::OutOfRange { from, to });

        let c4 = block_on(client.commit_log(&mut http, &group, &member, "l1", to))
            .expect("unknown_group ok");
        prop_assert_eq!(c4, LogCommit::UnknownGroup);
    }
}
