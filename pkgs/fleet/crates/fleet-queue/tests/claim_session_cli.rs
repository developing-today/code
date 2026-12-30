//! Oracle: the posted claim and session lookup use the same resolved identity
//! (explicit > Fleet > OpenCode); explicit models win and lookup misses are soft.
//! Environment changes belong only to child processes, never parallel test threads.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Resolves the `repo-queue` binary under test (#24851): a runtime
/// `CARGO_BIN_EXE_repo-queue` (set when the test package has been
/// relocated) wins over the compile-time path Cargo baked in.
fn repo_queue_bin() -> std::path::PathBuf {
    std::env::var_os("CARGO_BIN_EXE_repo-queue")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_BIN_EXE_repo-queue")))
}

fn request(stream: &mut TcpStream) -> (String, Value) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut bytes = Vec::new();
    loop {
        let mut buffer = [0; 8192];
        let n = stream.read(&mut buffer).unwrap();
        assert_ne!(n, 0, "incomplete request");
        bytes.extend_from_slice(&buffer[..n]);
        let Some(end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let headers = String::from_utf8_lossy(&bytes[..end]);
        let length = headers
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().unwrap())
            })
            .unwrap_or(0);
        if bytes.len() >= end + 4 + length {
            let line = headers.lines().next().unwrap().to_string();
            let body = if length == 0 {
                Value::Null
            } else {
                serde_json::from_slice(&bytes[end + 4..end + 4 + length]).unwrap()
            };
            return (line, body);
        }
    }
}

fn claim(
    explicit: Option<&str>,
    fleet: &str,
    opencode: &str,
    model: bool,
    lookup_miss: bool,
) -> (Vec<String>, Value) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        let mut lookups = Vec::new();
        loop {
            let (mut stream, _) = listener.accept().unwrap();
            let (line, body) = request(&mut stream);
            let is_claim = line.starts_with("POST ");
            let response = if is_claim {
                json!({"ok": true, "row": null})
            } else {
                lookups.push(line);
                if lookup_miss {
                    json!({})
                } else {
                    json!({"model": {"providerID": "session-provider", "id": "session-model", "variant": "high"}})
                }
            };
            let response = response.to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", response.len(), response).unwrap();
            if is_claim {
                return (lookups, body);
            }
        }
    });
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let home = std::env::temp_dir().join(format!(
        "fleet-claim-session-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&home).unwrap();
    let token = home.join("token");
    let auth = home.join("auth.json");
    let profile = home.join("profile.json");
    std::fs::write(&token, "test-token").unwrap();
    std::fs::write(&auth, r#"{"password":"test-password"}"#).unwrap();
    std::fs::write(
        &profile,
        r#"{"model":{"provider":"profile-provider","id":"profile-model"}}"#,
    )
    .unwrap();
    let mut command = Command::new(repo_queue_bin());
    command
        .env_clear()
        .env("HOME", &home)
        .env("REPO_QUEUE_BROKER_URL", &url)
        .env("REPO_QUEUE_TOKEN_FILE", &token)
        .env("OPENCODE_URL", &url)
        .env("OPENCODE_AUTH_FILE", &auth)
        .env("FLEET_AGENT_PROFILE", &profile)
        .env("FLEET_SESSION_ID", fleet)
        .env("OPENCODE_SESSION_ID", opencode)
        // By-id claims avoid unrelated automatic machine placement.
        .args(["claim", "--worker", "fixture", "--task", "42"]);
    if let Some(id) = explicit {
        command.args(["--session-id", id]);
    }
    if model {
        command.args([
            "--model-provider",
            "explicit-provider",
            "--model-id",
            "explicit-model",
        ]);
    }
    let output = command.output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let captured = server.join().unwrap();
    std::fs::remove_dir_all(home).unwrap();
    captured
}

#[test]
fn resolved_session_reaches_both_claim_and_model_lookup() {
    for (explicit, fleet, opencode, expected) in [
        (
            Some("ses_explicit"),
            "ses_fleet",
            "ses_opencode",
            "ses_explicit",
        ),
        (None, "ses_fleet", "ses_opencode", "ses_fleet"),
        (None, " \t", "ses_opencode", "ses_opencode"),
    ] {
        let (lookups, body) = claim(explicit, fleet, opencode, false, false);
        assert_eq!(body["session_id"], expected);
        assert_eq!(
            lookups,
            vec![format!("GET /api/session/{expected} HTTP/1.1")]
        );
        assert_eq!(body["model_provider"], "session-provider");
        assert_eq!(body["model_id"], "session-model");
        assert_eq!(body["model_variant"], "high");
    }
}

#[test]
fn explicit_model_skips_lookup_without_losing_session() {
    let (lookups, body) = claim(None, "ses_fleet", "ses_opencode", true, false);
    assert!(lookups.is_empty());
    assert_eq!(body["session_id"], "ses_fleet");
    assert_eq!(body["model_provider"], "explicit-provider");
    assert_eq!(body["model_id"], "explicit-model");
}

#[test]
fn missing_session_model_keeps_profile_fallback_and_claim() {
    let (lookups, body) = claim(None, "ses_fleet", "", false, true);
    assert_eq!(lookups.len(), 1);
    assert_eq!(body["session_id"], "ses_fleet");
    assert_eq!(body["model_provider"], "profile-provider");
    assert_eq!(body["model_id"], "profile-model");
    assert!(body.get("model_variant").is_none());
}

#[test]
fn blank_environment_keeps_claim_without_session() {
    let (lookups, body) = claim(None, " ", "\t", false, false);
    assert!(lookups.is_empty());
    assert!(body.get("session_id").is_none());
    assert_eq!(body["model_id"], "profile-model");
}
