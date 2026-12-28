//! Property-based tests for `id_sync::bridge_http` log-offset, consumer-group,
//! `pull_from_offset`, and `pull_hosted` routes (#29679, #3818, #4406).
//!
//! Exercises:
//! - Fail-closed `GROUP_ID` and `MEMBER_ID` validation before transport I/O.
//! - `log_head` and `create_log_group` wire contracts (`201` created vs `200` existing).
//! - `poll_log` `max` clamping (`1..=MAX_LOG_POLL`), base64 event decoding, fork `None`
//!   bytes preservation, and status-variant mapping (`Leased`, `CaughtUp`, `Busy`,
//!   `NotReady`, `UnknownGroup`).
//! - `commit_log` status-variant mapping (`Committed`, `LeaseLost`, `OutOfRange`,
//!   `UnknownGroup`) and HTTP refusal propagation.
//! - `pull_from_offset` fail-closed preconditions (missing admission / non-HTTPS peer),
//!   first-call vs later-call `404 not_found` handling, fallback mapping, fork-only
//!   batch commits, and `LeaseLost` at-least-once redelivery counting.
//! - `pull_hosted` orchestration matrix across `Log`, `UnknownGroup` (`ready` vs not
//!   ready), `Busy`, `NotReady`, and `NoLogRoutes`.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use anyhow::{Result, anyhow};
use base64::Engine as _;
use ed25519_dalek::SigningKey;
use futures_lite::future::block_on;
use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_sync::admission::BridgeBatchAdmission;
use id_sync::bridge::encode_batch;
use id_sync::bridge_http::{
    BridgeHttp, BridgeHttpClient, BridgeHttpError, DEFAULT_LOG_LEASE_MS, HostedPullPath,
    HttpRequest, HttpResponse, LogCommit, LogEntry, LogFallback, LogGroup, LogHead, LogPoll,
    MAX_LOG_POLL, OffsetPull, pull_from_offset, pull_hosted,
};
use id_sync::federation::slices::b02_key_revocation::RevocationRegistry;
use proptest::prelude::*;

const TEST_BINDING: &str = "binding-xmod-012154";
const TEST_BASE: &str = "https://hosted.example";
const TEST_NOW_MS: u64 = 1_700_000_000_000;

#[derive(Debug, Default)]
struct ScriptedHttp {
    responses: VecDeque<Result<HttpResponse>>,
    requests: Vec<HttpRequest>,
}

impl ScriptedHttp {
    fn from_responses(responses: Vec<Result<HttpResponse>>) -> Self {
        Self {
            responses: responses.into(),
            requests: Vec::new(),
        }
    }
}

impl BridgeHttp for ScriptedHttp {
    async fn request(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        self.requests.push(request);
        self.responses
            .pop_front()
            .unwrap_or_else(|| Err(anyhow!("unexpected extra HTTP request")))
    }
}

fn json_resp(status: u16, value: &serde_json::Value) -> Result<HttpResponse> {
    let body = serde_json::to_vec(value)?;
    Ok(HttpResponse {
        status,
        headers: vec![("content-type".to_owned(), "application/json".to_owned())],
        body,
    })
}

fn error_resp(status: u16, code: &str, message: &str) -> Result<HttpResponse> {
    json_resp(
        status,
        &serde_json::json!({ "error": code, "message": message }),
    )
}

fn empty_pull_resp() -> Result<HttpResponse> {
    Ok(HttpResponse {
        status: 200,
        headers: vec![
            ("x-bridge-more".to_owned(), "0".to_owned()),
            ("x-bridge-heads".to_owned(), "[]".to_owned()),
        ],
        body: encode_batch(&[]),
    })
}

fn challenge_resp() -> Result<HttpResponse> {
    json_resp(
        200,
        &serde_json::json!({
            "nonce": "0123456789abcdef0123456789abcdef",
            "expires_at": "2026-12-26T02:00:00Z"
        }),
    )
}

fn client_with_admission(base_url: &str) -> BridgeHttpClient {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let admission = Arc::new(BridgeBatchAdmission::memory(
        TEST_BINDING,
        Arc::new(Mutex::new(RevocationRegistry::new())),
    ));
    BridgeHttpClient::new(TEST_BINDING, key, base_url).with_admission(admission)
}

fn open_temp_store() -> Result<(EventStore, tempfile::TempDir)> {
    let dir = tempfile::tempdir()?;
    let store = EventStore::open(dir.path(), WaitingLimits::default(), TEST_NOW_MS)?;
    Ok((store, dir))
}

fn valid_group_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9:._-]{0,31}"
}

fn valid_member_strategy() -> impl Strategy<Value = String> {
    "[A-Za-z0-9][A-Za-z0-9:._-]{0,48}"
}

fn invalid_group_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("A-upper".to_owned()),
        Just("-leading-dash".to_owned()),
        Just(":leading-colon".to_owned()),
        Just("group/slash".to_owned()),
        Just("group space".to_owned()),
        Just("a".repeat(65)),
    ]
}

fn invalid_member_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("-leading-dash".to_owned()),
        Just(".leading-dot".to_owned()),
        Just("member/slash".to_owned()),
        Just("member space".to_owned()),
        Just("m".repeat(129)),
    ]
}

proptest! {
    #[test]
    fn log_group_and_member_validation_rejects_invalid_names_before_transport(
        bad_group in invalid_group_strategy(),
        bad_member in invalid_member_strategy(),
        good_group in valid_group_strategy(),
        good_member in valid_member_strategy(),
        from in any::<u64>(),
    ) {
        let client = client_with_admission(TEST_BASE);

        let mut http = ScriptedHttp::default();
        let create_res = block_on(client.create_log_group(&mut http, &bad_group, from));
        prop_assert!(create_res.is_err());
        prop_assert!(http.requests.is_empty());

        let mut http = ScriptedHttp::default();
        let poll_bad_group = block_on(client.poll_log(&mut http, &bad_group, &good_member, 8, DEFAULT_LOG_LEASE_MS));
        prop_assert!(poll_bad_group.is_err());
        prop_assert!(http.requests.is_empty());

        let mut http = ScriptedHttp::default();
        let poll_bad_member = block_on(client.poll_log(&mut http, &good_group, &bad_member, 8, DEFAULT_LOG_LEASE_MS));
        prop_assert!(poll_bad_member.is_err());
        prop_assert!(http.requests.is_empty());

        let mut http = ScriptedHttp::default();
        let commit_bad_group = block_on(client.commit_log(&mut http, &bad_group, &good_member, "lease-1", from));
        prop_assert!(commit_bad_group.is_err());
        prop_assert!(http.requests.is_empty());

        let mut http = ScriptedHttp::default();
        let commit_bad_member = block_on(client.commit_log(&mut http, &good_group, &bad_member, "lease-1", from));
        prop_assert!(commit_bad_member.is_err());
        prop_assert!(http.requests.is_empty());
    }

    #[test]
    fn log_head_and_create_log_group_wire_contract(
        group in valid_group_strategy(),
        head in any::<u64>(),
        ready in any::<bool>(),
        from in any::<u64>(),
        created_status in prop_oneof![Just(200u16), Just(201u16)],
        lag in any::<u64>(),
    ) {
        let client = client_with_admission(TEST_BASE);

        let head_body = serde_json::json!({ "head": head, "ready": ready });
        let group_body = serde_json::json!({
            "group": {
                "group": group,
                "committed": from,
                "head": head,
                "lag": lag,
                "lease_holder": serde_json::Value::Null,
                "lease_until": serde_json::Value::Null,
            }
        });
        let Ok(r1) = json_resp(200, &head_body) else {
            return Err(TestCaseError::fail("json_resp failed"));
        };
        let Ok(r2) = json_resp(created_status, &group_body) else {
            return Err(TestCaseError::fail("json_resp failed"));
        };
        let mut http = ScriptedHttp::from_responses(vec![Ok(r1), Ok(r2)]);

        let parsed_head = block_on(client.log_head(&mut http));
        prop_assert!(parsed_head.is_ok());
        if let Ok(lh) = parsed_head {
            prop_assert_eq!(lh, LogHead { head, ready });
        }

        let created = block_on(client.create_log_group(&mut http, &group, from));
        prop_assert!(created.is_ok());
        if let Ok((was_created, maybe_group)) = created {
            prop_assert_eq!(was_created, created_status == 201);
            prop_assert_eq!(
                maybe_group,
                Some(LogGroup {
                    group: group.clone(),
                    committed: from,
                    head,
                    lag,
                    lease_holder: None,
                    lease_until: None,
                })
            );
        }

        prop_assert_eq!(http.requests.len(), 2);
        prop_assert_eq!(http.requests[0].method.as_str(), "GET");
        prop_assert_eq!(http.requests[0].url.as_str(), "https://hosted.example/v1/log");
        prop_assert_eq!(http.requests[1].method.as_str(), "PUT");
        let expected_group_url = format!("https://hosted.example/v1/log/groups/{group}");
        prop_assert_eq!(
            http.requests[1].url.as_str(),
            expected_group_url.as_str()
        );
        let parsed_req: Result<serde_json::Value, _> = serde_json::from_slice(&http.requests[1].body);
        prop_assert!(parsed_req.is_ok());
        if let Ok(val) = parsed_req {
            prop_assert_eq!(val["from"].as_u64(), Some(from));
        }
    }

    #[test]
    fn poll_log_clamps_max_decodes_base64_and_maps_status_variants(
        group in valid_group_strategy(),
        member in valid_member_strategy(),
        requested_max in prop_oneof![Just(0usize), 1usize..=128usize, Just(usize::MAX)],
        lease_ms in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        offset in 1u64..100_000u64,
        seq in any::<u64>(),
        until in any::<u64>(),
    ) {
        let client = client_with_admission(TEST_BASE);
        let encoded = base64::engine::general_purpose::STANDARD.encode(&payload);
        let leased_body = serde_json::json!({
            "status": "leased",
            "lease_id": "lease-abc",
            "from": offset,
            "to": offset.saturating_add(1),
            "until": until,
            "entries": [
                {
                    "offset": offset,
                    "kind": "event",
                    "author": "aa".repeat(32),
                    "seq": seq,
                    "bytes": encoded,
                },
                {
                    "offset": offset.saturating_add(1),
                    "kind": "fork",
                    "author": "bb".repeat(32),
                    "seq": seq,
                    "bytes": serde_json::Value::Null,
                }
            ]
        });

        let responses = vec![
            json_resp(200, &leased_body),
            json_resp(200, &serde_json::json!({ "status": "caught_up", "committed": offset, "head": offset })),
            json_resp(409, &serde_json::json!({ "status": "busy", "holder": "other-member", "until": until })),
            error_resp(503, "log_not_ready", "numbering"),
            error_resp(404, "unknown_group", "missing"),
            json_resp(200, &serde_json::json!({
                "status": "leased",
                "lease_id": "lease-bad",
                "from": offset,
                "to": offset,
                "until": until,
                "entries": [{
                    "offset": offset,
                    "kind": "event",
                    "author": "aa".repeat(32),
                    "seq": 0,
                    "bytes": "!!!not-valid-base64!!!",
                }]
            })),
        ];
        let mut http = ScriptedHttp::from_responses(responses);

        let r_leased = block_on(client.poll_log(&mut http, &group, &member, requested_max, lease_ms));
        prop_assert!(r_leased.is_ok());
        if let Ok(polled) = r_leased {
            prop_assert_eq!(
                polled,
                LogPoll::Leased {
                    lease_id: "lease-abc".to_owned(),
                    from: offset,
                    to: offset.saturating_add(1),
                    until,
                    entries: vec![
                        LogEntry {
                            offset,
                            kind: "event".to_owned(),
                            author: "aa".repeat(32),
                            seq,
                            bytes: Some(payload),
                        },
                        LogEntry {
                            offset: offset.saturating_add(1),
                            kind: "fork".to_owned(),
                            author: "bb".repeat(32),
                            seq,
                            bytes: None,
                        },
                    ],
                }
            );
        }

        // Verify outbound `max` was clamped to 1..=MAX_LOG_POLL.
        let req_json: Result<serde_json::Value, _> = serde_json::from_slice(&http.requests[0].body);
        prop_assert!(req_json.is_ok());
        if let Ok(val) = req_json {
            let expected_max = u64::try_from(requested_max.clamp(1, MAX_LOG_POLL)).ok();
            prop_assert_eq!(val["max"].as_u64(), expected_max);
            prop_assert_eq!(val["lease_ms"].as_u64(), Some(lease_ms));
        }

        let r_caught = block_on(client.poll_log(&mut http, &group, &member, 4, lease_ms));
        prop_assert!(matches!(r_caught, Ok(LogPoll::CaughtUp { committed, head }) if committed == offset && head == offset), "expected CaughtUp at offset");

        let r_busy = block_on(client.poll_log(&mut http, &group, &member, 4, lease_ms));
        prop_assert!(matches!(r_busy, Ok(LogPoll::Busy { ref holder, until: u }) if holder == "other-member" && u == until), "expected Busy with holder/until");

        let r_not_ready = block_on(client.poll_log(&mut http, &group, &member, 4, lease_ms));
        prop_assert!(matches!(r_not_ready, Ok(LogPoll::NotReady)));

        let r_unknown = block_on(client.poll_log(&mut http, &group, &member, 4, lease_ms));
        prop_assert!(matches!(r_unknown, Ok(LogPoll::UnknownGroup)));

        let r_bad_b64 = block_on(client.poll_log(&mut http, &group, &member, 4, lease_ms));
        prop_assert!(r_bad_b64.is_err());
    }

    #[test]
    fn commit_log_maps_all_server_outcomes_and_refusals(
        group in valid_group_strategy(),
        member in valid_member_strategy(),
        from in 1u64..50_000u64,
        span in 0u64..1_000u64,
    ) {
        let to = from.saturating_add(span);
        let client = client_with_admission(TEST_BASE);
        let mut http = ScriptedHttp::from_responses(vec![
            json_resp(200, &serde_json::json!({ "status": "committed", "committed": to })),
            json_resp(409, &serde_json::json!({ "status": "lease_lost" })),
            json_resp(409, &serde_json::json!({ "status": "out_of_range", "from": from, "to": to })),
            error_resp(404, "unknown_group", "missing"),
            error_resp(500, "internal_error", "boom"),
        ]);

        let r1 = block_on(client.commit_log(&mut http, &group, &member, "l-1", to));
        prop_assert!(matches!(r1, Ok(LogCommit::Committed { committed }) if committed == to), "expected Committed at to");

        let r2 = block_on(client.commit_log(&mut http, &group, &member, "l-2", to));
        prop_assert!(matches!(r2, Ok(LogCommit::LeaseLost)));

        let r3 = block_on(client.commit_log(&mut http, &group, &member, "l-3", to));
        prop_assert!(matches!(r3, Ok(LogCommit::OutOfRange { from: f, to: t }) if f == from && t == to), "expected OutOfRange with from/to");

        let r4 = block_on(client.commit_log(&mut http, &group, &member, "l-4", to));
        prop_assert!(matches!(r4, Ok(LogCommit::UnknownGroup)));

        let r5 = block_on(client.commit_log(&mut http, &group, &member, "l-5", to));
        prop_assert!(r5.is_err());
        if let Err(err) = r5 {
            let refused = err.downcast_ref::<BridgeHttpError>();
            prop_assert!(matches!(
                refused,
                Some(BridgeHttpError::Refused { status: 500, code, .. }) if code == "internal_error"
            ), "expected Refused internal_error for status 500");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn pull_from_offset_handles_fork_only_batches_and_lease_lost_redelivery(
        group in valid_group_strategy(),
        member in valid_member_strategy(),
        redeliveries in 0usize..=4usize,
        committed_offset in 1u64..10_000u64,
    ) {
        let client = client_with_admission(TEST_BASE);
        let Ok((mut store, _dir)) = open_temp_store() else {
            return Err(TestCaseError::fail("failed to open temp store"));
        };

        let mut responses = Vec::new();
        for attempt in 0..=redeliveries {
            responses.push(json_resp(
                200,
                &serde_json::json!({
                    "status": "leased",
                    "lease_id": format!("lease-{attempt}"),
                    "from": committed_offset,
                    "to": committed_offset,
                    "until": TEST_NOW_MS + DEFAULT_LOG_LEASE_MS,
                    "entries": [{
                        "offset": committed_offset,
                        "kind": "fork",
                        "author": "cc".repeat(32),
                        "seq": 1,
                        "bytes": serde_json::Value::Null,
                    }]
                }),
            ));
            if attempt < redeliveries {
                responses.push(json_resp(409, &serde_json::json!({ "status": "lease_lost" })));
            } else {
                responses.push(json_resp(
                    200,
                    &serde_json::json!({ "status": "committed", "committed": committed_offset }),
                ));
            }
        }
        responses.push(json_resp(
            200,
            &serde_json::json!({
                "status": "caught_up",
                "committed": committed_offset,
                "head": committed_offset,
            }),
        ));

        let mut http = ScriptedHttp::from_responses(responses);
        let outcome = block_on(pull_from_offset(
            &client,
            &mut http,
            &mut store,
            &group,
            &member,
            TEST_NOW_MS,
        ));
        prop_assert!(outcome.is_ok());
        if let Ok(OffsetPull::CaughtUp {
            report,
            committed,
            redelivered,
        }) = outcome
        {
            prop_assert_eq!(committed, committed_offset);
            prop_assert_eq!(redelivered, redeliveries);
            prop_assert_eq!(report.events, 0);
            prop_assert_eq!(report.calls, redeliveries.saturating_add(2));
        } else {
            prop_assert!(false, "expected OffsetPull::CaughtUp");
        }
    }

    #[test]
    fn pull_hosted_fallback_and_group_creation_matrix(
        group in valid_group_strategy(),
        member in valid_member_strategy(),
        head in any::<u64>(),
        head_ready in any::<bool>(),
        created_status in prop_oneof![Just(200u16), Just(201u16)],
        mode in 0u8..5u8,
    ) {
        let client = client_with_admission(TEST_BASE);
        let Ok((mut store, _dir)) = open_temp_store() else {
            return Err(TestCaseError::fail("failed to open temp store"));
        };

        let responses = match mode {
            // 0: Already caught up on log path (no log_head, no pull_all, no create_log_group).
            0 => vec![json_resp(
                200,
                &serde_json::json!({ "status": "caught_up", "committed": head, "head": head }),
            )],
            // 1: UnknownGroup -> reads log_head, runs pull_all, creates group iff head_ready.
            1 => {
                let mut v = vec![
                    error_resp(404, "unknown_group", "no group"),
                    json_resp(200, &serde_json::json!({ "head": head, "ready": head_ready })),
                    challenge_resp(),
                    empty_pull_resp(),
                ];
                if head_ready {
                    v.push(json_resp(
                        created_status,
                        &serde_json::json!({ "group": serde_json::Value::Null }),
                    ));
                }
                v
            }
            // 2: Busy -> skips log_head and create_log_group, runs pull_all.
            2 => vec![
                json_resp(409, &serde_json::json!({ "status": "busy", "holder": "peer-a", "until": TEST_NOW_MS })),
                challenge_resp(),
                empty_pull_resp(),
            ],
            // 3: NotReady -> skips log_head and create_log_group, runs pull_all.
            3 => vec![
                error_resp(503, "log_not_ready", "numbering"),
                challenge_resp(),
                empty_pull_resp(),
            ],
            // 4: NoLogRoutes (404 not_found on first poll) -> skips log_head and create_log_group, runs pull_all.
            _ => vec![
                error_resp(404, "not_found", "no log routes"),
                challenge_resp(),
                empty_pull_resp(),
            ],
        };

        let mut http = ScriptedHttp::from_responses(responses);
        let res = block_on(pull_hosted(
            &client,
            &mut http,
            &mut store,
            &group,
            &member,
            TEST_NOW_MS,
        ));
        prop_assert!(res.is_ok());
        if let Ok(hosted) = res {
            match mode {
                0 => {
                    prop_assert_eq!(hosted.path, HostedPullPath::Log { committed: head });
                    prop_assert_eq!(http.requests.len(), 1);
                }
                1 => {
                    prop_assert_eq!(
                        hosted.path,
                        HostedPullPath::PerAuthor {
                            reason: LogFallback::UnknownGroup,
                            group_created: head_ready && created_status == 201,
                        }
                    );
                    let expected_reqs = if head_ready { 5 } else { 4 };
                    prop_assert_eq!(http.requests.len(), expected_reqs);
                }
                2 => {
                    prop_assert_eq!(
                        hosted.path,
                        HostedPullPath::PerAuthor {
                            reason: LogFallback::Busy {
                                holder: "peer-a".to_owned(),
                            },
                            group_created: false,
                        }
                    );
                    prop_assert_eq!(http.requests.len(), 3);
                }
                3 => {
                    prop_assert_eq!(
                        hosted.path,
                        HostedPullPath::PerAuthor {
                            reason: LogFallback::NotReady,
                            group_created: false,
                        }
                    );
                    prop_assert_eq!(http.requests.len(), 3);
                }
                _ => {
                    prop_assert_eq!(
                        hosted.path,
                        HostedPullPath::PerAuthor {
                            reason: LogFallback::NoLogRoutes,
                            group_created: false,
                        }
                    );
                    prop_assert_eq!(http.requests.len(), 3);
                }
            }
        }
    }
}

#[test]
fn pull_from_offset_enforces_preconditions_and_error_branches() -> Result<()> {
    let (mut store, _dir) = open_temp_store()?;

    // 1. Missing admission fails closed without touching HTTP.
    let no_admission =
        BridgeHttpClient::new(TEST_BINDING, SigningKey::from_bytes(&[7u8; 32]), TEST_BASE);
    let mut http = ScriptedHttp::default();
    let err_no_adm = block_on(pull_from_offset(
        &no_admission,
        &mut http,
        &mut store,
        "grp-1",
        "mem-1",
        TEST_NOW_MS,
    ));
    assert!(err_no_adm.is_err());
    assert!(http.requests.is_empty());

    // 2. Non-HTTPS or bare "https://" base URL fails closed without touching HTTP.
    for bad_base in ["http://insecure.example", "https://", ""] {
        let bad_client = client_with_admission(bad_base);
        let mut http = ScriptedHttp::default();
        let err = block_on(pull_from_offset(
            &bad_client,
            &mut http,
            &mut store,
            "grp-1",
            "mem-1",
            TEST_NOW_MS,
        ));
        assert!(err.is_err(), "expected error for base {bad_base:?}");
        assert!(http.requests.is_empty());
    }

    // 3. Event entry missing bytes bails before commit.
    let client = client_with_admission(TEST_BASE);
    let mut http = ScriptedHttp::from_responses(vec![json_resp(
        200,
        &serde_json::json!({
            "status": "leased",
            "lease_id": "lease-missing",
            "from": 1,
            "to": 1,
            "until": TEST_NOW_MS + DEFAULT_LOG_LEASE_MS,
            "entries": [{
                "offset": 1,
                "kind": "event",
                "author": "dd".repeat(32),
                "seq": 0,
                "bytes": serde_json::Value::Null,
            }]
        }),
    )]);
    let err_missing_bytes = block_on(pull_from_offset(
        &client,
        &mut http,
        &mut store,
        "grp-1",
        "mem-1",
        TEST_NOW_MS,
    ));
    assert!(err_missing_bytes.is_err());
    assert_eq!(http.requests.len(), 1);

    // 4. OutOfRange commit refusal bails; UnknownGroup on commit yields Fallback::UnknownGroup.
    let mut http_oor = ScriptedHttp::from_responses(vec![
        json_resp(
            200,
            &serde_json::json!({
                "status": "leased",
                "lease_id": "lease-oor",
                "from": 1,
                "to": 1,
                "until": TEST_NOW_MS + DEFAULT_LOG_LEASE_MS,
                "entries": []
            }),
        ),
        json_resp(
            409,
            &serde_json::json!({ "status": "out_of_range", "from": 2, "to": 5 }),
        ),
    ]);
    let err_oor = block_on(pull_from_offset(
        &client,
        &mut http_oor,
        &mut store,
        "grp-1",
        "mem-1",
        TEST_NOW_MS,
    ));
    assert!(err_oor.is_err());

    let mut http_unk_commit = ScriptedHttp::from_responses(vec![
        json_resp(
            200,
            &serde_json::json!({
                "status": "leased",
                "lease_id": "lease-unk",
                "from": 1,
                "to": 1,
                "until": TEST_NOW_MS + DEFAULT_LOG_LEASE_MS,
                "entries": []
            }),
        ),
        error_resp(404, "unknown_group", "dropped"),
    ]);
    let res_unk = block_on(pull_from_offset(
        &client,
        &mut http_unk_commit,
        &mut store,
        "grp-1",
        "mem-1",
        TEST_NOW_MS,
    ))?;
    assert!(matches!(
        res_unk,
        OffsetPull::Fallback {
            reason: LogFallback::UnknownGroup,
            ..
        }
    ));

    // 5. 404 not_found on a SECOND poll (report.calls > 0) propagates as Err rather than NoLogRoutes.
    let mut http_second_404 = ScriptedHttp::from_responses(vec![
        json_resp(
            200,
            &serde_json::json!({
                "status": "leased",
                "lease_id": "lease-1",
                "from": 1,
                "to": 1,
                "until": TEST_NOW_MS + DEFAULT_LOG_LEASE_MS,
                "entries": []
            }),
        ),
        json_resp(
            200,
            &serde_json::json!({ "status": "committed", "committed": 1 }),
        ),
        error_resp(404, "not_found", "disappeared mid-stream"),
    ]);
    let err_second_404 = block_on(pull_from_offset(
        &client,
        &mut http_second_404,
        &mut store,
        "grp-1",
        "mem-1",
        TEST_NOW_MS,
    ));
    assert!(err_second_404.is_err());

    Ok(())
}
