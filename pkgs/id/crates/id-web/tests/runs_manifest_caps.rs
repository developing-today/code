//! Integration tests for `id_web::runs` (`GET /v1/apps/{app}/manifest`,
//! `POST /v1/runs` capability enforcement) and `id_web::remote_access`
//! header gating across `/v1/runs`, `/v1/apps/{app}/manifest`, `/v1/sessions`,
//! and `/v1/apps/{app}/assets/*`.
//!
//! Oracle: design #10392 §4.5/§4.7 and #21543 — unknown apps return 404,
//! missing required capabilities return 403 with `"code": "cap_denied"` and
//! never execute the command, `remote_access: None` fails closed for remote or
//! proxied requests (including missing `ConnectInfo` and extra proxy headers),
//! and valid `X-Id-Remote-Proof` tokens admit matching scopes once without
//! replay.

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode, header};
use ed25519_dalek::SigningKey;
use id_web::remote_access::{
    PolicyKey, REMOTE_PROOF_HEADER, RemoteAccessPolicy, RemoteProof, RemoteScope,
};
use id_web::runs::{ManifestCapabilities, RunApps, RunManifest, RunsConfig, runs_routes};
use tower::ServiceExt as _;

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn loopback() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 40000))
}

fn remote_addr() -> SocketAddr {
    SocketAddr::from(([203, 0, 113, 10], 40000))
}

fn policy_for(
    signing: &SigningKey,
    key_id: &str,
    scopes: BTreeSet<RemoteScope>,
) -> Arc<RemoteAccessPolicy> {
    Arc::new(RemoteAccessPolicy {
        keys: BTreeMap::from([(
            key_id.to_owned(),
            PolicyKey {
                verifying_key: signing.verifying_key().to_bytes(),
                scopes,
                expires_at: None,
            },
        )]),
        max_proof_ttl_secs: 300,
    })
}

fn apps_with_notes() -> RunApps {
    Arc::new(BTreeMap::from([(
        "notes".to_owned(),
        RunManifest {
            app: "notes".to_owned(),
            version: "1.0.0".to_owned(),
            client_side: Vec::new(),
            capabilities: ManifestCapabilities {
                required: vec!["fs.read".to_owned(), "net".to_owned()],
                optional: Vec::new(),
            },
            pages: Default::default(),
            transport: None,
            root: None,
        },
    )]))
}

fn make_request(
    method: &str,
    uri: &str,
    peer: Option<SocketAddr>,
    extra_headers: &[(&str, &str)],
    body: Option<serde_json::Value>,
) -> Result<Request<Body>, Box<dyn Error>> {
    let mut builder = Request::builder().method(method).uri(uri);
    for (k, v) in extra_headers {
        builder = builder.header(*k, *v);
    }
    let body = match body {
        Some(json) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(serde_json::to_vec(&json)?)
        }
        None => Body::empty(),
    };
    let mut req = builder.body(body)?;
    if let Some(addr) = peer {
        req.extensions_mut().insert(ConnectInfo(addr));
    }
    Ok(req)
}

async fn send(
    router: Router,
    req: Request<Body>,
) -> Result<(StatusCode, serde_json::Value), Box<dyn Error>> {
    let resp = router.oneshot(req).await?;
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await?;
    let json = serde_json::from_slice(&bytes).unwrap_or_else(|_| serde_json::json!({}));
    Ok((status, json))
}

#[tokio::test]
async fn real_packaged_app_manifests_serve_200_and_unknown_returns_404()
-> Result<(), Box<dyn Error>> {
    // Oracle: every valid pkgs/id/apps/*/app.toml manifest serves HTTP 200 with
    // matching app id via GET /v1/apps/{app}/manifest; unknown app returns 404.
    let apps_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps");
    let mut manifests = BTreeMap::new();
    for entry in std::fs::read_dir(&apps_dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let manifest_path = entry.path().join("app.toml");
        if !manifest_path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&manifest_path)?;
        let parsed: toml::Value = toml::from_str(&text)?;
        let app_table = parsed
            .get("app")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| format!("missing [app] in {}", manifest_path.display()))?;
        let id = app_table
            .get("id")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| format!("missing app.id in {}", manifest_path.display()))?;
        let version = app_table
            .get("version")
            .and_then(toml::Value::as_str)
            .unwrap_or("0.0.0");
        // Note: `id-web` does not depend on `id-cli`, so `root` is `None` here
        // and `manifest_document` skips `id_cli::app_manifest` asset loading.
        manifests.insert(
            id.to_owned(),
            RunManifest {
                app: id.to_owned(),
                version: version.to_owned(),
                client_side: Vec::new(),
                capabilities: ManifestCapabilities::default(),
                pages: Default::default(),
                transport: None,
                root: None,
            },
        );
    }
    assert!(
        manifests.len() >= 285,
        "expected at least 285 packaged apps, found {}",
        manifests.len()
    );

    let router: Router =
        runs_routes(RunsConfig::new(PathBuf::from("sh")).with_apps(Arc::new(manifests.clone())));
    for id in manifests.keys() {
        let req = make_request(
            "GET",
            &format!("/v1/apps/{id}/manifest"),
            Some(loopback()),
            &[],
            None,
        )?;
        let (status, body) = send(router.clone(), req).await?;
        assert_eq!(status, StatusCode::OK, "app {id} manifest failed: {body}");
        assert_eq!(body["app"], id.as_str(), "app {id} id mismatch");
    }

    let missing = make_request(
        "GET",
        "/v1/apps/no-such-app/manifest",
        Some(loopback()),
        &[],
        None,
    )?;
    let (status, _) = send(router, missing).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test]
async fn runs_refuses_missing_required_cap_with_cap_denied_and_never_spawns()
-> Result<(), Box<dyn Error>> {
    // Oracle: missing required capability "net" returns HTTP 403, code
    // "cap_denied", names "net", and leaves marker file absent; granting both
    // succeeds cleanly.
    let dir = tempfile::tempdir()?;
    let marker = dir.path().join("ran.marker");
    let script = format!("echo ran > '{}'", marker.display());
    let router: Router =
        runs_routes(RunsConfig::new(PathBuf::from("sh")).with_apps(apps_with_notes()));

    let denied_req = make_request(
        "POST",
        "/v1/runs",
        Some(loopback()),
        &[],
        Some(serde_json::json!({
            "app": "notes",
            "argv": ["-c", script],
            "client": { "kind": "web" },
            "capabilities": ["fs.read"]
        })),
    )?;
    let (status, body) = send(router.clone(), denied_req).await?;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "cap_denied", "{body}");
    let err_msg = body["error"].as_str().unwrap_or("");
    assert!(
        err_msg.contains("net"),
        "error must name missing cap: {err_msg}"
    );
    assert!(!marker.exists(), "refused run must never spawn command");

    let ok_req = make_request(
        "POST",
        "/v1/runs",
        Some(loopback()),
        &[],
        Some(serde_json::json!({
            "app": "notes",
            "argv": ["-c", format!("echo ran > '{}'; printf ok", marker.display())],
            "client": { "kind": "web" },
            "capabilities": ["fs.read", "net"]
        })),
    )?;
    let (status, body) = send(router, ok_req).await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(marker.exists(), "granted run must execute");
    Ok(())
}

#[tokio::test]
async fn remote_access_fails_closed_without_policy_and_enforces_proof_rules()
-> Result<(), Box<dyn Error>> {
    // Oracle: None policy refuses remote, missing ConnectInfo, and every
    // forwarding header (including x-forwarded-proto, true-client-ip,
    // fly-client-ip). With a policy, X-Id-Remote-Proof admits matching scope
    // once and rejects wrong scope, expired, future, inverted window, bad
    // signature, unknown key, replayed nonce, and newline key_id.
    let no_policy: Router =
        runs_routes(RunsConfig::new(PathBuf::from("sh")).with_apps(apps_with_notes()));
    for (peer, hdrs) in [
        (Some(remote_addr()), &[][..]),
        (None, &[][..]),
        (Some(loopback()), &[("x-forwarded-proto", "https")][..]),
        (Some(loopback()), &[("true-client-ip", "1.2.3.4")][..]),
        (Some(loopback()), &[("fly-client-ip", "1.2.3.4")][..]),
    ] {
        let req = make_request("GET", "/v1/apps/notes/manifest", peer, hdrs, None)?;
        let (status, body) = send(no_policy.clone(), req).await?;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "expected 403 for {peer:?} {hdrs:?}: {body}"
        );
        assert_eq!(body["code"], "no_policy_configured");
    }

    let signing = SigningKey::from_bytes(&[42u8; 32]);
    let other = SigningKey::from_bytes(&[43u8; 32]);
    let policy = policy_for(
        &signing,
        "ops",
        BTreeSet::from([RemoteScope::Runs, RemoteScope::Sessions]),
    );
    let router: Router = runs_routes(
        RunsConfig::new(PathBuf::from("sh"))
            .with_apps(apps_with_notes())
            .with_remote_access(policy),
    );
    let now = now_secs();

    // Valid runs-scoped proof admits /v1/apps/notes/manifest once...
    let valid_runs = RemoteProof::sign(
        &signing,
        "ops".to_owned(),
        BTreeSet::from([RemoteScope::Runs]),
        [1u8; 16],
        now,
        now + 120,
    )
    .encode_header()
    .ok_or("failed to encode proof")?;
    let ok = make_request(
        "GET",
        "/v1/apps/notes/manifest",
        Some(remote_addr()),
        &[(REMOTE_PROOF_HEADER, &valid_runs)],
        None,
    )?;
    let (status, _) = send(router.clone(), ok).await?;
    assert_eq!(status, StatusCode::OK);

    // ...and replaying the same nonce is rejected!
    let replay = make_request(
        "GET",
        "/v1/apps/notes/manifest",
        Some(remote_addr()),
        &[(REMOTE_PROOF_HEADER, &valid_runs)],
        None,
    )?;
    let (status, body) = send(router.clone(), replay).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "replayed_proof");

    // Wrong scope rejected on /v1/sessions (requires sessions) and on manifest (requires runs).
    let sessions_only = RemoteProof::sign(
        &signing,
        "ops".to_owned(),
        BTreeSet::from([RemoteScope::Sessions]),
        [2u8; 16],
        now,
        now + 120,
    )
    .encode_header()
    .ok_or("encode failed")?;
    let wrong_for_manifest = make_request(
        "GET",
        "/v1/apps/notes/manifest",
        Some(remote_addr()),
        &[(REMOTE_PROOF_HEADER, &sessions_only)],
        None,
    )?;
    let (status, body) = send(router.clone(), wrong_for_manifest).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "required_scope_missing");

    // Valid sessions-only proof creates a session remotely.
    let ok_session = make_request(
        "POST",
        "/v1/sessions",
        Some(remote_addr()),
        &[(REMOTE_PROOF_HEADER, &sessions_only)],
        None,
    )?;
    let (status, _) = send(router.clone(), ok_session).await?;
    assert_eq!(status, StatusCode::CREATED);

    // Expired, future, inverted window, bad signature, unknown key, newline key_id.
    let cases = vec![
        (
            "proof_expired",
            RemoteProof::sign(
                &signing,
                "ops".into(),
                BTreeSet::from([RemoteScope::Runs]),
                [3; 16],
                now - 300,
                now - 10,
            ),
        ),
        (
            "proof_not_yet_valid",
            RemoteProof::sign(
                &signing,
                "ops".into(),
                BTreeSet::from([RemoteScope::Runs]),
                [4; 16],
                now + 300,
                now + 360,
            ),
        ),
        (
            "invalid_window",
            RemoteProof::sign(
                &signing,
                "ops".into(),
                BTreeSet::from([RemoteScope::Runs]),
                [5; 16],
                now + 30,
                now + 10,
            ),
        ),
        (
            "bad_signature",
            RemoteProof::sign(
                &other,
                "ops".into(),
                BTreeSet::from([RemoteScope::Runs]),
                [6; 16],
                now,
                now + 120,
            ),
        ),
        (
            "unknown_key",
            RemoteProof::sign(
                &signing,
                "ghost".into(),
                BTreeSet::from([RemoteScope::Runs]),
                [7; 16],
                now,
                now + 120,
            ),
        ),
    ];
    for (expected_code, proof) in cases {
        let header_val = proof.encode_header().ok_or("encode failed")?;
        let req = make_request(
            "GET",
            "/v1/apps/notes/manifest",
            Some(remote_addr()),
            &[(REMOTE_PROOF_HEADER, &header_val)],
            None,
        )?;
        let (status, body) = send(router.clone(), req).await?;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "expected 403 for {expected_code}: {body}"
        );
        assert_eq!(body["code"], expected_code, "{body}");
    }

    // Newline key_id rejected cleanly by strict header decoder.
    let nl_hdr = RemoteProof::sign(
        &signing,
        "ops\nevil".into(),
        BTreeSet::from([RemoteScope::Runs]),
        [8; 16],
        now,
        now + 120,
    )
    .encode_header()
    .ok_or("encode failed")?;
    let nl_req = make_request(
        "GET",
        "/v1/apps/notes/manifest",
        Some(remote_addr()),
        &[(REMOTE_PROOF_HEADER, &nl_hdr)],
        None,
    )?;
    let (status, body) = send(router.clone(), nl_req).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "malformed_proof");

    // Duplicate X-Id-Remote-Proof headers must be rejected to avoid smuggling.
    let dup_req = make_request(
        "GET",
        "/v1/apps/notes/manifest",
        Some(remote_addr()),
        &[
            (REMOTE_PROOF_HEADER, &valid_runs),
            (REMOTE_PROOF_HEADER, &sessions_only),
        ],
        None,
    )?;
    let (status, body) = send(router.clone(), dup_req).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "malformed_proof");

    // Presentation asset route (presentation::app_manifest) also fails closed without proof.
    let asset_req = make_request(
        "GET",
        "/v1/apps/notes/assets/index.html",
        Some(remote_addr()),
        &[],
        None,
    )?;
    let (status, body) = send(router, asset_req).await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "no_proof_presented");
    Ok(())
}

#[tokio::test]
async fn runs_only_proof_cannot_create_or_attach_session_runs() -> Result<(), Box<dyn Error>> {
    // Oracle (MED-1): a RemoteScope::Runs-only proof must receive 403
    // required_scope_missing on POST /v1/runs whenever the request names a
    // session, uses stdin.mode="session", or enters start_session_run
    // (SSE + stdin.mode="body"), while non-session runs, dual-scope proofs
    // (consuming one replay slot), and loopback callers succeed.
    let signing = SigningKey::from_bytes(&[55u8; 32]);
    let policy = policy_for(
        &signing,
        "ops",
        BTreeSet::from([RemoteScope::Runs, RemoteScope::Sessions]),
    );
    let router: Router = runs_routes(
        RunsConfig::new(PathBuf::from("sh"))
            .with_apps(apps_with_notes())
            .with_remote_access(policy),
    );
    let now = now_secs();

    let mint = |scopes: BTreeSet<RemoteScope>, nonce: u8| -> Result<String, Box<dyn Error>> {
        RemoteProof::sign(
            &signing,
            "ops".to_owned(),
            scopes,
            [nonce; 16],
            now,
            now + 120,
        )
        .encode_header()
        .ok_or_else(|| "encode failed".into())
    };

    let cases = [
        (
            "named_session_with_sse",
            1_u8,
            true,
            serde_json::json!({
                "app": "notes",
                "argv": ["-c", "printf hi"],
                "client": { "kind": "web" },
                "capabilities": ["fs.read", "net"],
                "session": "missing-session-id"
            }),
        ),
        (
            "named_session_without_sse",
            2_u8,
            false,
            serde_json::json!({
                "app": "notes",
                "argv": ["-c", "printf hi"],
                "client": { "kind": "web" },
                "capabilities": ["fs.read", "net"],
                "session": "missing-session-id"
            }),
        ),
        (
            "stdin_session_mode",
            3_u8,
            true,
            serde_json::json!({
                "app": "notes",
                "argv": ["-c", "cat"],
                "client": { "kind": "web" },
                "capabilities": ["fs.read", "net"],
                "stdin": { "mode": "session" }
            }),
        ),
        (
            "sse_with_body_stdin",
            4_u8,
            true,
            serde_json::json!({
                "app": "notes",
                "argv": ["-c", "cat"],
                "client": { "kind": "web" },
                "capabilities": ["fs.read", "net"],
                "stdin": { "mode": "body", "data": "hello" }
            }),
        ),
    ];

    for (label, nonce, sse, body) in cases {
        let proof = mint(BTreeSet::from([RemoteScope::Runs]), nonce)?;
        let mut hdrs = vec![(REMOTE_PROOF_HEADER, proof.as_str())];
        if sse {
            hdrs.push(("accept", "text/event-stream"));
        }
        let req = make_request("POST", "/v1/runs", Some(remote_addr()), &hdrs, Some(body))?;
        let (status, resp) = send(router.clone(), req).await?;
        assert_eq!(status, StatusCode::FORBIDDEN, "{label}: {resp}");
        assert_eq!(resp["code"], "required_scope_missing", "{label}: {resp}");
    }

    // Non-session run with Runs-only proof succeeds.
    let runs_ok_proof = mint(BTreeSet::from([RemoteScope::Runs]), 10)?;
    let req = make_request(
        "POST",
        "/v1/runs",
        Some(remote_addr()),
        &[(REMOTE_PROOF_HEADER, runs_ok_proof.as_str())],
        Some(serde_json::json!({
            "app": "notes",
            "argv": ["-c", "printf ok"],
            "client": { "kind": "web" },
            "capabilities": ["fs.read", "net"]
        })),
    )?;
    let (status, _) = send(router.clone(), req).await?;
    assert_eq!(status, StatusCode::OK);

    // Proof with both Runs and Sessions succeeds on SSE + body stdin (consuming one replay slot).
    let both_proof = mint(
        BTreeSet::from([RemoteScope::Runs, RemoteScope::Sessions]),
        11,
    )?;
    let req = make_request(
        "POST",
        "/v1/runs",
        Some(remote_addr()),
        &[
            (REMOTE_PROOF_HEADER, both_proof.as_str()),
            ("accept", "text/event-stream"),
        ],
        Some(serde_json::json!({
            "app": "notes",
            "argv": ["-c", "cat"],
            "client": { "kind": "web" },
            "capabilities": ["fs.read", "net"],
            "stdin": { "mode": "body", "data": "hello" }
        })),
    )?;
    let resp = router.clone().oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);

    // Loopback caller still works without any proof.
    let req = make_request(
        "POST",
        "/v1/runs",
        Some(loopback()),
        &[("accept", "text/event-stream")],
        Some(serde_json::json!({
            "app": "notes",
            "argv": ["-c", "cat"],
            "client": { "kind": "web" },
            "capabilities": ["fs.read", "net"],
            "stdin": { "mode": "body", "data": "hello" }
        })),
    )?;
    let resp = router.oneshot(req).await?;
    assert_eq!(resp.status(), StatusCode::OK);
    Ok(())
}
