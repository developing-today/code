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

/// Oracle (`ORA-MULTI-HOST`): `POST /v1/runs` over HTTP against live `id serve --web`
/// produces identical stdout, stderr, and exit_code to direct `id` CLI execution.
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
/// input frames, SSE replay windows (`all=1`), and WebSocket event streaming.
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

    let run_res = client
        .post(format!("{}/v1/runs", srv.base_url()))
        .header("Accept", "text/event-stream")
        .json(&json!({
            "argv": ["--definitely-not-a-flag"],
            "stdin": { "mode": "session" },
            "session": sid
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(run_res.status().as_u16(), 200);
    let sse_text = run_res.text().await.unwrap();
    assert!(sse_text.contains("event: exit"), "missing exit event: {sse_text}");
    tracker.record_assertion();

    let replay_res = client
        .get(format!("{}/v1/sessions/{sid}/events?all=1", srv.base_url()))
        .send()
        .await
        .unwrap();
    assert_eq!(replay_res.status().as_u16(), 200);
    let replay_text = replay_res.text().await.unwrap();
    assert!(replay_text.contains("event: app"));
    assert!(replay_text.contains("event: exit"));

    let ws_url = format!("ws://127.0.0.1:{}/v1/sessions/{sid}/socket", srv.web_port.unwrap());
    let (mut socket, _) = tokio_tungstenite::connect_async(&ws_url).await.unwrap();
    let first_msg = tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let first_json: Value = serde_json::from_str(first_msg.to_text().unwrap()).unwrap();
    assert_eq!(first_json["id"], 1);
    let _ = socket.close(None).await;
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-PORT-CAP`): `--web-token` gates HTTP endpoints fail-closed (`401`) when
/// missing/wrong and grants `200` with valid Bearer authorization.
#[tokio::test]
async fn live_web_token_gate_fail_closed_ora_port_cap() {
    let mut tracker = OracleTracker::new("T1-A1-10-WEB-TOKEN", OracleId::OraPortCap);
    let token = "super-e2e-secret-token";
    let srv = SuperIdServer::spawn(&["--web", "--port", "0", "--web-token", token]);
    let client = http_client();

    let unauth = client
        .get(format!("{}/api/files", srv.base_url()))
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status().as_u16(), 401);

    let wrong = client
        .get(format!("{}/api/files", srv.base_url()))
        .bearer_auth("wrong-token")
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status().as_u16(), 401);

    let authed = client
        .get(format!("{}/api/files", srv.base_url()))
        .bearer_auth(token)
        .send()
        .await
        .unwrap();
    assert_eq!(authed.status().as_u16(), 200);
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-WS-BINARY`): World HTTP preflight (`/.well-known/id/world/lobby/preflight`),
/// capability invite, and `/ws/world` (`id.v1` + `id.postcard.v1`) operate live against `id serve`.
#[tokio::test]
async fn live_web_world_preflight_and_ws_subprotocols_ora_ws_binary() {
    let mut tracker = OracleTracker::new("T1-A2-15-WS-WORLD", OracleId::OraWsBinary);
    let srv = SuperIdServer::spawn(&["--web", "--port", "0", "--world", "--world-admin-token", "adm"]);
    let client = http_client();

    let pf = client
        .get(format!("{}/.well-known/id/world/lobby/preflight", srv.base_url()))
        .send()
        .await
        .unwrap();
    assert_eq!(pf.status().as_u16(), 200);
    assert_eq!(
        pf.headers().get("x-content-type-options").and_then(|v| v.to_str().ok()),
        Some("nosniff")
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
    let mut req = ws_url.into_client_request().unwrap();
    req.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        HeaderValue::from_static("id.v1"),
    );
    req.headers_mut().insert(
        "Origin",
        HeaderValue::from_str(&srv.base_url()).unwrap(),
    );
    let (mut ws, resp) = tokio_tungstenite::connect_async(req).await.unwrap();
    assert_eq!(
        resp.headers().get("sec-websocket-protocol").and_then(|v| v.to_str().ok()),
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
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-BAO-STREAM`): M1 streaming blob upload (`POST /api/blobs/upload`) must stream
/// multi-chunk payloads with bounded memory, return camelCase `{ hash, contentId, size, baoRoot, name, url }`,
/// and verify BLAKE3 content-address digest.
#[tokio::test]
async fn m1_streaming_blob_upload_ora_bao_stream() {
    let mut tracker = OracleTracker::new("T1-A2-04-STREAM-UPLOAD", OracleId::OraBaoStream);
    let srv = SuperIdServer::spawn(&["--web", "--port", "0"]);
    let client = http_client();
    let payload: Vec<u8> = (0..(256 * 1024))
        .map(|i| u8::try_from((i * 17 + 3) % 251).unwrap())
        .collect();

    let res = client
        .post(format!("{}/api/blobs/upload", srv.base_url()))
        .body(payload.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(res.status().as_u16(), 200, "POST /api/blobs/upload must return 200");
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
    let name = body["name"]
        .as_str()
        .expect("upload JSON must return string name");
    assert!(!name.is_empty(), "upload JSON name must be non-empty");
    let url = body["url"]
        .as_str()
        .expect("upload JSON must return string url");
    assert!(
        url.starts_with(&format!("/blob/{expected_hex}")),
        "upload JSON url must reference /blob/{expected_hex}, got {url}"
    );
    tracker.record_assertion();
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

    // Seed blob into running server via real `id put`? No — running server uses --ephemeral!
    // Seed via `POST /api/save` or `/api/upload` or `id --data-dir`? Actually `id put` targets
    // running serve over Iroh using `.iroh-serve.lock` in `srv.data_dir()`!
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
    assert_eq!(put.exit_code, 0, "id put to running ephemeral serve failed: {}", put.stderr);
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

    let r416 = client
        .get(format!("{}/blob/{hash_hex}", srv.base_url()))
        .header("Range", "bytes=99999999-")
        .send()
        .await
        .unwrap();
    assert_eq!(r416.status().as_u16(), 416);
    tracker.record_assertion();
    tracker.finish();
}
