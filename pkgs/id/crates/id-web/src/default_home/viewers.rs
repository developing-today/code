//! Split from `default_home.rs` for the production-line guard (#18189).

use super::*;

// =============================================================================
// Protocol Viewers Security Gates (`html`, `gopher`, `gemini`, `telnet`, `ssh`)
// =============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct MarkupNodeInput {
    pub(crate) tag: String,
    pub(crate) name: Option<String>,
    #[serde(default)]
    pub(crate) attrs: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ContrastAssertion {
    #[serde(rename = "requestedRatio")]
    pub(crate) requested_ratio: f64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ValidateMarkupRequest {
    #[serde(rename = "rawCss", default)]
    pub(crate) raw_css: String,
    #[serde(default)]
    pub(crate) nodes: Vec<MarkupNodeInput>,
    #[serde(rename = "contrastAssertion")]
    pub(crate) contrast_assertion: Option<ContrastAssertion>,
}

pub(crate) fn is_safe_viewer_url(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.bytes().any(|b| b <= 0x1F || b == 0x7F) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:text/html")
    {
        return false;
    }
    if s.starts_with("//") || s.starts_with("/\\") || s.starts_with('\\') {
        return false;
    }
    s.starts_with('/')
        || s.starts_with('#')
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("id://")
}

pub(crate) async fn api_html_viewer_validate(Json(req): Json<ValidateMarkupRequest>) -> impl IntoResponse {
    let mut violations = Vec::new();
    if req.raw_css.to_ascii_lowercase().contains("!important") {
        violations.push(json!({
            "code": "CSS_IMPORTANT_FORBIDDEN",
            "message": "!important is a build error in semantic markup"
        }));
    }
    for node in &req.nodes {
        if matches!(
            node.tag.as_str(),
            "button" | "link" | "field" | "menu-item" | "tab"
        ) && node.name.as_deref().map_or("", str::trim).is_empty()
        {
            violations.push(json!({
                "code": "UNNAMED_INTERACTIVE_CONTROL",
                "tag": node.tag
            }));
        }
        for (attr, val) in &node.attrs {
            if matches!(
                attr.as_str(),
                "class" | "style" | "width" | "color" | "align"
            ) {
                violations.push(json!({
                    "code": "BANNED_PRESENTATION_ATTR",
                    "attr": attr
                }));
            }
            if matches!(attr.as_str(), "href" | "src") && !is_safe_viewer_url(val) {
                violations.push(json!({
                    "code": "DANGEROUS_URL_SCHEME",
                    "attr": attr,
                    "value": val
                }));
            }
        }
    }
    let mut clamps = Vec::new();
    if let Some(ca) = &req.contrast_assertion
        && ca.requested_ratio < 4.5
    {
        clamps.push(json!({
            "dimension": "contrast",
            "requested": ca.requested_ratio,
            "clamped": 4.5,
            "reason": "platform_min_contrast_wcag_aa"
        }));
    }
    let ok = violations.is_empty();
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    (
        status,
        Json(json!({
            "ok": ok,
            "violations": violations,
            "clamps": clamps
        })),
    )
}

#[derive(Debug, Deserialize)]
pub(crate) struct GopherParseRequest {
    #[serde(rename = "rawMenu", default)]
    pub(crate) raw_menu: String,
}

pub(crate) fn strip_ansi_escapes(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1B {
            i += 1;
            if i < bytes.len() && bytes[i] == b'[' {
                i += 1;
                while i < bytes.len() && !bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) async fn api_gopher_viewer_parse(Json(req): Json<GopherParseRequest>) -> impl IntoResponse {
    let clean = strip_ansi_escapes(&req.raw_menu);
    let mut items = Vec::new();
    for raw_line in clean.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() || line == "." {
            continue;
        }
        let mut chars = line.chars();
        let kind = chars.next().unwrap_or('i');
        let parts: Vec<&str> = chars.as_str().split('\t').collect();
        if parts.len() >= 4
            && let Ok(port) = parts[3].parse::<u16>()
        {
            items.push(json!({
                "type": kind.to_string(),
                "display": parts[0],
                "selector": parts[1],
                "host": parts[2],
                "port": port,
                "degraded": false
            }));
        } else {
            items.push(json!({
                "type": "i",
                "display": line,
                "selector": "",
                "host": "error.host",
                "port": 0,
                "degraded": true
            }));
        }
    }
    (StatusCode::OK, Json(json!({ "ok": true, "items": items })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct GeminiCheckRequest {
    pub(crate) action: String,
    pub(crate) host: Option<String>,
    pub(crate) port: Option<u16>,
    #[serde(rename = "actualFingerprint")]
    pub(crate) actual_fingerprint: Option<String>,
    pub(crate) status: Option<u16>,
    pub(crate) input: Option<String>,
}

pub(crate) async fn api_gemini_viewer_check(
    State(state): State<AppState>,
    Json(req): Json<GeminiCheckRequest>,
) -> impl IntoResponse {
    match req.action.as_str() {
        "verify_tofu" => {
            let Some(fp) = req
                .actual_fingerprint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "ok": false,
                        "error": "missing_fingerprint",
                        "halted": true
                    })),
                );
            };
            let host = req.host.as_deref().unwrap_or("127.0.0.1");
            let port = req.port.unwrap_or(1965);
            let key = format!("{host}:{port}");
            let mut pins = state
                .default_home
                .tofu_pins
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(pinned) = pins.get(&key) {
                if pinned != fp {
                    return (
                        StatusCode::FORBIDDEN,
                        Json(json!({
                            "ok": false,
                            "error": "tofu_mismatch",
                            "expectedFingerprint": pinned,
                            "actualFingerprint": fp,
                            "halted": true
                        })),
                    );
                }
                (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "tofuStatus": "matched" })),
                )
            } else {
                pins.insert(key, fp.to_owned());
                (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "tofuStatus": "first_use" })),
                )
            }
        }
        "prompt_input" => {
            let status_code = req.status.unwrap_or(10);
            let masked = status_code == 11;
            let echo = if masked {
                "********".to_owned()
            } else {
                req.input.unwrap_or_default()
            };
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "status": status_code,
                    "masked": masked,
                    "displayEcho": echo
                })),
            )
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_action" })),
        ),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct TelnetConnectRequest {
    pub(crate) host: Option<String>,
    #[serde(rename = "overlayTunnel", default)]
    pub(crate) overlay_tunnel: bool,
    #[serde(rename = "allowPlaintextNonLoopback", default)]
    pub(crate) allow_plaintext_non_loopback: bool,
}

pub(crate) fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    matches!(h.as_str(), "localhost" | "127.0.0.1" | "::1" | "[::1]")
        || h.starts_with("127.")
}

pub(crate) async fn api_telnet_viewer_connect(Json(req): Json<TelnetConnectRequest>) -> impl IntoResponse {
    let host = req.host.as_deref().unwrap_or("");
    let loopback = is_loopback_host(host);
    let allowed = loopback || req.overlay_tunnel || req.allow_plaintext_non_loopback;
    let reason = if loopback {
        "loopback_allowed"
    } else if req.overlay_tunnel {
        "overlay_tunnel_allowed"
    } else if req.allow_plaintext_non_loopback {
        "explicit_plaintext_flag_allowed"
    } else {
        "non_loopback_plaintext_refused"
    };
    let gate = json!({
        "allowed": allowed,
        "host": host,
        "loopback": loopback,
        "overlayTunnel": req.overlay_tunnel,
        "reason": reason
    });
    if !allowed {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "plaintext_gate_refused",
                "gate": gate
            })),
        );
    }
    (StatusCode::OK, Json(json!({ "ok": true, "gate": gate })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SshConnectRequest {
    #[serde(rename = "presentedFingerprint")]
    pub(crate) presented_fingerprint: Option<String>,
    #[serde(rename = "requestRawPty", default)]
    pub(crate) request_raw_pty: bool,
    #[serde(rename = "rawPtyCapabilityGranted", default)]
    pub(crate) raw_pty_capability_granted: bool,
}

pub(crate) async fn api_ssh_viewer_connect(
    State(state): State<AppState>,
    Json(req): Json<SshConnectRequest>,
) -> impl IntoResponse {
    let expected = &state.default_home.ssh_expected_fp;
    let Some(presented) = req
        .presented_fingerprint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "missing_host_key_fingerprint",
                "expectedFingerprint": expected
            })),
        );
    };
    if presented != expected {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "host_key_mismatch",
                "expectedFingerprint": expected,
                "presentedFingerprint": presented
            })),
        );
    }
    if req.request_raw_pty && !req.raw_pty_capability_granted {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "raw_pty_capability_required",
                "grantedSurface": "osc133_command_blocks",
                "instanceBound": true
            })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "surface": if req.request_raw_pty { "raw_pty" } else { "osc133_command_blocks" },
            "instanceId": "ssh-inst-1",
            "hostKeyVerified": true
        })),
    )
}
