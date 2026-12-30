#![cfg(feature = "web")]
//! Real HTTP/WebSocket Super E2E tests against spawned `id serve --web` processes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod super_e2e_support;

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest, http::HeaderValue};

use super_e2e_support::{OracleId, OracleTracker, SuperIdServer, run_id_cli};

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap()
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn parse_sse_event_ids(sse: &str) -> Vec<u64> {
    sse.lines()
        .filter_map(|line| line.strip_prefix("id:"))
        .filter_map(|val| val.trim().parse::<u64>().ok())
        .collect()
}

/// Oracle (`ORA-MULTI-HOST`): `POST /v1/runs` over HTTP against live `id serve --web`
/// produces identical stdout, stderr, and `exit_code` to direct `id` CLI execution.
#[tokio::test]
async fn live_web_v1_runs_argv_parity_ora_multi_host() {
    let mut tracker = OracleTracker::new("T1-A2-18-RUNS-PARITY", OracleId::OraMultiHost);
    let srv = SuperIdServer::spawn(&["--web", "--port", "0"]);
    let client = http_client();
    let tmp = TempDir::new().unwrap();

    for argv in [vec!["--version"], vec!["--help"], vec!["--bad-flag-e2e"]] {
        let cli = run_id_cli(tmp.path(), &argv, None);
        let resp = client
            .post(format!("{}/v1/runs", srv.base_url()))
            .json(&json!({
                "argv": argv,
                "stdin": { "mode": "none" }
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status().as_u16(), 200);
        let body: Value = resp.json().await.unwrap();
        assert_eq!(body["exit_code"].as_i64(), Some(i64::from(cli.exit_code)));
        assert_eq!(body["stdout"]["data"].as_str(), Some(cli.stdout.as_str()));
        assert_eq!(body["stderr"]["data"].as_str(), Some(cli.stderr.as_str()));
        tracker.record_assertion();
    }
    tracker.finish();
}

/// Oracle (`ORA-WS-BINARY`): `/v1/sessions` creates an ordered replay log with sequential
/// `POST /v1/sessions/{sid}/input` frames, monotonic SSE replay (`all=1`), and WebSocket event streaming.
#[tokio::test]
async fn live_web_v1_sessions_input_and_ws_replay_ora_ws_binary() {
    let mut tracker = OracleTracker::new("T1-A2-18-SESSIONS", OracleId::OraWsBinary);
    let srv = SuperIdServer::spawn(&["--web", "--port", "0"]);
    let client = http_client();

    let sess_res = client
        .post(format!("{}/v1/sessions", srv.base_url()))
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(sess_res.status().as_u16(), 201);
    let sess_json: Value = sess_res.json().await.unwrap();
    let sid = sess_json["id"].as_str().unwrap().to_owned();
    tracker.record_assertion();

    // Start `id graph eval` reading stdin from session input frames in background so we can post input.
    let run_client = client.clone();
    let run_url = format!("{}/v1/runs", srv.base_url());
    let run_sid = sid.clone();
    let run_task = tokio::spawn(async move {
        run_client
            .post(run_url)
            .header("Accept", "text/event-stream")
            .json(&json!({
                "argv": ["graph", "eval"],
                "stdin": { "mode": "session" },
                "session": run_sid
            }))
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
    });

    // Retry briefly until the session attaches its input slot, then submit seq=1 and close stdin.
    let input_body = json!({
        "seq": 1,
        "bytes": encode_base64(br#"{"operations":[{"op":"node","namespace":"s","name":"A"}]}"#),
        "close": true
    });
    let mut accepted = false;
    for _ in 0..40 {
        let resp = client
            .post(format!("{}/v1/sessions/{sid}/input", srv.base_url()))
            .json(&input_body)
            .send()
            .await
            .unwrap();
        if resp.status().as_u16() == 202 {
            let ack: Value = resp.json().await.unwrap();
            assert_eq!(ack["status"], "accepted");
            assert_eq!(ack["seq"], 1);
            accepted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        accepted,
        "POST /v1/sessions/{{sid}}/input never accepted seq=1"
    );

    let sse_text = tokio::time::timeout(Duration::from_secs(15), run_task)
        .await
        .unwrap()
        .unwrap();
    assert!(
        sse_text.contains("event: exit"),
        "missing exit event: {sse_text}"
    );
    assert!(
        sse_text.contains("\"exit_code\":0"),
        "expected exit_code 0 in SSE: {sse_text}"
    );
    assert!(
        sse_text.contains("ids"),
        "expected graph eval ids stdout in SSE: {sse_text}"
    );
    let sse_ids = parse_sse_event_ids(&sse_text);
    assert!(
        sse_ids.len() >= 2,
        "expected multiple SSE ids, got {sse_ids:?}"
    );
    assert!(
        sse_ids.windows(2).all(|w| w[1] > w[0]),
        "SSE event IDs must be strictly monotonic: {sse_ids:?}"
    );
    tracker.record_assertion();

    let replay_res = client
        .get(format!("{}/v1/sessions/{sid}/events?all=1", srv.base_url()))
        .send()
        .await
        .unwrap();
    assert_eq!(replay_res.status().as_u16(), 200);
    let replay_text = replay_res.text().await.unwrap();
    assert_eq!(parse_sse_event_ids(&replay_text), sse_ids);
    assert!(replay_text.contains("event: app"));
    assert!(replay_text.contains("event: exit"));

    let ws_url = format!(
        "ws://127.0.0.1:{}/v1/sessions/{sid}/socket",
        srv.web_port.unwrap()
    );
    let (mut socket, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
    let mut ws_ids = Vec::new();
    while let Ok(Some(Ok(msg))) = tokio::time::timeout(Duration::from_secs(5), socket.next()).await
    {
        if let Ok(text) = msg.to_text()
            && let Ok(val) = serde_json::from_str::<Value>(text)
            && let Some(id) = val["id"].as_u64()
        {
            ws_ids.push(id);
            if val["type"] == "exit" || ws_ids.len() >= sse_ids.len() {
                break;
            }
        }
    }
    assert!(
        ws_ids.len() >= 2,
        "expected >=2 WS replay events, got {ws_ids:?}"
    );
    assert_eq!(ws_ids[0], 1);
    assert!(
        ws_ids.windows(2).all(|w| w[1] > w[0]),
        "WS replay IDs must be strictly monotonic: {ws_ids:?}"
    );
    assert_eq!(ws_ids, sse_ids);
    let _ = socket.close(None).await;
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-PORT-CAP`): `--web-token` gates HTTP and WS endpoints fail-closed (`401`) when
/// missing/wrong, grants authorized access with valid Bearer token, and rejects `X-Forwarded-For` (`403`)
/// on `/v1/runs` and `/v1/sessions`.
#[tokio::test]
async fn live_web_token_gate_fail_closed_ora_port_cap() {
    let mut tracker = OracleTracker::new("T1-A1-10-WEB-TOKEN", OracleId::OraPortCap);
    let token = "super-e2e-secret-token";
    let srv = SuperIdServer::spawn(&[
        "--web",
        "--port",
        "0",
        "--web-token",
        token,
        "--world",
        "--world-admin-token",
        "adm",
    ]);
    let client = http_client();
    let base = srv.base_url();
    let port = srv.web_port.unwrap();

    // Missing & wrong Bearer token must return 401 across every gated HTTP route.
    for (method, path, body) in [
        ("GET", "/api/files", None),
        (
            "POST",
            "/v1/runs",
            Some(json!({ "argv": ["--version"], "stdin": { "mode": "none" } })),
        ),
        ("POST", "/v1/sessions", Some(json!({}))),
        ("GET", "/v1/sessions/x/events", None),
        ("POST", "/api/blobs/upload", Some(json!({}))),
        ("GET", "/blob/missing", None),
    ] {
        let req_builder = |tok: Option<&str>| {
            let mut rb = match method {
                "POST" => client.post(format!("{base}{path}")),
                _ => client.get(format!("{base}{path}")),
            };
            if let Some(b) = &body {
                rb = rb.json(b);
            }
            if let Some(t) = tok {
                rb = rb.bearer_auth(t);
            }
            rb
        };
        assert_eq!(
            req_builder(None).send().await.unwrap().status().as_u16(),
            401,
            "{method} {path} without token must be 401"
        );
        assert_eq!(
            req_builder(Some("wrong-token"))
                .send()
                .await
                .unwrap()
                .status()
                .as_u16(),
            401,
            "{method} {path} with wrong token must be 401"
        );
    }

    // WS endpoints must reject missing/wrong token with HTTP 401 upgrade refusal.
    for ws_path in ["/v1/sessions/x/socket", "/ws/world"] {
        for tok in [None, Some("wrong-token")] {
            let mut req = format!("ws://127.0.0.1:{port}{ws_path}")
                .into_client_request()
                .unwrap();
            req.headers_mut()
                .insert("Origin", HeaderValue::from_str(&base).unwrap());
            if let Some(t) = tok {
                req.headers_mut().insert(
                    "Authorization",
                    HeaderValue::from_str(&format!("Bearer {t}")).unwrap(),
                );
            }
            let err = tokio_tungstenite::connect_async(req)
                .await
                .expect_err("unauthenticated WS must fail");
            let status = match err {
                tokio_tungstenite::tungstenite::Error::Http(r) => r.status().as_u16(),
                other => panic!("expected HTTP 401 for {ws_path}, got {other:?}"),
            };
            assert_eq!(status, 401, "WS {ws_path} auth refusal must be 401");
        }
    }
    tracker.record_assertion();

    // Valid Bearer token admits every route (with X-Forwarded-For still returning 403 on /v1/runs & /v1/sessions).
    assert_eq!(
        client
            .get(format!("{base}/api/files"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        200
    );
    assert_eq!(
        client
            .post(format!("{base}/v1/runs"))
            .bearer_auth(token)
            .json(&json!({ "argv": ["--version"], "stdin": { "mode": "none" } }))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        200
    );
    assert_eq!(
        client
            .post(format!("{base}/v1/sessions"))
            .bearer_auth(token)
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        201
    );
    assert_eq!(
        client
            .get(format!("{base}/v1/sessions/x/events"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        404
    );
    assert_eq!(
        client
            .get(format!("{base}/blob/missing"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        400
    );
    assert_eq!(
        client
            .post(format!("{base}/api/blobs/upload"))
            .bearer_auth(token)
            .body(b"ok-bytes".to_vec())
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        200
    );
    let mut authed_ws = format!("ws://127.0.0.1:{port}/ws/world")
        .into_client_request()
        .unwrap();
    authed_ws
        .headers_mut()
        .insert("Origin", HeaderValue::from_str(&base).unwrap());
    authed_ws.headers_mut().insert(
        "Authorization",
        HeaderValue::from_str(&format!("Bearer {token}")).unwrap(),
    );
    let (mut ws_ok, resp_ok) = tokio_tungstenite::connect_async(authed_ws).await.unwrap();
    assert_eq!(resp_ok.status().as_u16(), 101);
    let _ = ws_ok.close(None).await;

    // X-Forwarded-For must fail closed with 403 even with valid Bearer token on /v1/runs & /v1/sessions.
    assert_eq!(
        client
            .post(format!("{base}/v1/runs"))
            .bearer_auth(token)
            .header("X-Forwarded-For", "203.0.113.10")
            .json(&json!({ "argv": ["--version"], "stdin": { "mode": "none" } }))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        403
    );
    assert_eq!(
        client
            .post(format!("{base}/v1/sessions"))
            .bearer_auth(token)
            .header("X-Forwarded-For", "203.0.113.10")
            .json(&json!({}))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16(),
        403
    );
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-WS-BINARY`): World HTTP preflight (`/.well-known/id/world/lobby/preflight`),
/// capability invite, and `/ws/world` (`id.v1` + `id.postcard.v1`) operate live against `id serve`.
#[tokio::test]
async fn live_web_world_preflight_and_ws_subprotocols_ora_ws_binary() {
    let mut tracker = OracleTracker::new("T1-A2-15-WS-WORLD", OracleId::OraWsBinary);
    let srv = SuperIdServer::spawn(&[
        "--web",
        "--port",
        "0",
        "--world",
        "--world-admin-token",
        "adm",
    ]);
    let client = http_client();

    let pf = client
        .get(format!(
            "{}/.well-known/id/world/lobby/preflight",
            srv.base_url()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(pf.status().as_u16(), 200);
    assert_eq!(
        pf.headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    let pf_json: Value = pf.json().await.unwrap();
    assert!(
        pf_json.get("highest_divergence").is_some(),
        "missing highest_divergence: {pf_json}"
    );
    assert!(
        pf_json.get("host_ceiling").is_some(),
        "missing host_ceiling: {pf_json}"
    );
    tracker.record_assertion();

    let invite = client
        .post(format!("{}/api/world/invite", srv.base_url()))
        .header("x-world-admin-token", "adm")
        .json(&json!({ "display_name": "ada" }))
        .send()
        .await
        .unwrap();
    assert_eq!(invite.status().as_u16(), 200);
    let inv_json: Value = invite.json().await.unwrap();
    let cap = inv_json["capability"].as_str().unwrap().to_owned();

    let ws_url = format!("ws://127.0.0.1:{}/ws/world", srv.web_port.unwrap());
    let mut req = ws_url.clone().into_client_request().unwrap();
    req.headers_mut()
        .insert("Sec-WebSocket-Protocol", HeaderValue::from_static("id.v1"));
    req.headers_mut()
        .insert("Origin", HeaderValue::from_str(&srv.base_url()).unwrap());
    let (mut ws, resp) = tokio_tungstenite::connect_async(req).await.unwrap();
    assert_eq!(
        resp.headers()
            .get("sec-websocket-protocol")
            .and_then(|v| v.to_str().ok()),
        Some("id.v1")
    );
    ws.send(Message::Text(
        json!({ "type": "join", "capability": cap, "after": null })
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let snap = tokio::time::timeout(Duration::from_secs(5), ws.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let snap_json: Value = serde_json::from_str(snap.to_text().unwrap()).unwrap();
    assert_eq!(snap_json["type"], "snapshot");
    let _ = ws.close(None).await;

    // Also verify `id.postcard.v1` subprotocol negotiation succeeds and echoes header.
    let mut pc_req = ws_url.into_client_request().unwrap();
    pc_req.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static("id.postcard.v1"),
    );
    pc_req
        .headers_mut()
        .insert("Origin", HeaderValue::from_str(&srv.base_url()).unwrap());
    let (mut pc_ws, pc_resp) = tokio_tungstenite::connect_async(pc_req).await.unwrap();
    assert_eq!(pc_resp.status().as_u16(), 101);
    assert_eq!(
        pc_resp
            .headers()
            .get("sec-websocket-protocol")
            .and_then(|v| v.to_str().ok()),
        Some("id.postcard.v1")
    );
    let _ = pc_ws.close(None).await;
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-BAO-STREAM`): M1 streaming blob upload (`POST /api/blobs/upload`) returns exact
/// camelCase `{ hash, contentId, size, baoRoot, name, url }` for raw and `multipart/form-data`
/// uploads, verifies BLAKE3 digest, and round-trips `GET {url}` with `#908` security headers.
/// Server RSS ceiling verification for >=64 MiB streaming belongs to Wave 2 `super_e2e_scale_latency`.
#[tokio::test]
async fn m1_streaming_blob_upload_ora_bao_stream() {
    let mut tracker = OracleTracker::new("T1-A2-04-STREAM-UPLOAD", OracleId::OraBaoStream);
    let srv = SuperIdServer::spawn(&["--web", "--port", "0"]);
    let client = http_client();
    let payload: Vec<u8> = (0..(256 * 1024))
        .map(|i| u8::try_from((i * 17 + 3) % 251).unwrap())
        .collect();

    let res = client
        .post(format!(
            "{}/api/blobs/upload?filename=evil.html",
            srv.base_url()
        ))
        .header("Content-Type", "text/html")
        .body(payload.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(
        res.status().as_u16(),
        200,
        "POST /api/blobs/upload must return 200"
    );
    let body: Value = res.json().await.unwrap();
    let expected_hex = blake3::hash(&payload).to_hex().to_string();
    let expected_size = u64::try_from(payload.len()).unwrap();

    assert!(
        body.get("content_id").is_none(),
        "POST /api/blobs/upload must emit camelCase contentId, not snake_case content_id: {body}"
    );
    assert!(
        body.get("bao_root").is_none(),
        "POST /api/blobs/upload must emit camelCase baoRoot, not snake_case bao_root: {body}"
    );

    let content_id = body["contentId"]
        .as_str()
        .expect("upload JSON must return camelCase contentId");
    tracker.assert_content_id(&payload, content_id);

    assert_eq!(body["hash"].as_str(), Some(expected_hex.as_str()));
    assert_eq!(body["size"].as_u64(), Some(expected_size));
    assert_eq!(body["baoRoot"].as_str(), Some(expected_hex.as_str()));
    assert_eq!(body["name"].as_str(), Some("evil.html"));
    let expected_url = format!("/blob/{expected_hex}?filename=evil.html");
    assert_eq!(body["url"].as_str(), Some(expected_url.as_str()));

    // GET returned URL must preserve exact bytes and enforce #908 anti-XSS download headers.
    let dl = client
        .get(format!("{}{expected_url}", srv.base_url()))
        .send()
        .await
        .unwrap();
    assert_eq!(dl.status().as_u16(), 200);
    assert_eq!(
        dl.headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        dl.headers()
            .get("content-security-policy")
            .and_then(|v| v.to_str().ok()),
        Some("default-src 'none'; sandbox")
    );
    assert_eq!(
        dl.headers()
            .get("content-disposition")
            .and_then(|v| v.to_str().ok()),
        Some("attachment")
    );
    assert_eq!(
        dl.headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok()),
        Some("application/octet-stream")
    );
    assert_eq!(
        dl.headers()
            .get("accept-ranges")
            .and_then(|v| v.to_str().ok()),
        Some("bytes")
    );
    let dl_bytes = dl.bytes().await.unwrap();
    assert_eq!(blake3::hash(&dl_bytes), blake3::hash(&payload));
    tracker.record_assertion();

    // Multipart/form-data upload contract check.
    let mp_bytes = b"multipart-e2e-body".to_vec();
    let mp_hex = blake3::hash(&mp_bytes).to_hex().to_string();
    let boundary = "----superE2eBoundary7";
    let mut mp_body = Vec::new();
    mp_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"mp.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    mp_body.extend_from_slice(&mp_bytes);
    mp_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let mp_res = client
        .post(format!("{}/api/blobs/upload", srv.base_url()))
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(mp_body)
        .send()
        .await
        .unwrap();
    assert_eq!(mp_res.status().as_u16(), 200);
    let mp_json: Value = mp_res.json().await.unwrap();
    assert_eq!(mp_json["name"].as_str(), Some("mp.bin"));
    assert_eq!(
        mp_json["size"].as_u64(),
        Some(u64::try_from(mp_bytes.len()).unwrap())
    );
    assert_eq!(mp_json["hash"].as_str(), Some(mp_hex.as_str()));
    assert_eq!(mp_json["baoRoot"].as_str(), Some(mp_hex.as_str()));
    assert_eq!(
        mp_json["url"].as_str(),
        Some(format!("/blob/{mp_hex}?filename=mp.bin").as_str())
    );
    tracker.assert_content_id(&mp_bytes, mp_json["contentId"].as_str().unwrap());
    tracker.finish();
}

/// Oracle (`ORA-BAO-STREAM`): M1 HTTP `GET /blob/{hash}` must honor `Range: bytes=...`
/// returning `206 Partial Content`, `Accept-Ranges: bytes`, `Content-Range`, exact slice BLAKE3,
/// and `416 Range Not Satisfiable` on out-of-range offsets.
#[tokio::test]
async fn m1_blob_byte_range_206_and_416_ora_bao_stream() {
    let mut tracker = OracleTracker::new("T1-A2-04-HTTP-206", OracleId::OraBaoStream);
    let srv = SuperIdServer::spawn(&["--web", "--port", "0"]);
    let tmp = TempDir::new().unwrap();
    let payload: Vec<u8> = (0..(64 * 1024))
        .map(|i| u8::try_from((i * 13 + 5) % 251).unwrap())
        .collect();
    let file_path = tmp.path().join("range_target.bin");
    std::fs::write(&file_path, &payload).unwrap();

    let put = run_id_cli(
        srv.data_dir(),
        &[
            "--data-dir",
            srv.data_dir().to_str().unwrap(),
            "put",
            &format!("{}:range_target.bin", file_path.display()),
        ],
        None,
    );
    assert_eq!(
        put.exit_code, 0,
        "id put to running ephemeral serve failed: {}",
        put.stderr
    );
    let hash_hex = blake3::hash(&payload).to_hex().to_string();

    let client = http_client();
    let r206 = client
        .get(format!("{}/blob/{hash_hex}", srv.base_url()))
        .header("Range", "bytes=1024-4095")
        .send()
        .await
        .unwrap();
    let status = r206.status().as_u16();
    let accept_ranges = r206
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let content_range = r206
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let etag = r206
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    assert_eq!(
        r206.headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()),
        Some("3072")
    );
    assert_eq!(
        r206.headers()
            .get("content-disposition")
            .and_then(|v| v.to_str().ok()),
        Some("attachment")
    );
    assert_eq!(
        r206.headers()
            .get("x-content-type-options")
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );
    assert_eq!(
        r206.headers()
            .get("content-security-policy")
            .and_then(|v| v.to_str().ok()),
        Some("default-src 'none'; sandbox")
    );
    let etag = etag.expect("206 response must include ETag");
    let slice_bytes = r206.bytes().await.unwrap();
    tracker.assert_http_range_206(
        status,
        accept_ranges.as_deref(),
        content_range.as_deref(),
        &slice_bytes,
        &payload,
        1024,
        4095,
    );

    // Cross-chunk 206 crossing the 16 KiB Bao chunk-group boundary (`16000..=19999`).
    let rx = client
        .get(format!("{}/blob/{hash_hex}", srv.base_url()))
        .header("Range", "bytes=16000-19999")
        .send()
        .await
        .unwrap();
    let rx_status = rx.status().as_u16();
    let rx_ar = rx
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let rx_cr = rx
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    assert_eq!(
        rx.headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()),
        Some("4000")
    );
    let rx_bytes = rx.bytes().await.unwrap();
    tracker.assert_http_range_206(
        rx_status,
        rx_ar.as_deref(),
        rx_cr.as_deref(),
        &rx_bytes,
        &payload,
        16000,
        19999,
    );

    // HEAD 206 returns headers with empty body.
    let head = client
        .head(format!("{}/blob/{hash_hex}", srv.base_url()))
        .header("Range", "bytes=0-9")
        .send()
        .await
        .unwrap();
    assert_eq!(head.status().as_u16(), 206);
    assert_eq!(
        head.headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok()),
        Some("10")
    );
    assert_eq!(
        head.headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok()),
        Some("bytes 0-9/65536")
    );
    assert!(head.bytes().await.unwrap().is_empty());

    // Conditional caching: If-None-Match -> 304, If-Range mismatch -> 200 full body.
    let inm = client
        .get(format!("{}/blob/{hash_hex}", srv.base_url()))
        .header("If-None-Match", &etag)
        .send()
        .await
        .unwrap();
    assert_eq!(inm.status().as_u16(), 304);
    assert!(inm.bytes().await.unwrap().is_empty());

    let ifr = client
        .get(format!("{}/blob/{hash_hex}", srv.base_url()))
        .header("Range", "bytes=0-9")
        .header("If-Range", "\"stale-etag-mismatch\"")
        .send()
        .await
        .unwrap();
    assert_eq!(ifr.status().as_u16(), 200);
    assert_eq!(
        blake3::hash(&ifr.bytes().await.unwrap()),
        blake3::hash(&payload)
    );
    tracker.record_assertion();

    // 416 Range Not Satisfiable with required headers and empty body.
    let r416 = client
        .get(format!("{}/blob/{hash_hex}", srv.base_url()))
        .header("Range", "bytes=99999999-")
        .send()
        .await
        .unwrap();
    let s416 = r416.status().as_u16();
    let ar416 = r416
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let cr416 = r416
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let cl416 = r416
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let ns416 = r416
        .headers()
        .get("x-content-type-options")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let csp416 = r416
        .headers()
        .get("content-security-policy")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let b416 = r416.bytes().await.unwrap();
    tracker.assert_http_range_416(
        s416,
        ar416.as_deref(),
        cr416.as_deref(),
        cl416.as_deref(),
        ns416.as_deref(),
        csp416.as_deref(),
        &b416,
        payload.len(),
    );
    tracker.finish();
}
