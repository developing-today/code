//! Oracle: #8581's actual-route contract. The real CLI must preserve a
//! successful broker payload and label it normal/cloud, including empty
//! results. A failed read must emit db-degraded/unavailable and fail, never
//! fabricate an empty result or claim an unattempted fallback. The fake broker
//! records every request to certify that reporting adds no calls or writes.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tiny_http::{Response, Server, StatusCode};

/// Resolves the `repo-queue` binary under test (#24851): a runtime
/// `CARGO_BIN_EXE_repo-queue` (set when the test package has been
/// relocated) wins over the compile-time path Cargo baked in.
fn repo_queue_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_repo-queue")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_BIN_EXE_repo-queue")))
}

fn home() -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let home = std::env::temp_dir().join(format!("fleet-staleness-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("token"), "test-token\n").unwrap();
    home
}

fn run(home: &std::path::Path, url: &str) -> Output {
    Command::new(repo_queue_bin())
        .args([
            "staleness",
            "--queue",
            "oracle",
            "--older-than-seconds",
            "3600",
            "--lease-cap-seconds",
            "900",
            "--limit",
            "7",
        ])
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/nonexistent")
        .env("REPO_QUEUE_BROKER_URL", url)
        .env("REPO_QUEUE_TOKEN_FILE", home.join("token"))
        .output()
        .expect("run real staleness CLI")
}

fn reply(status: u16, body: &Value) -> (Output, Vec<(String, String, Value)>) {
    let server = Server::http("127.0.0.1:0").unwrap();
    let url = format!("http://{}", server.server_addr());
    let body = body.to_string();
    let (stop, stopped) = mpsc::channel();
    let worker = thread::spawn(move || {
        let mut requests = Vec::new();
        while stopped.try_recv().is_err() {
            if let Some(mut req) = server.recv_timeout(Duration::from_millis(20)).unwrap() {
                let mut text = String::new();
                req.as_reader().read_to_string(&mut text).unwrap();
                requests.push((
                    req.method().to_string(),
                    req.url().to_string(),
                    serde_json::from_str(&text).unwrap(),
                ));
                req.respond(Response::from_string(&body).with_status_code(StatusCode(status)))
                    .unwrap();
            }
        }
        requests
    });
    let home = home();
    let output = run(&home, &url);
    stop.send(()).unwrap();
    let requests = worker.join().unwrap();
    std::fs::remove_dir_all(home).unwrap();
    (output, requests)
}

fn record(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("one JSON output record required: {e}: {output:?}"))
}

fn assert_one_read(requests: Vec<(String, String, Value)>) {
    assert_eq!(
        requests,
        vec![(
            "POST".into(),
            "/staleness".into(),
            json!({
                "queue": "oracle", "older_than_seconds": 3600,
                "lease_cap_seconds": 900, "limit": 7,
            })
        )]
    );
}

fn assert_unavailable(output: &Output, code: i32) -> Value {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    let record = record(output);
    assert_eq!(record["ok"], false);
    assert_eq!(
        record["mode_line"],
        json!({"verb":"staleness", "mode":"db-degraded", "route":"unavailable"})
    );
    assert!(record["error"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(
        record.get("rows").is_none(),
        "an unavailable read is not an empty read"
    );
    record
}

#[test]
fn staleness_cli_preserves_success_and_empty_payloads_with_actual_mode() {
    for rows in [
        json!([]),
        json!([{"id":42,"status":"queued","last_transition":"2026-12-01"}]),
    ] {
        let payload = json!({"ok":true, "rows":rows, "claims_near_lease_cap":[{"id":43}],
            "older_than_seconds":3600, "lease_cap_seconds":900, "queue":"oracle", "now":"2026-12-05"});
        let (output, requests) = reply(200, &payload);
        assert!(output.status.success(), "{output:?}");
        let mut actual = record(&output);
        assert_eq!(
            actual.as_object_mut().unwrap().remove("mode_line"),
            Some(json!({"verb":"staleness","mode":"normal","route":"cloud"}))
        );
        assert_eq!(
            actual, payload,
            "oracle: additive mode line preserves every broker field"
        );
        assert_one_read(requests);
    }
}

#[test]
fn staleness_cli_reports_denied_and_server_failures_without_fallback() {
    for (status, payload, code) in [
        (401, json!({"error":"unauthorized"}), 3),
        (403, json!({"error":"forbidden"}), 3),
        (503, json!({"error":"store unavailable"}), 3),
        (
            200,
            json!({"ok":false,"exit":2,"error":"store query failed"}),
            2,
        ),
        (200, json!({"ok":false,"error":"denied"}), 4),
        (
            200,
            json!({"ok":false,"exit":0,"error":"invalid success exit"}),
            4,
        ),
    ] {
        let (output, requests) = reply(status, &payload);
        assert_unavailable(&output, code);
        assert_one_read(requests);
    }
}

#[test]
fn staleness_cli_reports_unreachable_transport_as_unknown_not_empty() {
    let home = home();
    let url = format!("unix://{}", home.join("missing.sock").display());
    let output = run(&home, &url);
    assert_unavailable(&output, 3);
    std::fs::remove_dir_all(home).unwrap();
}
