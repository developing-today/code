//! Shared `0600` credentials persistence, redacted host auth headers,
//! RFC 3339 UTC formatting, `ureq` v3 HTTP helpers, local capability detection,
//! and `POST /v1/hosts/:id/checkin` client shared by `fleet enroll` and
//! `fleet host`.
//!
//! Secret safety invariant: raw `client_secret`, `access_token`, and
//! `refresh_token` values are NEVER formatted into `Debug` output, logs, or
//! error strings.

use std::collections::BTreeSet;
use std::env;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

pub const DEFAULT_MCPX_ORIGIN: &str = "https://mcpx.security.cab";
pub const DEFAULT_FLEET_HOSTED_ORIGIN: &str = "https://fleet-hosted.developing-today.workers.dev";

/// Credentials used to authenticate host control-plane calls to `fleet-hosted`.
#[derive(Clone, Default)]
pub struct HostAuth {
    pub bearer_token: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

impl fmt::Debug for HostAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostAuth")
            .field(
                "bearer_token",
                &self.bearer_token.as_ref().map(|_| "<redacted>"),
            )
            .field("client_id", &self.client_id)
            .field(
                "client_secret",
                &self.client_secret.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl HostAuth {
    /// Resolve auth credentials from `FLEET_HOSTS_TOKEN` env var + persisted
    /// `credentials.json` (`access_token`, `client_id`, `client_secret`).
    pub fn from_env_and_creds(creds: Option<&Value>) -> Self {
        let env_token = env::var("FLEET_HOSTS_TOKEN")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let cred_token = creds
            .and_then(|c| c.get("access_token"))
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let client_id = creds
            .and_then(|c| c.get("client_id"))
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let client_secret = creds
            .and_then(|c| c.get("client_secret"))
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        Self {
            bearer_token: env_token.or(cred_token),
            client_id,
            client_secret,
        }
    }

    /// Append authentication headers to an outbound `fleet-hosted` request.
    /// Supports both Bearer service/OAuth tokens and M4 `X-Fleet-Client-*`
    /// host client credentials simultaneously.
    pub fn apply_headers(&self, headers: &mut Vec<(String, String)>) {
        if let Some(tok) = &self.bearer_token {
            headers.push(("Authorization".to_string(), format!("Bearer {tok}")));
        }
        if let (Some(cid), Some(csec)) = (&self.client_id, &self.client_secret) {
            headers.push(("X-Fleet-Client-Id".to_string(), cid.clone()));
            headers.push(("X-Fleet-Client-Secret".to_string(), csec.clone()));
        }
    }
}

/// Default credentials file path:
/// `${FLEET_CREDENTIALS_FILE:-${XDG_CONFIG_HOME:-$HOME/.config}/fleet/credentials.json}`.
pub fn default_credentials_path() -> PathBuf {
    if let Ok(explicit) = env::var("FLEET_CREDENTIALS_FILE") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    if let Ok(xdg) = env::var("XDG_CONFIG_HOME") {
        let trimmed = xdg.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join("fleet")
                .join("credentials.json");
        }
    }
    let home = env::var("HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| ".".to_string());
    PathBuf::from(home)
        .join(".config")
        .join("fleet")
        .join("credentials.json")
}

/// Atomically persist credentials JSON with parent dir mode `0700` and file mode `0600`.
pub fn save_credentials(path: &Path, creds: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| {
            format!(
                "failed to create credentials directory {}: {e}",
                parent.display()
            )
        })?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }

    let serialized = serde_json::to_string_pretty(creds)
        .map_err(|e| format!("failed to serialize credentials JSON: {e}"))?;

    let tmp_name = format!(
        ".{}.tmp.{}.{}",
        path.file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("credentials.json"),
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let tmp_path = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    };

    let write_result = (|| -> Result<(), String> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path).map_err(|e| {
            format!(
                "failed to open temporary credentials file {}: {e}",
                tmp_path.display()
            )
        })?;
        file.write_all(serialized.as_bytes())
            .and_then(|_| file.write_all(b"\n"))
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("failed writing credentials file: {e}"))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600))
                .map_err(|e| format!("failed setting 0600 permissions on credentials file: {e}"))?;
        }

        fs::rename(&tmp_path, path).map_err(|e| {
            format!(
                "failed moving credentials file into place at {}: {e}",
                path.display()
            )
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|e| {
                format!("failed verifying 0600 permissions on credentials file: {e}")
            })?;
        }
        Ok(())
    })();

    if write_result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_result
}

/// Load persisted credentials JSON from `path`.
pub fn load_credentials(path: &Path) -> Result<Value, String> {
    let raw = fs::read_to_string(path)
        .map_err(|e| format!("failed reading credentials file {}: {e}", path.display()))?;
    serde_json::from_str(&raw)
        .map_err(|e| format!("failed parsing credentials JSON {}: {e}", path.display()))
}

/// Resolve the local system hostname.
pub fn system_hostname() -> String {
    if let Ok(h) = env::var("HOSTNAME") {
        let t = h.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        let rc = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
        if rc == 0 {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            let s = String::from_utf8_lossy(&buf[..end]).trim().to_string();
            if !s.is_empty() {
                return s;
            }
        }
    }
    if let Ok(h) = fs::read_to_string("/etc/hostname") {
        let t = h.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    "unknown-host".to_string()
}

/// Resolve a stable `instance_id` for this host (reusing existing credentials,
/// `/etc/machine-id`, or generating an ephemeral hex identifier).
pub fn resolve_or_create_instance_id(existing: Option<&Value>) -> String {
    if let Some(id) = existing
        .and_then(|c| c.get("instance_id"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return id.to_string();
    }
    for path in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
        if let Ok(raw) = fs::read_to_string(path) {
            let trimmed = raw.trim();
            if trimmed.len() >= 16 {
                return format!("mid-{}", &trimmed[..trimmed.len().min(32)]);
            }
        }
    }
    #[cfg(feature = "enroll")]
    {
        let mut bytes = [0u8; 16];
        if getrandom::fill(&mut bytes).is_ok() {
            let mut hex = String::with_capacity(36);
            hex.push_str("inst-");
            for b in bytes {
                use fmt::Write as _;
                let _ = write!(&mut hex, "{b:02x}");
            }
            return hex;
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("inst-{}-{nanos:016x}", std::process::id())
}

/// Current UNIX timestamp in whole seconds.
pub fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Format a UNIX timestamp (seconds since 1970-01-01T00:00:00Z) as canonical RFC 3339 UTC.
/// Uses Howard Hinnant's exact civil-from-days algorithm (zero external crate deps).
pub fn format_unix_rfc3339(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let day = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let month = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = y + i64::from(month <= 2);

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Current UTC time formatted as RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn utc_now_rfc3339() -> String {
    format_unix_rfc3339(unix_now_secs())
}

/// Percent-encode a single URL path segment per RFC 3986 unreserved characters.
pub fn url_encode_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for &b in segment.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            use fmt::Write as _;
            let _ = write!(&mut out, "%{b:02X}");
        }
    }
    out
}

/// Build a `ureq` v3 HTTP agent with rustls + platform verifier and `http_status_as_error(false)`.
pub fn build_http_agent(timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(timeout))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

/// Perform one HTTP request using `ureq` v3 without ever echoing header values on error.
pub fn http_request(
    agent: &ureq::Agent,
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let mut builder = ureq::http::Request::builder().method(method).uri(url);
    for (k, v) in headers {
        builder = builder.header(k.as_str(), v.as_str());
    }
    let req = builder
        .body(body.unwrap_or("").as_bytes().to_vec())
        .map_err(|e| format!("failed to build HTTP {method} request for {url}: {e}"))?;
    let mut resp = agent
        .run(req)
        .map_err(|e| format!("HTTP {method} {url} transport error: {e}"))?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("HTTP {method} {url} failed reading response body: {e}"))?;
    Ok((status, text))
}

/// Check if an executable name exists on `PATH`.
pub fn binary_on_path(bin: &str) -> bool {
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return true;
        }
    }
    false
}

/// Detect local host capabilities based on installed binaries/services.
pub fn detect_local_capabilities() -> Vec<String> {
    let mut caps: BTreeSet<String> = BTreeSet::new();
    caps.insert("shell".to_string());
    caps.insert("queue_worker".to_string());
    if binary_on_path("cargo") || binary_on_path("nix") || binary_on_path("gcc") {
        caps.insert("builds".to_string());
    }
    if binary_on_path("opencode") {
        caps.insert("opencode".to_string());
    }
    if binary_on_path("openchamber") {
        caps.insert("openchamber".to_string());
    }
    if binary_on_path("mcpx") {
        caps.insert("mcpx_bridge".to_string());
    }
    if binary_on_path("desktop-commander") || binary_on_path("npx") {
        caps.insert("desktop_commander".to_string());
    }
    if binary_on_path("tailscale") || binary_on_path("cloudflared") || binary_on_path("sshd") {
        caps.insert("relay".to_string());
    }
    caps.into_iter().collect()
}

/// Parameters for `POST /v1/hosts/{host_id_or_auto}/checkin`.
pub struct CheckinParams<'a> {
    pub host_id: Option<&'a str>,
    pub hostname: &'a str,
    pub instance_id: &'a str,
    pub status: &'a str,
    pub capabilities: &'a [String],
    pub expected_capabilities: &'a [String],
    pub disallow_extra_capabilities: bool,
    pub auto_pools: &'a [String],
}

/// Post host checkin heartbeat/registration to `POST {hosted_origin}/v1/hosts/{target}/checkin`.
pub fn host_checkin(
    agent: &ureq::Agent,
    hosted_origin: &str,
    target_host_id: &str,
    auth: &HostAuth,
    params: &CheckinParams<'_>,
) -> Result<Value, String> {
    let base = hosted_origin.trim_end_matches('/');
    let seg = url_encode_segment(target_host_id);
    let url = format!("{base}/v1/hosts/{seg}/checkin");

    let mut body = Map::new();
    if let Some(hid) = params.host_id
        && !hid.is_empty()
        && hid != "auto"
    {
        body.insert("host_id".into(), json!(hid));
    }
    body.insert("hostname".into(), json!(params.hostname));
    body.insert("instance_id".into(), json!(params.instance_id));
    body.insert("status".into(), json!(params.status));
    if let Some(cid) = &auth.client_id {
        body.insert("client_id".into(), json!(cid));
    }
    if let Some(csec) = &auth.client_secret {
        body.insert("client_secret".into(), json!(csec));
    }
    if !params.capabilities.is_empty() {
        body.insert("capabilities".into(), json!(params.capabilities));
    }
    if !params.expected_capabilities.is_empty() {
        body.insert(
            "expected_capabilities".into(),
            json!(params.expected_capabilities),
        );
    }
    if params.disallow_extra_capabilities {
        body.insert("disallow_extra_capabilities".into(), json!(true));
    }
    if !params.auto_pools.is_empty() {
        body.insert("auto_pools".into(), json!(params.auto_pools));
    }

    let payload = Value::Object(body).to_string();
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    auth.apply_headers(&mut headers);

    let (status, resp_text) = http_request(agent, "POST", &url, &headers, Some(&payload))?;
    if !(200..300).contains(&status) {
        let preview = &resp_text[..resp_text.len().min(300)];
        return Err(format!("host checkin failed (HTTP {status}): {preview}"));
    }
    serde_json::from_str(&resp_text).map_err(|e| format!("host checkin returned invalid JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Oracle: UTC calendar epoch fixtures (Unix epoch, leap year 2024-02-29, 2023-11-14, 2025-12-31).
    #[test]
    fn oracle_rfc3339_utc_formatting_matches_calendar_fixtures() {
        assert_eq!(format_unix_rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_unix_rfc3339(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_unix_rfc3339(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(format_unix_rfc3339(1_767_225_599), "2025-12-31T23:59:59Z");
    }

    // Oracle: Unix file mode 0600 invariant + redacted Debug invariant on HostAuth.
    #[test]
    fn oracle_credentials_file_mode_is_0600_and_host_auth_debug_redacts_secrets() {
        let dir = std::env::temp_dir().join(format!(
            "fleet-host-creds-test-{}-{}",
            std::process::id(),
            unix_now_secs()
        ));
        let _ = fs::remove_dir_all(&dir);
        let cred_path = dir.join("nested").join("credentials.json");

        let creds = json!({
            "version": 1,
            "client_id": "mcpx_0123456789abcdef0123456789abcdef",
            "client_secret": "SUPER_SECRET_VALUE_NEVER_LOG",
            "access_token": "ACCESS_TOKEN_NEVER_LOG",
        });
        save_credentials(&cred_path, &creds).expect("save credentials");
        let loaded = load_credentials(&cred_path).expect("load credentials");
        assert_eq!(loaded, creds);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file_mode = fs::metadata(&cred_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600, "credentials file must be 0600");
            let parent_mode = fs::metadata(cred_path.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(parent_mode, 0o700, "credentials dir must be 0700");
        }

        let auth = HostAuth {
            bearer_token: Some("ACCESS_TOKEN_NEVER_LOG".into()),
            client_id: Some("mcpx_0123456789abcdef0123456789abcdef".into()),
            client_secret: Some("SUPER_SECRET_VALUE_NEVER_LOG".into()),
        };
        let dbg = format!("{auth:?}");
        assert!(!dbg.contains("SUPER_SECRET_VALUE_NEVER_LOG"));
        assert!(!dbg.contains("ACCESS_TOKEN_NEVER_LOG"));
        assert!(dbg.contains("<redacted>"));

        let _ = fs::remove_dir_all(&dir);
    }
}
