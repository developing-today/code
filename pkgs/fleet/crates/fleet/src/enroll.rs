//! `fleet enroll` — unified 4-method enrollment for both hosts and MCP clients.
//!
//! Supported modes (strict CLI argument validation — unknown flags exit 2):
//!   1. `--device` (default): RFC 8628 device code + ISO 18004 terminal QR for PM APK
//!   2. `--browser`: OAuth 2.1 + PKCE S256 with dynamic registration & `127.0.0.1:0` loopback
//!   3. `--client-id <id> --client-secret-env <VAR>` (or `--client-secret-stdin`)
//!   4. `--link-url <url>` or `--slug <slug>`: redeem temporary enrollment shortlink
//!
//! Credentials are persisted atomically to a `0600` JSON file (parent dir `0700`)
//! and raw secrets (`client_secret`, `access_token`, `refresh_token`) are NEVER
//! printed to stdout, stderr, or error diagnostics.

use std::collections::BTreeSet;
use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value, json};
use sha2::Digest as _;

use crate::host_creds::{
    self, CheckinParams, HostAuth, build_http_agent, default_credentials_path,
    detect_local_capabilities, host_checkin, http_request, load_credentials,
    resolve_or_create_instance_id, save_credentials, system_hostname, unix_now_secs,
    utc_now_rfc3339,
};
use crate::qr::render_terminal_qr;

pub const DEFAULT_MCPX_ORIGIN: &str = host_creds::DEFAULT_MCPX_ORIGIN;
pub const DEFAULT_FLEET_HOSTED_ORIGIN: &str = host_creds::DEFAULT_FLEET_HOSTED_ORIGIN;
pub const DEFAULT_SCOPE: &str = "mcpx";
pub const DEFAULT_TIMEOUT_SEC: u64 = 600;
pub const EXIT_OK: i32 = 0;
pub const EXIT_ERR: i32 = 1;
pub const EXIT_USAGE: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnrollMode {
    Device,
    Browser,
    ManualClient {
        client_id: String,
        secret_env: Option<String>,
        secret_stdin: bool,
    },
    Shortlink {
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnrollArgs {
    pub kind: String,
    pub hostname: Option<String>,
    pub pools: Vec<String>,
    pub capabilities: Vec<String>,
    pub disallow_extra_capabilities: bool,
    pub mode: EnrollMode,
    pub dry_run: bool,
    pub no_open: bool,
    pub scope: Option<String>,
    pub timeout_sec: u64,
    pub credentials_out: Option<PathBuf>,
    pub mcpx_origin: String,
    pub hosted_origin: String,
    pub hosted_origin_explicit: bool,
}

pub const USAGE: &str = "\
Usage: fleet enroll [options]

Enroll a host or MCP client using one of 4 methods:
  (default) / --device                  RFC 8628 device code + ISO 18004 terminal QR code
  --browser                             OAuth 2.1 + PKCE browser login with localhost callback
  --client-id ID --client-secret-env V  Manual client ID & secret (for containers/CI)
  --link-url URL | --slug SLUG          Redeem preconfigured temporary shortlink

Options:
  --host | --client | --kind host|client   Enrollment target kind (default: host)
  --hostname NAME                          Explicit hostname (default: system hostname)
  --pool POOL                              Auto-enroll pool (repeatable)
  --pools CSV                              Comma-separated auto-enroll pools
  --capability CAP                         Expected host capability (repeatable)
  --capabilities CSV                       Comma-separated expected host capabilities
  --disallow-extra-capabilities            Refuse extra capabilities beyond expected set
  --scope SCOPE                            OAuth scope override (default: mcpx)
  --credentials-out PATH                   Override 0600 credentials JSON output path
  --mcpx-origin URL | --mcpx-url URL       Override MCPX origin
  --hosted-origin URL | --hosted-url URL   Override fleet-hosted origin
  --no-open                                Print browser authorize URL without opening browser
  --timeout-sec N                          Timeout in seconds for device/browser approval (default: 600)
  --dry-run                                Print parsed plan without network calls
  -h, --help                               Show this help
";

/// Normalize a shortlink URL so `/e/<slug>` automatically appends `/redeem`,
/// while URLs already ending in `/redeem` stay unchanged.
pub fn normalize_shortlink_redeem_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.ends_with("/redeem") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/redeem")
    }
}

fn push_csv(target: &mut Vec<String>, csv: &str) {
    for part in csv.split(',') {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            target.push(trimmed.to_string());
        }
    }
}

/// Parse `fleet enroll` arguments strictly: unknown flags return Err (exit 2).
pub fn parse_args(args: &[String]) -> Result<EnrollArgs, String> {
    let mut kind = "host".to_string();
    let mut hostname: Option<String> = None;
    let mut pools: Vec<String> = Vec::new();
    let mut capabilities: Vec<String> = Vec::new();
    let mut disallow_extra_capabilities = false;
    let mut dry_run = false;
    let mut no_open = false;
    let mut scope: Option<String> = None;
    let mut timeout_sec = DEFAULT_TIMEOUT_SEC;
    let mut credentials_out: Option<PathBuf> = None;
    let mut mcpx_origin = DEFAULT_MCPX_ORIGIN.to_string();
    let mut hosted_origin = DEFAULT_FLEET_HOSTED_ORIGIN.to_string();
    let mut hosted_origin_explicit = false;

    let mut want_browser = false;
    let mut want_device = false;
    let mut client_id: Option<String> = None;
    let mut secret_env: Option<String> = None;
    let mut secret_stdin = false;
    let mut link_url: Option<String> = None;
    let mut slug: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--host" => kind = "host".to_string(),
            "--client" => kind = "client".to_string(),
            "--kind" => {
                i += 1;
                let v = args.get(i).ok_or("--kind requires host or client")?;
                if v != "host" && v != "client" {
                    return Err(format!("invalid --kind '{v}' (expected host or client)"));
                }
                kind = v.clone();
            }
            "--hostname" => {
                i += 1;
                hostname = Some(args.get(i).ok_or("--hostname requires a value")?.clone());
            }
            "--pool" => {
                i += 1;
                pools.push(args.get(i).ok_or("--pool requires a value")?.clone());
            }
            "--pools" => {
                i += 1;
                let csv = args.get(i).ok_or("--pools requires a CSV value")?;
                push_csv(&mut pools, csv);
            }
            "--capability" => {
                i += 1;
                capabilities.push(args.get(i).ok_or("--capability requires a value")?.clone());
            }
            "--capabilities" => {
                i += 1;
                let csv = args.get(i).ok_or("--capabilities requires a CSV value")?;
                push_csv(&mut capabilities, csv);
            }
            "--disallow-extra-capabilities" => disallow_extra_capabilities = true,
            "--device" => want_device = true,
            "--browser" => want_browser = true,
            "--client-id" => {
                i += 1;
                client_id = Some(args.get(i).ok_or("--client-id requires a value")?.clone());
            }
            "--client-secret-env" => {
                i += 1;
                secret_env = Some(
                    args.get(i)
                        .ok_or("--client-secret-env requires a variable name")?
                        .clone(),
                );
            }
            "--client-secret-stdin" => secret_stdin = true,
            "--link-url" => {
                i += 1;
                link_url = Some(args.get(i).ok_or("--link-url requires a URL")?.clone());
            }
            "--slug" => {
                i += 1;
                slug = Some(args.get(i).ok_or("--slug requires a slug")?.clone());
            }
            "--mcpx-origin" | "--mcpx-url" => {
                i += 1;
                mcpx_origin = args.get(i).ok_or("--mcpx-url requires a URL")?.clone();
            }
            "--hosted-origin" | "--hosted-url" => {
                i += 1;
                hosted_origin = args.get(i).ok_or("--hosted-url requires a URL")?.clone();
                hosted_origin_explicit = true;
            }
            "--credentials-out" => {
                i += 1;
                credentials_out = Some(PathBuf::from(
                    args.get(i).ok_or("--credentials-out requires a path")?,
                ));
            }
            "--scope" => {
                i += 1;
                scope = Some(args.get(i).ok_or("--scope requires a value")?.clone());
            }
            "--no-open" => no_open = true,
            "--timeout-sec" => {
                i += 1;
                let raw = args.get(i).ok_or("--timeout-sec requires an integer")?;
                timeout_sec = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --timeout-sec '{raw}'"))?;
                if timeout_sec == 0 {
                    return Err("--timeout-sec must be >= 1".into());
                }
            }
            "--dry-run" => dry_run = true,
            unknown => return Err(format!("unknown option: {unknown}")),
        }
        i += 1;
    }

    let mode = if let Some(u) = link_url {
        EnrollMode::Shortlink {
            url: normalize_shortlink_redeem_url(&u),
        }
    } else if let Some(s) = slug {
        EnrollMode::Shortlink {
            url: format!("{}/e/{s}/redeem", mcpx_origin.trim_end_matches('/')),
        }
    } else if let Some(cid) = client_id {
        if secret_env.is_none() && !secret_stdin {
            return Err(
                "--client-id requires --client-secret-env <VAR> or --client-secret-stdin".into(),
            );
        }
        EnrollMode::ManualClient {
            client_id: cid,
            secret_env,
            secret_stdin,
        }
    } else if want_browser {
        EnrollMode::Browser
    } else {
        let _ = want_device;
        EnrollMode::Device
    };

    Ok(EnrollArgs {
        kind,
        hostname,
        pools,
        capabilities,
        disallow_extra_capabilities,
        mode,
        dry_run,
        no_open,
        scope,
        timeout_sec,
        credentials_out,
        mcpx_origin,
        hosted_origin,
        hosted_origin_explicit,
    })
}

/// Generate a cryptographically random RFC 7636 PKCE verifier (32 random bytes -> 43 base64url chars)
/// and its S256 challenge `base64url(SHA256(verifier))`.
pub fn generate_pkce_pair() -> Result<(String, String), String> {
    let mut entropy = [0u8; 32];
    getrandom::fill(&mut entropy).map_err(|e| format!("OS RNG failure generating PKCE: {e}"))?;
    let verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(entropy);
    let challenge = compute_pkce_s256(&verifier);
    Ok((verifier, challenge))
}

/// Compute RFC 7636 PKCE `S256` code challenge: `BASE64URL-ENCODE(SHA256(ASCII(code_verifier)))`.
pub fn compute_pkce_s256(verifier: &str) -> String {
    let digest = sha2::Sha256::digest(verifier.as_bytes());
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest)
}

fn generate_random_state() -> Result<String, String> {
    let mut entropy = [0u8; 24];
    getrandom::fill(&mut entropy).map_err(|e| format!("OS RNG failure generating state: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(entropy))
}

fn mcpx_resource_uri(mcpx_origin: &str) -> String {
    format!("{}/mcp", mcpx_origin.trim_end_matches('/'))
}

fn form_encode(pairs: &[(&str, &str)]) -> String {
    let mut ser = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        ser.append_pair(k, v);
    }
    ser.finish()
}

fn merge_unique_strings(a: &[String], b: &[String]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for s in a.iter().chain(b.iter()) {
        let t = s.trim();
        if !t.is_empty() {
            set.insert(t.to_string());
        }
    }
    set.into_iter().collect()
}

fn open_browser_best_effort(url: &str) {
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(target_os = "windows")]
    let cmd = "start";
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let cmd = "xdg-open";

    let _ = Command::new(cmd)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn build_credentials_record(
    mode: &str,
    kind: &str,
    hostname: &str,
    instance_id: &str,
    mcpx_origin: &str,
    hosted_origin: &str,
    client_id: Option<&str>,
    client_secret: Option<&str>,
    token_resp: Option<&Value>,
    expected_capabilities: &[String],
    disallow_extra_capabilities: bool,
    auto_pools: &[String],
    override_expires_at: Option<u64>,
    override_scope: Option<&str>,
) -> Value {
    let now = unix_now_secs();
    let access_token = token_resp
        .and_then(|v| v.get("access_token"))
        .and_then(Value::as_str);
    let refresh_token = token_resp
        .and_then(|v| v.get("refresh_token"))
        .and_then(Value::as_str);
    let token_type = token_resp
        .and_then(|v| v.get("token_type"))
        .and_then(Value::as_str)
        .unwrap_or("Bearer");
    let expires_at = override_expires_at.or_else(|| {
        token_resp
            .and_then(|v| v.get("expires_in"))
            .and_then(Value::as_u64)
            .map(|secs| now.saturating_add(secs))
    });
    let agent_id = token_resp
        .and_then(|v| v.get("agent_id"))
        .and_then(Value::as_str);
    let scope = token_resp
        .and_then(|v| v.get("scope"))
        .and_then(Value::as_str)
        .or(override_scope);

    let mut obj = serde_json::Map::new();
    obj.insert("version".into(), json!(1));
    obj.insert("kind".into(), json!(kind));
    obj.insert("mode".into(), json!(mode));
    obj.insert("hostname".into(), json!(hostname));
    obj.insert("instance_id".into(), json!(instance_id));
    obj.insert("mcpx_origin".into(), json!(mcpx_origin));
    obj.insert("hosted_origin".into(), json!(hosted_origin));
    if let Some(cid) = client_id {
        obj.insert("client_id".into(), json!(cid));
    }
    if let Some(csec) = client_secret {
        obj.insert("client_secret".into(), json!(csec));
    }
    if let Some(at) = access_token {
        obj.insert("access_token".into(), json!(at));
    }
    if let Some(rt) = refresh_token {
        obj.insert("refresh_token".into(), json!(rt));
    }
    obj.insert("token_type".into(), json!(token_type));
    if let Some(exp) = expires_at {
        obj.insert("expires_at".into(), json!(exp));
    }
    if let Some(aid) = agent_id {
        obj.insert("agent_id".into(), json!(aid));
    }
    if let Some(sc) = scope {
        obj.insert("scope".into(), json!(sc));
    }
    obj.insert("expected_capabilities".into(), json!(expected_capabilities));
    obj.insert(
        "disallow_extra_capabilities".into(),
        json!(disallow_extra_capabilities),
    );
    obj.insert("auto_pools".into(), json!(auto_pools));
    obj.insert("enrolled_at".into(), json!(utc_now_rfc3339()));
    Value::Object(obj)
}

/// Complete host checkin after saving credentials, persisting any assigned `host.host_id`
/// back into the `0600` credentials file.
fn maybe_checkin_and_update_creds(
    agent: &ureq::Agent,
    creds_path: &Path,
    creds: &mut Value,
    kind: &str,
    hosted_origin: &str,
    hostname: &str,
    instance_id: &str,
    expected_capabilities: &[String],
    disallow_extra_capabilities: bool,
    auto_pools: &[String],
) -> Result<Option<Value>, String> {
    if kind != "host" {
        return Ok(None);
    }
    let auth = HostAuth::from_env_and_creds(Some(creds));
    let detected = detect_local_capabilities();
    let reported_caps = merge_unique_strings(&detected, expected_capabilities);
    let resp = host_checkin(
        agent,
        hosted_origin,
        "auto",
        &auth,
        &CheckinParams {
            host_id: None,
            hostname,
            instance_id,
            status: "online",
            capabilities: &reported_caps,
            expected_capabilities,
            disallow_extra_capabilities,
            auto_pools,
        },
    )?;

    if let Some(host_id) = resp
        .get("host")
        .and_then(|h| h.get("host_id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        && let Some(map) = creds.as_object_mut()
    {
        map.insert("host_id".into(), json!(host_id));
        save_credentials(creds_path, creds)?;
    }
    Ok(Some(resp))
}

fn sanitized_summary(
    mode: &str,
    creds_path: &Path,
    creds: &Value,
    checkin: Option<&Value>,
    extra: Value,
) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("ok".into(), json!(true));
    out.insert("mode".into(), json!(mode));
    out.insert("kind".into(), creds["kind"].clone());
    out.insert("hostname".into(), creds["hostname"].clone());
    if let Some(hid) = creds.get("host_id") {
        out.insert("host_id".into(), hid.clone());
    }
    if let Some(cid) = creds.get("client_id") {
        out.insert("client_id".into(), cid.clone());
    }
    if let Some(aid) = creds.get("agent_id") {
        out.insert("agent_id".into(), aid.clone());
    }
    if let Some(sc) = creds.get("scope") {
        out.insert("scope".into(), sc.clone());
    }
    if let Some(exp) = creds.get("expires_at") {
        out.insert("expires_at".into(), exp.clone());
    }
    out.insert(
        "credentials_path".into(),
        json!(creds_path.display().to_string()),
    );
    out.insert(
        "has_access_token".into(),
        json!(creds.get("access_token").and_then(Value::as_str).is_some()),
    );
    out.insert(
        "has_client_secret".into(),
        json!(creds.get("client_secret").and_then(Value::as_str).is_some()),
    );
    if let Some(ci) = checkin {
        out.insert(
            "checkin".into(),
            json!({
                "ok": ci.get("ok").and_then(Value::as_bool).unwrap_or(true),
                "host_id": ci.get("host").and_then(|h| h.get("host_id")),
                "created": ci.get("created"),
                "deduplicated": ci.get("deduplicated"),
                "enrolled_pools": ci.get("enrolled_pools"),
                "skipped_pools": ci.get("skipped_pools"),
                "warnings": ci.get("warnings"),
            }),
        );
    }
    if let Some(map) = extra.as_object() {
        for (k, v) in map {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

/// Mode 1: RFC 8628 Device Authorization + ISO 18004 QR + Token Polling.
fn execute_device_flow<F>(
    parsed: &EnrollArgs,
    hostname: &str,
    creds_path: &Path,
    mut sleep_fn: F,
) -> Result<Value, String>
where
    F: FnMut(Duration),
{
    let agent = build_http_agent(Duration::from_secs(30));
    let mcpx_base = parsed.mcpx_origin.trim_end_matches('/');
    let device_url = format!("{mcpx_base}/oauth/device_authorization");
    let token_url = format!("{mcpx_base}/token");
    let scope = parsed.scope.as_deref().unwrap_or(DEFAULT_SCOPE);
    let client_id = "fleet-cli";
    let is_host = parsed.kind == "host";

    // CRITICAL: send host capabilities in `expected_capabilities` (NEVER `capabilities`!)
    // and send JSON so device-auth.ts parses booleans & arrays cleanly.
    let mut auth_body = serde_json::Map::new();
    auth_body.insert("client_id".into(), json!(client_id));
    auth_body.insert("resource".into(), json!(mcpx_resource_uri(mcpx_base)));
    auth_body.insert("scope".into(), json!(scope));
    auth_body.insert("seat".into(), json!(hostname));
    auth_body.insert("enrollment_kind".into(), json!(parsed.kind));
    auth_body.insert("hostname".into(), json!(hostname));
    auth_body.insert("allow_as_host".into(), json!(is_host));
    auth_body.insert("prefer_pm_uri".into(), json!(is_host));
    if !parsed.capabilities.is_empty() {
        auth_body.insert("expected_capabilities".into(), json!(parsed.capabilities));
    }
    if parsed.disallow_extra_capabilities {
        auth_body.insert("disallow_extra_capabilities".into(), json!(true));
    }
    if !parsed.pools.is_empty() {
        auth_body.insert("auto_pools".into(), json!(parsed.pools));
    }

    let headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    let (status, resp_text) = http_request(
        &agent,
        "POST",
        &device_url,
        &headers,
        Some(&Value::Object(auth_body).to_string()),
    )?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "device authorization request failed (HTTP {status}): {}",
            &resp_text[..resp_text.len().min(300)]
        ));
    }
    let auth_resp: Value = serde_json::from_str(&resp_text)
        .map_err(|e| format!("invalid device authorization JSON: {e}"))?;

    let device_code = auth_resp
        .get("device_code")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("device authorization response missing device_code")?
        .to_string();
    let user_code = auth_resp
        .get("user_code")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("device authorization response missing user_code")?
        .to_string();
    let verify_complete = auth_resp
        .get("verification_uri_complete")
        .and_then(Value::as_str)
        .or_else(|| {
            auth_resp
                .get("pm_verification_uri_complete")
                .and_then(Value::as_str)
        })
        .or_else(|| auth_resp.get("verification_uri").and_then(Value::as_str))
        .ok_or("device authorization response missing verification_uri")?
        .to_string();
    let expires_in = auth_resp
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(600);
    let mut interval_secs = auth_resp
        .get("interval")
        .and_then(Value::as_u64)
        .unwrap_or(5);

    eprintln!("Device enrollment ({}) for host '{hostname}'", parsed.kind);
    eprintln!("User code: {user_code}");
    eprintln!("Open or scan QR code with your phone camera (opens PM APK):");
    eprintln!("{verify_complete}");
    eprint!("{}", render_terminal_qr(&verify_complete));

    let poll_timeout = Duration::from_secs(parsed.timeout_sec.min(expires_in.max(1)));
    let deadline = Instant::now() + poll_timeout;
    let form_body = form_encode(&[
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("device_code", &device_code),
        ("client_id", client_id),
    ]);
    let form_headers = vec![(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];

    let token_resp: Value = loop {
        let (poll_status, poll_text) =
            http_request(&agent, "POST", &token_url, &form_headers, Some(&form_body))?;
        if (200..300).contains(&poll_status) {
            let parsed_tok: Value = serde_json::from_str(&poll_text)
                .map_err(|e| format!("invalid token response JSON: {e}"))?;
            if parsed_tok
                .get("access_token")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .is_none()
            {
                return Err("device token response missing access_token".into());
            }
            break parsed_tok;
        }

        let err_code = serde_json::from_str::<Value>(&poll_text)
            .ok()
            .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_default();

        match err_code.as_str() {
            "authorization_pending" => {}
            "slow_down" => {
                interval_secs = interval_secs.saturating_add(5);
            }
            "expired_token" => return Err("device authorization expired (expired_token)".into()),
            "access_denied" => return Err("device authorization denied (access_denied)".into()),
            "invalid_grant" => {
                return Err(
                    "device authorization grant invalid or already used (invalid_grant)".into(),
                );
            }
            _ => {
                return Err(format!(
                    "device token poll failed (HTTP {poll_status}, error={err_code}): {}",
                    &poll_text[..poll_text.len().min(300)]
                ));
            }
        }

        let now = Instant::now();
        if now >= deadline {
            return Err("device authorization timed out waiting for approval".into());
        }
        let wait = Duration::from_secs(interval_secs).min(deadline.saturating_duration_since(now));
        sleep_fn(wait);
    };

    let existing = load_credentials(creds_path).ok();
    let instance_id = resolve_or_create_instance_id(existing.as_ref());
    let mut creds = build_credentials_record(
        "device",
        &parsed.kind,
        hostname,
        &instance_id,
        mcpx_base,
        parsed.hosted_origin.trim_end_matches('/'),
        Some(client_id),
        None,
        Some(&token_resp),
        &parsed.capabilities,
        parsed.disallow_extra_capabilities,
        &parsed.pools,
        None,
        Some(scope),
    );
    save_credentials(creds_path, &creds)?;

    let checkin = maybe_checkin_and_update_creds(
        &agent,
        creds_path,
        &mut creds,
        &parsed.kind,
        &parsed.hosted_origin,
        hostname,
        &instance_id,
        &parsed.capabilities,
        parsed.disallow_extra_capabilities,
        &parsed.pools,
    )?;

    Ok(sanitized_summary(
        "device",
        creds_path,
        &creds,
        checkin.as_ref(),
        json!({
            "user_code": user_code,
            "verification_uri_complete": verify_complete,
        }),
    ))
}

/// Wait on loopback `TcpListener` for `GET /callback?code=...&state=...` until `timeout`.
fn wait_for_oauth_callback(
    listener: &TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<String, String> {
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("failed configuring loopback listener: {e}"))?;
    let deadline = Instant::now() + timeout;

    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

                let mut reader = BufReader::new(&stream);
                let mut request_line = String::new();
                if reader.read_line(&mut request_line).is_err() || request_line.is_empty() {
                    continue;
                }
                // Drain headers.
                loop {
                    let mut hdr = String::new();
                    match reader.read_line(&mut hdr) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if hdr == "\r\n" || hdr == "\n" => break,
                        Ok(_) => {}
                    }
                }
                drop(reader);

                let target = request_line.split_whitespace().nth(1).unwrap_or("/");
                let parsed_url = match url::Url::parse(&format!("http://127.0.0.1{target}")) {
                    Ok(u) => u,
                    Err(_) => {
                        let _ = write_http_html(
                            &mut stream,
                            "400 Bad Request",
                            "<h1>Invalid callback request</h1>",
                        );
                        continue;
                    }
                };
                if parsed_url.path() != "/callback" {
                    let _ = write_http_html(&mut stream, "404 Not Found", "<h1>Not Found</h1>");
                    continue;
                }

                let mut code: Option<String> = None;
                let mut state: Option<String> = None;
                let mut err: Option<String> = None;
                let mut err_desc: Option<String> = None;
                for (k, v) in parsed_url.query_pairs() {
                    match k.as_ref() {
                        "code" => code = Some(v.into_owned()),
                        "state" => state = Some(v.into_owned()),
                        "error" => err = Some(v.into_owned()),
                        "error_description" => err_desc = Some(v.into_owned()),
                        _ => {}
                    }
                }

                if state.as_deref() != Some(expected_state) {
                    let _ = write_http_html(
                        &mut stream,
                        "400 Bad Request",
                        "<h1>Enrollment rejected</h1><p>OAuth state mismatch.</p>",
                    );
                    return Err("OAuth callback state mismatch".into());
                }
                if let Some(error_code) = err {
                    let _ = write_http_html(
                        &mut stream,
                        "400 Bad Request",
                        "<h1>Enrollment denied</h1><p>You may close this tab.</p>",
                    );
                    let detail = err_desc.unwrap_or_default();
                    return Err(format!(
                        "OAuth browser authorization failed: {error_code} {detail}"
                    )
                    .trim()
                    .to_string());
                }
                let Some(auth_code) = code.filter(|s| !s.is_empty()) else {
                    let _ = write_http_html(
                        &mut stream,
                        "400 Bad Request",
                        "<h1>Missing authorization code</h1>",
                    );
                    return Err("OAuth callback missing code parameter".into());
                };

                let _ = write_http_html(
                    &mut stream,
                    "200 OK",
                    "<!doctype html><html><body><h1>Fleet enrollment complete</h1><p>You may close this tab and return to your terminal.</p></body></html>",
                );
                return Ok(auth_code);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err("timed out waiting for OAuth browser callback".into());
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                return Err(format!("loopback callback accept error: {e}"));
            }
        }
    }
}

fn write_http_html(stream: &mut impl Write, status: &str, body: &str) -> std::io::Result<()> {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

/// Mode 2: OAuth 2.1 + PKCE S256 Browser Login with Dynamic Registration + Loopback Callback.
fn execute_browser_flow<F>(
    parsed: &EnrollArgs,
    hostname: &str,
    creds_path: &Path,
    on_authorize_url: F,
) -> Result<Value, String>
where
    F: FnOnce(&str),
{
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("failed binding loopback callback listener: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("failed reading loopback port: {e}"))?
        .port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");

    let (code_verifier, code_challenge) = generate_pkce_pair()?;
    let state = generate_random_state()?;

    let agent = build_http_agent(Duration::from_secs(30));
    let mcpx_base = parsed.mcpx_origin.trim_end_matches('/');
    let register_url = format!("{mcpx_base}/register");
    let token_url = format!("{mcpx_base}/token");
    let scope = parsed.scope.as_deref().unwrap_or(DEFAULT_SCOPE);
    let resource = mcpx_resource_uri(mcpx_base);

    let reg_body = json!({
        "client_name": format!("fleet-cli ({hostname})"),
        "redirect_uris": [&redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    let json_headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    let (reg_status, reg_text) = http_request(
        &agent,
        "POST",
        &register_url,
        &json_headers,
        Some(&reg_body.to_string()),
    )?;
    if !(200..300).contains(&reg_status) {
        return Err(format!(
            "dynamic client registration failed (HTTP {reg_status}): {}",
            &reg_text[..reg_text.len().min(300)]
        ));
    }
    let reg_resp: Value = serde_json::from_str(&reg_text)
        .map_err(|e| format!("invalid /register response JSON: {e}"))?;
    let client_id = reg_resp
        .get("client_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("/register response missing client_id")?
        .to_string();

    let mut auth_url = url::Url::parse(&format!("{mcpx_base}/authorize"))
        .map_err(|e| format!("invalid MCPX authorize URL: {e}"))?;
    {
        let mut qp = auth_url.query_pairs_mut();
        qp.append_pair("response_type", "code");
        qp.append_pair("client_id", &client_id);
        qp.append_pair("redirect_uri", &redirect_uri);
        qp.append_pair("code_challenge", &code_challenge);
        qp.append_pair("code_challenge_method", "S256");
        qp.append_pair("state", &state);
        qp.append_pair("resource", &resource);
        qp.append_pair("scope", scope);
        qp.append_pair("seat", hostname);
        qp.append_pair("enrollment_kind", &parsed.kind);
        qp.append_pair("hostname", hostname);
        if parsed.kind == "host" {
            qp.append_pair("allow_as_host", "true");
        }
        if !parsed.capabilities.is_empty() {
            qp.append_pair("expected_capabilities", &parsed.capabilities.join(","));
        }
        if parsed.disallow_extra_capabilities {
            qp.append_pair("disallow_extra_capabilities", "true");
        }
        if !parsed.pools.is_empty() {
            qp.append_pair("auto_pools", &parsed.pools.join(","));
        }
    }
    let authorize_url_str = auth_url.to_string();

    eprintln!("Browser enrollment ({}) for host '{hostname}'", parsed.kind);
    eprintln!("Authorize URL: {authorize_url_str}");
    eprintln!("Listening for callback on {redirect_uri}");
    on_authorize_url(&authorize_url_str);

    let code = wait_for_oauth_callback(&listener, &state, Duration::from_secs(parsed.timeout_sec))?;

    let token_form = form_encode(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("client_id", &client_id),
        ("redirect_uri", &redirect_uri),
        ("code_verifier", &code_verifier),
        ("resource", &resource),
    ]);
    let form_headers = vec![(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];
    let (tok_status, tok_text) =
        http_request(&agent, "POST", &token_url, &form_headers, Some(&token_form))?;
    if !(200..300).contains(&tok_status) {
        return Err(format!(
            "authorization_code token exchange failed (HTTP {tok_status}): {}",
            &tok_text[..tok_text.len().min(300)]
        ));
    }
    let token_resp: Value = serde_json::from_str(&tok_text)
        .map_err(|e| format!("invalid /token response JSON: {e}"))?;
    if token_resp
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .is_none()
    {
        return Err("/token response missing access_token".into());
    }

    let existing = load_credentials(creds_path).ok();
    let instance_id = resolve_or_create_instance_id(existing.as_ref());
    let mut creds = build_credentials_record(
        "browser",
        &parsed.kind,
        hostname,
        &instance_id,
        mcpx_base,
        parsed.hosted_origin.trim_end_matches('/'),
        Some(&client_id),
        None,
        Some(&token_resp),
        &parsed.capabilities,
        parsed.disallow_extra_capabilities,
        &parsed.pools,
        None,
        Some(scope),
    );
    save_credentials(creds_path, &creds)?;

    let checkin = maybe_checkin_and_update_creds(
        &agent,
        creds_path,
        &mut creds,
        &parsed.kind,
        &parsed.hosted_origin,
        hostname,
        &instance_id,
        &parsed.capabilities,
        parsed.disallow_extra_capabilities,
        &parsed.pools,
    )?;

    Ok(sanitized_summary(
        "browser",
        creds_path,
        &creds,
        checkin.as_ref(),
        json!({
            "redirect_uri": redirect_uri,
        }),
    ))
}

/// Mode 3: Manual Client Credentials (`--client-id` + `--client-secret-env` or `--client-secret-stdin`).
fn execute_manual_client_flow(
    parsed: &EnrollArgs,
    hostname: &str,
    creds_path: &Path,
    client_id: &str,
    secret_env: Option<&str>,
    secret_stdin: bool,
    mut stdin_reader: impl Read,
) -> Result<Value, String> {
    let raw_secret = if secret_stdin {
        let mut buf = String::new();
        stdin_reader
            .read_to_string(&mut buf)
            .map_err(|e| format!("failed reading client secret from stdin: {e}"))?;
        buf
    } else if let Some(var_name) = secret_env {
        env::var(var_name).map_err(|_| format!("environment variable '{var_name}' is not set"))?
    } else {
        return Err(
            "manual client mode requires --client-secret-env or --client-secret-stdin".into(),
        );
    };
    let client_secret = raw_secret.trim_end_matches(['\r', '\n']).to_string();
    if client_secret.is_empty() {
        return Err("client secret is empty".into());
    }

    let agent = build_http_agent(Duration::from_secs(30));
    let mcpx_base = parsed.mcpx_origin.trim_end_matches('/');
    let token_url = format!("{mcpx_base}/token");
    let resource = mcpx_resource_uri(mcpx_base);

    // STRICT managed-mcp.ts contract:
    // - Content-Type: application/x-www-form-urlencoded
    // - NO Authorization header when sending client_id & client_secret in form body
    // - Only keys in ["grant_type", "client_id", "client_secret", "resource", "scope"]
    let mut form_pairs: Vec<(&str, &str)> = vec![
        ("grant_type", "client_credentials"),
        ("client_id", client_id),
        ("client_secret", &client_secret),
        ("resource", &resource),
    ];
    if let Some(sc) = parsed.scope.as_deref() {
        form_pairs.push(("scope", sc));
    }
    let form_body = form_encode(&form_pairs);
    let form_headers = vec![(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    )];

    let (status, resp_text) =
        http_request(&agent, "POST", &token_url, &form_headers, Some(&form_body))?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "client_credentials token exchange failed (HTTP {status}): {}",
            &resp_text[..resp_text.len().min(300)]
        ));
    }
    let token_resp: Value = serde_json::from_str(&resp_text)
        .map_err(|e| format!("invalid /token response JSON: {e}"))?;
    if token_resp
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .is_none()
    {
        return Err("/token response missing access_token".into());
    }

    let existing = load_credentials(creds_path).ok();
    let instance_id = resolve_or_create_instance_id(existing.as_ref());
    let mut creds = build_credentials_record(
        "manual_client",
        &parsed.kind,
        hostname,
        &instance_id,
        mcpx_base,
        parsed.hosted_origin.trim_end_matches('/'),
        Some(client_id),
        Some(&client_secret),
        Some(&token_resp),
        &parsed.capabilities,
        parsed.disallow_extra_capabilities,
        &parsed.pools,
        None,
        parsed.scope.as_deref(),
    );
    save_credentials(creds_path, &creds)?;

    let checkin = maybe_checkin_and_update_creds(
        &agent,
        creds_path,
        &mut creds,
        &parsed.kind,
        &parsed.hosted_origin,
        hostname,
        &instance_id,
        &parsed.capabilities,
        parsed.disallow_extra_capabilities,
        &parsed.pools,
    )?;

    Ok(sanitized_summary(
        "manual_client",
        creds_path,
        &creds,
        checkin.as_ref(),
        json!({
            "secret_source": if secret_stdin { "stdin" } else { secret_env.unwrap_or("") },
        }),
    ))
}

/// Mode 4: Temporary Shortlink Redemption (`--link-url` or `--slug`).
fn execute_shortlink_flow(
    parsed: &EnrollArgs,
    hostname: &str,
    creds_path: &Path,
    raw_url: &str,
) -> Result<Value, String> {
    let redeem_url = normalize_shortlink_redeem_url(raw_url);
    let agent = build_http_agent(Duration::from_secs(30));

    let req_body = json!({
        "hostname": hostname,
        "os": env::consts::OS,
        "arch": env::consts::ARCH,
    });
    let headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    let (status, resp_text) = http_request(
        &agent,
        "POST",
        &redeem_url,
        &headers,
        Some(&req_body.to_string()),
    )?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "shortlink redemption failed (HTTP {status}): {}",
            &resp_text[..resp_text.len().min(300)]
        ));
    }
    let redeem_resp: Value = serde_json::from_str(&resp_text)
        .map_err(|e| format!("invalid shortlink redemption JSON: {e}"))?;

    let client_id = redeem_resp
        .get("client_id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("shortlink response missing client_id")?
        .to_string();
    let client_secret = redeem_resp
        .get("client_secret")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or("shortlink response missing client_secret")?
        .to_string();

    let effective_kind = redeem_resp
        .get("kind")
        .and_then(Value::as_str)
        .filter(|k| *k == "host" || *k == "client")
        .unwrap_or(&parsed.kind)
        .to_string();

    let resp_caps: Vec<String> = redeem_resp
        .get("expected_capabilities")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let expected_caps = merge_unique_strings(&resp_caps, &parsed.capabilities);

    let disallow_extra = parsed.disallow_extra_capabilities
        || redeem_resp
            .get("disallow_extra_capabilities")
            .and_then(Value::as_bool)
            .unwrap_or(false);

    let resp_pools: Vec<String> = redeem_resp
        .get("auto_pools")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let auto_pools = merge_unique_strings(&resp_pools, &parsed.pools);

    let scope_str = redeem_resp
        .get("scopes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|s| !s.is_empty());

    let effective_mcpx = redeem_resp
        .get("mcpx_url")
        .and_then(Value::as_str)
        .map(|u| u.trim_end_matches('/').trim_end_matches("/mcp").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| parsed.mcpx_origin.trim_end_matches('/').to_string());

    let effective_hosted = if parsed.hosted_origin_explicit {
        parsed.hosted_origin.trim_end_matches('/').to_string()
    } else {
        redeem_resp
            .get("fleet_hosted_url")
            .and_then(Value::as_str)
            .map(|s| s.trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| parsed.hosted_origin.trim_end_matches('/').to_string())
    };
    let expires_at = redeem_resp.get("expires_at").and_then(Value::as_u64);

    let existing = load_credentials(creds_path).ok();
    let instance_id = resolve_or_create_instance_id(existing.as_ref());
    let mut creds = build_credentials_record(
        "shortlink",
        &effective_kind,
        hostname,
        &instance_id,
        &effective_mcpx,
        &effective_hosted,
        Some(&client_id),
        Some(&client_secret),
        None,
        &expected_caps,
        disallow_extra,
        &auto_pools,
        expires_at,
        scope_str.as_deref(),
    );
    save_credentials(creds_path, &creds)?;

    let checkin = maybe_checkin_and_update_creds(
        &agent,
        creds_path,
        &mut creds,
        &effective_kind,
        &effective_hosted,
        hostname,
        &instance_id,
        &expected_caps,
        disallow_extra,
        &auto_pools,
    )?;

    Ok(sanitized_summary(
        "shortlink",
        creds_path,
        &creds,
        checkin.as_ref(),
        json!({
            "redeem_url": redeem_url,
            "slug": redeem_resp.get("slug"),
        }),
    ))
}

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return EXIT_OK;
    }
    let parsed = match parse_args(args) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("error: {msg}\n\n{USAGE}");
            return EXIT_USAGE;
        }
    };
    let host = parsed.hostname.clone().unwrap_or_else(system_hostname);
    let creds_path = parsed
        .credentials_out
        .clone()
        .unwrap_or_else(default_credentials_path);

    if parsed.dry_run {
        let out = json!({
            "ok": true,
            "dry_run": true,
            "kind": parsed.kind,
            "hostname": host,
            "pools": parsed.pools,
            "capabilities": parsed.capabilities,
            "disallow_extra_capabilities": parsed.disallow_extra_capabilities,
            "mcpx_origin": parsed.mcpx_origin,
            "hosted_origin": parsed.hosted_origin,
            "credentials_path": creds_path.display().to_string(),
            "mode": format!("{:?}", parsed.mode),
        });
        println!("{out}");
        return EXIT_OK;
    }

    let result = match &parsed.mode {
        EnrollMode::Device => {
            execute_device_flow(&parsed, &host, &creds_path, |d| std::thread::sleep(d))
        }
        EnrollMode::Browser => {
            let no_open = parsed.no_open;
            execute_browser_flow(&parsed, &host, &creds_path, |url| {
                if !no_open {
                    open_browser_best_effort(url);
                }
            })
        }
        EnrollMode::ManualClient {
            client_id,
            secret_env,
            secret_stdin,
        } => execute_manual_client_flow(
            &parsed,
            &host,
            &creds_path,
            client_id,
            secret_env.as_deref(),
            *secret_stdin,
            std::io::stdin(),
        ),
        EnrollMode::Shortlink { url } => execute_shortlink_flow(&parsed, &host, &creds_path, url),
    };

    match result {
        Ok(summary) => {
            println!("{summary}");
            EXIT_OK
        }
        Err(msg) => {
            eprintln!("fleet enroll: {msg}");
            EXIT_ERR
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::thread;

    #[derive(Debug, Clone)]
    struct RecordedRequest {
        method: String,
        path: String,
        headers: HashMap<String, String>,
        body: String,
    }

    fn spawn_mock_http<F>(
        expected_requests: usize,
        handler: F,
    ) -> (String, thread::JoinHandle<Vec<RecordedRequest>>)
    where
        F: Fn(&RecordedRequest, usize) -> (u16, String) + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock http");
        let port = listener.local_addr().unwrap().port();
        let origin = format!("http://127.0.0.1:{port}");
        let handle = thread::spawn(move || {
            let mut recorded = Vec::new();
            for idx in 0..expected_requests {
                let (mut stream, _) = listener.accept().expect("accept mock request");
                let req = read_http_request(&mut stream);
                let (status, resp_body) = handler(&req, idx);
                let reason = match status {
                    200 => "OK",
                    201 => "Created",
                    400 => "Bad Request",
                    401 => "Unauthorized",
                    410 => "Gone",
                    _ => "Error",
                };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                stream.write_all(resp.as_bytes()).unwrap();
                stream.flush().unwrap();
                recorded.push(req);
            }
            recorded
        });
        (origin, handle)
    }

    fn read_http_request(stream: &mut std::net::TcpStream) -> RecordedRequest {
        let mut reader = BufReader::new(stream);
        let mut req_line = String::new();
        reader.read_line(&mut req_line).unwrap();
        let mut parts = req_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let path = parts.next().unwrap_or("").to_string();
        let mut headers = HashMap::new();
        let mut content_len = 0usize;
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap();
            if n == 0 || line == "\r\n" || line == "\n" {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                let kl = k.trim().to_ascii_lowercase();
                let vv = v.trim().to_string();
                if kl == "content-length" {
                    content_len = vv.parse().unwrap_or(0);
                }
                headers.insert(kl, vv);
            }
        }
        let mut body_bytes = vec![0u8; content_len];
        if content_len > 0 {
            reader.read_exact(&mut body_bytes).unwrap();
        }
        RecordedRequest {
            method,
            path,
            headers,
            body: String::from_utf8_lossy(&body_bytes).to_string(),
        }
    }

    fn temp_creds_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fleet-enroll-test-{}-{tag}-{}",
            std::process::id(),
            unix_now_secs()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("credentials.json")
    }

    // Oracle: CLI argument contract — all 4 modes + new flags + strict exit-2 unknown-flag rejection.
    #[test]
    fn oracle_parse_args_supports_all_4_modes_and_rejects_unknown_flags() {
        let dev = parse_args(&[
            "--host".into(),
            "--hostname".into(),
            "node-1".into(),
            "--capabilities".into(),
            "builds,desktop_commander".into(),
            "--pools".into(),
            "gpu,ci".into(),
            "--disallow-extra-capabilities".into(),
            "--timeout-sec".into(),
            "90".into(),
        ])
        .unwrap();
        assert_eq!(dev.kind, "host");
        assert_eq!(dev.mode, EnrollMode::Device);
        assert_eq!(dev.capabilities, vec!["builds", "desktop_commander"]);
        assert_eq!(dev.pools, vec!["gpu", "ci"]);
        assert!(dev.disallow_extra_capabilities);
        assert_eq!(dev.timeout_sec, 90);

        let br = parse_args(&["--client".into(), "--browser".into(), "--no-open".into()]).unwrap();
        assert_eq!(br.kind, "client");
        assert_eq!(br.mode, EnrollMode::Browser);
        assert!(br.no_open);

        let manual = parse_args(&[
            "--client-id".into(),
            "mcpx_123".into(),
            "--client-secret-env".into(),
            "FLEET_SECRET".into(),
            "--mcpx-url".into(),
            "https://mcpx.example".into(),
            "--hosted-url".into(),
            "https://hosted.example".into(),
        ])
        .unwrap();
        assert!(matches!(manual.mode, EnrollMode::ManualClient { .. }));
        assert_eq!(manual.mcpx_origin, "https://mcpx.example");
        assert_eq!(manual.hosted_origin, "https://hosted.example");

        let short = parse_args(&["--slug".into(), "gpu-box".into()]).unwrap();
        assert_eq!(
            short.mode,
            EnrollMode::Shortlink {
                url: format!("{DEFAULT_MCPX_ORIGIN}/e/gpu-box/redeem")
            }
        );

        let short_url = parse_args(&[
            "--link-url".into(),
            "https://mcpx.security.cab/e/my-link".into(),
        ])
        .unwrap();
        assert_eq!(
            short_url.mode,
            EnrollMode::Shortlink {
                url: "https://mcpx.security.cab/e/my-link/redeem".into()
            }
        );

        // Unknown flags fail closed.
        assert!(parse_args(&["--bogus-flag".into()]).is_err());
        // Manual client without secret source fails closed.
        assert!(parse_args(&["--client-id".into(), "mcpx_123".into()]).is_err());
    }

    // Oracle: RFC 8628 device flow wire contract — JSON device_authorization with expected_capabilities
    // (NEVER capabilities!), polling with authorization_pending + slow_down (+5s backoff),
    // 0600 credentials persistence, host checkin, and secret non-echoing.
    #[test]
    fn oracle_device_flow_handles_pending_slow_down_0600_creds_and_checkin() {
        let (mcpx_origin, mcpx_handle) = spawn_mock_http(4, |req, idx| match idx {
            0 => {
                assert_eq!(req.method, "POST");
                assert_eq!(req.path, "/oauth/device_authorization");
                assert!(
                    req.headers
                        .get("content-type")
                        .unwrap()
                        .contains("application/json")
                );
                let body: Value = serde_json::from_str(&req.body).unwrap();
                assert_eq!(body["enrollment_kind"], "host");
                assert_eq!(body["allow_as_host"], true);
                assert_eq!(
                    body["expected_capabilities"],
                    json!(["builds", "desktop_commander"])
                );
                // CRITICAL TRAP: host capabilities must NEVER be sent in `capabilities`!
                assert!(body.get("capabilities").is_none());
                assert_eq!(body["auto_pools"], json!(["linux-builders"]));
                (
                    200,
                    json!({
                        "device_code": "dev_code_xyz",
                        "user_code": "ABCD-EFGH",
                        "verification_uri": "https://pm.security.cab/settings/enroll",
                        "verification_uri_complete": "https://pm.security.cab/settings/enroll?user_code=ABCD-EFGH",
                        "expires_in": 600,
                        "interval": 2
                    })
                    .to_string(),
                )
            }
            1 => {
                assert_eq!(req.path, "/token");
                assert!(
                    req.headers
                        .get("content-type")
                        .unwrap()
                        .contains("application/x-www-form-urlencoded")
                );
                (400, json!({"error": "authorization_pending"}).to_string())
            }
            2 => (400, json!({"error": "slow_down"}).to_string()),
            3 => (
                200,
                json!({
                    "access_token": "dev_tok_SECRET_999",
                    "refresh_token": "dev_ref_SECRET_888",
                    "token_type": "Bearer",
                    "expires_in": 3600,
                    "scope": "mcpx",
                    "agent_id": "agt_dev_1"
                })
                .to_string(),
            ),
            _ => unreachable!(),
        });

        let (hosted_origin, hosted_handle) = spawn_mock_http(1, |req, _| {
            assert_eq!(req.method, "POST");
            assert_eq!(req.path, "/v1/hosts/auto/checkin");
            assert_eq!(
                req.headers.get("authorization").map(String::as_str),
                Some("Bearer dev_tok_SECRET_999")
            );
            let body: Value = serde_json::from_str(&req.body).unwrap();
            assert_eq!(body["hostname"], "dev-box-1");
            assert_eq!(
                body["expected_capabilities"],
                json!(["builds", "desktop_commander"])
            );
            assert_eq!(body["auto_pools"], json!(["linux-builders"]));
            (
                201,
                json!({
                    "ok": true,
                    "created": true,
                    "deduplicated": false,
                    "host": { "host_id": "host-dev-1", "hostname": "dev-box-1" },
                    "enrolled_pools": ["linux-builders"],
                    "skipped_pools": [],
                    "warnings": []
                })
                .to_string(),
            )
        });

        let creds_path = temp_creds_path("device");
        let parsed = parse_args(&[
            "--host".into(),
            "--hostname".into(),
            "dev-box-1".into(),
            "--capabilities".into(),
            "builds,desktop_commander".into(),
            "--pool".into(),
            "linux-builders".into(),
            "--mcpx-url".into(),
            mcpx_origin,
            "--hosted-url".into(),
            hosted_origin,
            "--credentials-out".into(),
            creds_path.display().to_string(),
        ])
        .unwrap();

        let mut sleeps = Vec::new();
        let summary = execute_device_flow(&parsed, "dev-box-1", &creds_path, |d| sleeps.push(d))
            .expect("device flow succeeds");

        // Verify RFC 8628 interval & slow_down (+5s) progression.
        assert_eq!(sleeps, vec![Duration::from_secs(2), Duration::from_secs(7)]);

        // Verify summary never echoes raw tokens.
        let summary_str = summary.to_string();
        assert!(!summary_str.contains("dev_tok_SECRET_999"));
        assert!(!summary_str.contains("dev_ref_SECRET_888"));
        assert_eq!(summary["host_id"], "host-dev-1");

        // Verify 0600 credentials persisted with assigned host_id.
        let saved = load_credentials(&creds_path).unwrap();
        assert_eq!(saved["host_id"], "host-dev-1");
        assert_eq!(saved["access_token"], "dev_tok_SECRET_999");
        assert_eq!(saved["refresh_token"], "dev_ref_SECRET_888");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&creds_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = mcpx_handle.join().unwrap();
        let _ = hosted_handle.join().unwrap();
        let _ = std::fs::remove_dir_all(creds_path.parent().unwrap());
    }

    // Oracle: RFC 8628 terminal poll errors (expired_token, access_denied) abort cleanly.
    #[test]
    fn oracle_device_flow_aborts_on_expired_token_and_access_denied() {
        for err_code in ["expired_token", "access_denied"] {
            let err_owned = err_code.to_string();
            let (mcpx_origin, handle) = spawn_mock_http(2, move |_req, idx| match idx {
                0 => (
                    200,
                    json!({
                        "device_code": "dc_err",
                        "user_code": "ERR1-ERR2",
                        "verification_uri": "https://pm.security.cab/settings/enroll",
                        "expires_in": 60,
                        "interval": 1
                    })
                    .to_string(),
                ),
                1 => (400, json!({"error": err_owned}).to_string()),
                _ => unreachable!(),
            });
            let creds_path = temp_creds_path(err_code);
            let parsed = parse_args(&[
                "--client".into(),
                "--mcpx-url".into(),
                mcpx_origin,
                "--credentials-out".into(),
                creds_path.display().to_string(),
            ])
            .unwrap();
            let res = execute_device_flow(&parsed, "err-box", &creds_path, |_| {});
            let msg = res.expect_err("must fail on terminal RFC 8628 error");
            assert!(msg.contains(err_code), "expected {err_code} in {msg}");
            let _ = handle.join().unwrap();
        }
    }

    // Oracle: OAuth 2.1 + RFC 7591 + RFC 7636 PKCE S256 browser loopback flow.
    #[test]
    fn oracle_browser_flow_registers_verifies_pkce_s256_and_state() {
        let captured_challenge: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let challenge_for_server = Arc::clone(&captured_challenge);

        let (mcpx_origin, mcpx_handle) = spawn_mock_http(2, move |req, idx| match idx {
            0 => {
                assert_eq!(req.method, "POST");
                assert_eq!(req.path, "/register");
                let body: Value = serde_json::from_str(&req.body).unwrap();
                assert_eq!(body["token_endpoint_auth_method"], "none");
                (
                    201,
                    json!({
                        "client_id": "dcr_client_001",
                        "redirect_uris": body["redirect_uris"],
                        "token_endpoint_auth_method": "none"
                    })
                    .to_string(),
                )
            }
            1 => {
                assert_eq!(req.method, "POST");
                assert_eq!(req.path, "/token");
                assert!(
                    req.headers
                        .get("content-type")
                        .unwrap()
                        .contains("application/x-www-form-urlencoded")
                );
                let params: HashMap<String, String> =
                    url::form_urlencoded::parse(req.body.as_bytes())
                        .into_owned()
                        .collect();
                assert_eq!(
                    params.get("grant_type").map(String::as_str),
                    Some("authorization_code")
                );
                assert_eq!(params.get("code").map(String::as_str), Some("auth_code_ok"));
                assert_eq!(
                    params.get("client_id").map(String::as_str),
                    Some("dcr_client_001")
                );
                // Independent RFC 7636 S256 PKCE oracle: SHA256(code_verifier) == code_challenge!
                let verifier = params.get("code_verifier").expect("code_verifier present");
                assert!(verifier.len() >= 43);
                let expected_challenge = challenge_for_server.lock().unwrap().clone().unwrap();
                assert_eq!(compute_pkce_s256(verifier), expected_challenge);
                (
                    200,
                    json!({
                        "access_token": "browser_tok_SECRET_123",
                        "refresh_token": "browser_ref_SECRET_456",
                        "token_type": "Bearer",
                        "expires_in": 3600,
                        "scope": "mcpx"
                    })
                    .to_string(),
                )
            }
            _ => unreachable!(),
        });

        let creds_path = temp_creds_path("browser");
        let parsed = parse_args(&[
            "--client".into(),
            "--browser".into(),
            "--no-open".into(),
            "--timeout-sec".into(),
            "10".into(),
            "--mcpx-url".into(),
            mcpx_origin,
            "--credentials-out".into(),
            creds_path.display().to_string(),
        ])
        .unwrap();

        let challenge_for_opener = Arc::clone(&captured_challenge);
        let summary = execute_browser_flow(&parsed, "laptop-dev", &creds_path, move |auth_url| {
            let parsed_u = url::Url::parse(auth_url).unwrap();
            let qp: HashMap<String, String> = parsed_u.query_pairs().into_owned().collect();
            assert_eq!(
                qp.get("code_challenge_method").map(String::as_str),
                Some("S256")
            );
            let redirect_uri = qp.get("redirect_uri").unwrap().clone();
            let state = qp.get("state").unwrap().clone();
            *challenge_for_opener.lock().unwrap() = Some(qp.get("code_challenge").unwrap().clone());

            // Simulate user approving in browser and getting redirected to loopback callback.
            thread::spawn(move || {
                let agent = build_http_agent(Duration::from_secs(5));
                let cb = format!("{redirect_uri}?code=auth_code_ok&state={state}");
                let (st, html) = http_request(&agent, "GET", &cb, &[], None).unwrap();
                assert_eq!(st, 200);
                assert!(html.contains("Fleet enrollment complete"));
            });
        })
        .expect("browser flow succeeds");

        let s_str = summary.to_string();
        assert!(!s_str.contains("browser_tok_SECRET_123"));
        assert!(!s_str.contains("browser_ref_SECRET_456"));
        let saved = load_credentials(&creds_path).unwrap();
        assert_eq!(saved["access_token"], "browser_tok_SECRET_123");

        let _ = mcpx_handle.join().unwrap();
        let _ = std::fs::remove_dir_all(creds_path.parent().unwrap());
    }

    // Oracle: ManualClient strict managed-mcp.ts /token contract (NO Authorization header,
    // strict form keys only, resource={mcpx}/mcp) + host checkin with X-Fleet-Client-* + secret non-echo.
    #[test]
    fn oracle_manual_client_flow_enforces_strict_token_contract_and_non_echo() {
        let secret_val = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-AbCdE";
        let client_id = "mcpx_0123456789abcdef0123456789abcdef";

        let (mcpx_origin, mcpx_handle) = spawn_mock_http(1, move |req, _| {
            assert_eq!(req.method, "POST");
            assert_eq!(req.path, "/token");
            assert_eq!(
                req.headers.get("content-type").map(String::as_str),
                Some("application/x-www-form-urlencoded")
            );
            // CRITICAL managed-mcp.ts trap: NEVER send Authorization header when sending form creds!
            assert!(
                !req.headers.contains_key("authorization"),
                "must not send Authorization header with form client credentials"
            );
            let params: HashMap<String, String> = url::form_urlencoded::parse(req.body.as_bytes())
                .into_owned()
                .collect();
            for k in params.keys() {
                assert!(
                    matches!(
                        k.as_str(),
                        "grant_type" | "client_id" | "client_secret" | "resource" | "scope"
                    ),
                    "unexpected form key {k}"
                );
            }
            assert_eq!(
                params.get("grant_type").map(String::as_str),
                Some("client_credentials")
            );
            assert_eq!(params.get("client_id").map(String::as_str), Some(client_id));
            assert_eq!(
                params.get("client_secret").map(String::as_str),
                Some(secret_val)
            );
            assert!(params.get("resource").unwrap().ends_with("/mcp"));
            (
                200,
                json!({
                    "access_token": "pmat_SECRET_TOKEN_777",
                    "token_type": "Bearer",
                    "expires_in": 300,
                    "scope": "mcpx hosts:read hosts:write"
                })
                .to_string(),
            )
        });

        let (hosted_origin, hosted_handle) = spawn_mock_http(1, move |req, _| {
            assert_eq!(req.method, "POST");
            assert_eq!(req.path, "/v1/hosts/auto/checkin");
            assert_eq!(
                req.headers.get("x-fleet-client-id").map(String::as_str),
                Some(client_id)
            );
            assert_eq!(
                req.headers.get("x-fleet-client-secret").map(String::as_str),
                Some(secret_val)
            );
            assert_eq!(
                req.headers.get("authorization").map(String::as_str),
                Some("Bearer pmat_SECRET_TOKEN_777")
            );
            let body: Value = serde_json::from_str(&req.body).unwrap();
            assert_eq!(body["client_id"], client_id);
            assert_eq!(body["client_secret"], secret_val);
            (
                201,
                json!({
                    "ok": true,
                    "created": true,
                    "host": { "host_id": "host-manual-1" },
                    "enrolled_pools": [],
                    "skipped_pools": [],
                    "warnings": []
                })
                .to_string(),
            )
        });

        let creds_path = temp_creds_path("manual");
        let parsed = parse_args(&[
            "--host".into(),
            "--client-id".into(),
            client_id.into(),
            "--client-secret-stdin".into(),
            "--mcpx-url".into(),
            mcpx_origin,
            "--hosted-url".into(),
            hosted_origin,
            "--credentials-out".into(),
            creds_path.display().to_string(),
        ])
        .unwrap();

        let summary = execute_manual_client_flow(
            &parsed,
            "container-1",
            &creds_path,
            client_id,
            None,
            true,
            format!("{secret_val}\n").as_bytes(),
        )
        .expect("manual client flow succeeds");

        let summary_str = summary.to_string();
        assert!(!summary_str.contains(secret_val));
        assert!(!summary_str.contains("pmat_SECRET_TOKEN_777"));
        assert_eq!(summary["host_id"], "host-manual-1");

        let saved = load_credentials(&creds_path).unwrap();
        assert_eq!(saved["client_id"], client_id);
        assert_eq!(saved["client_secret"], secret_val);
        assert_eq!(saved["host_id"], "host-manual-1");

        let _ = mcpx_handle.join().unwrap();
        let _ = hosted_handle.join().unwrap();
        let _ = std::fs::remove_dir_all(creds_path.parent().unwrap());
    }

    // Oracle: Shortlink redemption URL normalization (/e/<slug> -> /e/<slug>/redeem),
    // JSON POST {hostname, os, arch}, 0600 credentials save, and host checkin.
    #[test]
    fn oracle_shortlink_flow_normalizes_redeem_url_saves_0600_and_checks_in() {
        let short_secret = "ShortLinkSecret_0123456789_ABCDEFGHIJKLMNO";
        let (hosted_origin, hosted_handle) = spawn_mock_http(1, move |req, _| {
            assert_eq!(req.method, "POST");
            assert_eq!(req.path, "/v1/hosts/auto/checkin");
            assert_eq!(
                req.headers.get("x-fleet-client-secret").map(String::as_str),
                Some(short_secret)
            );
            let body: Value = serde_json::from_str(&req.body).unwrap();
            assert_eq!(body["disallow_extra_capabilities"], true);
            assert_eq!(body["auto_pools"], json!(["arm-pool"]));
            (
                201,
                json!({
                    "ok": true,
                    "created": true,
                    "host": { "host_id": "host-short-1" },
                    "enrolled_pools": ["arm-pool"],
                    "skipped_pools": [],
                    "warnings": []
                })
                .to_string(),
            )
        });

        let hosted_for_redeem = hosted_origin.clone();
        let (mcpx_origin, mcpx_handle) = spawn_mock_http(1, move |req, _| {
            assert_eq!(req.method, "POST");
            // Verifies /e/arm-box was normalized to /e/arm-box/redeem!
            assert_eq!(req.path, "/e/arm-box/redeem");
            let body: Value = serde_json::from_str(&req.body).unwrap();
            assert_eq!(body["hostname"], "arm-node");
            assert!(body["os"].as_str().is_some());
            assert!(body["arch"].as_str().is_some());
            (
                200,
                json!({
                    "ok": true,
                    "slug": "arm-box",
                    "kind": "host",
                    "client_id": "mcpx_abcdef0123456789abcdef0123456789",
                    "client_secret": short_secret,
                    "expected_capabilities": ["builds"],
                    "disallow_extra_capabilities": true,
                    "auto_pools": ["arm-pool"],
                    "scopes": ["mcpx", "hosts:read", "hosts:write"],
                    "mcpx_url": "https://mcpx.security.cab/mcp",
                    "fleet_hosted_url": hosted_for_redeem,
                    "expires_at": 1798826400
                })
                .to_string(),
            )
        });

        let creds_path = temp_creds_path("shortlink");
        let raw_link = format!("{mcpx_origin}/e/arm-box");
        let parsed = parse_args(&[
            "--link-url".into(),
            raw_link.clone(),
            "--credentials-out".into(),
            creds_path.display().to_string(),
        ])
        .unwrap();

        let summary = execute_shortlink_flow(&parsed, "arm-node", &creds_path, &raw_link)
            .expect("shortlink flow succeeds");

        let s_str = summary.to_string();
        assert!(!s_str.contains(short_secret));
        assert_eq!(summary["host_id"], "host-short-1");
        assert_eq!(summary["slug"], "arm-box");

        let saved = load_credentials(&creds_path).unwrap();
        assert_eq!(saved["client_secret"], short_secret);
        assert_eq!(saved["host_id"], "host-short-1");
        assert_eq!(saved["disallow_extra_capabilities"], true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&creds_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = mcpx_handle.join().unwrap();
        let _ = hosted_handle.join().unwrap();
        let _ = std::fs::remove_dir_all(creds_path.parent().unwrap());
    }
}
