//! Gemini pre-connect pre-flight metadata transport (`/.id-preflight` and
//! `/.id-preflight.json`) and honest `roc-gemini` [`PlatformDeclaration`]
//! (`IDEA-0452`/`IDEA-0539`, `IDEA-0579`).
//!
//! Uses `id_caps::session_synth::WorldPreflightManifest::to_canonical_json()`
//! and `verify_digest()` directly without requiring `serde_json` or `blake3`
//! in `id-platform-gemini`.

#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fmt::Write as _;

use id_caps::declaration::ProviderIdentity;
use id_caps::platform_declaration::PlatformDeclaration;
use id_caps::session_synth::{
    BuiltinSurface, PREFLIGHT_MEDIA_TYPE, WorldPreflightManifest, default_surface_identity,
    gemini_surface_platform_declaration,
};

use crate::{GeminiRegistry, GeminiResponse, sanitize_gemini_text, sanitize_gemtext_multiline};

/// Honest v1 [`PlatformDeclaration`] for `id-platform-gemini` (`roc-gemini`).
///
/// Strictly `L1Pure`: offers semantic Gemtext/line rendering and self-layout
/// only (`["Ui", "Line", "RocJson", "RocText", "layout.self"]`), passing
/// `validate_platform_declaration` and `run_core_conformance_kit` with zero
/// failures.
#[must_use]
pub fn gemini_platform_declaration(
    identity: ProviderIdentity,
    epoch: u64,
    issued_at: u64,
) -> PlatformDeclaration {
    gemini_surface_platform_declaration(identity, epoch, issued_at)
}

/// Validate a Gemini pre-flight target identifier (`1..=64` ASCII `[a-z0-9_-]`).
#[must_use]
pub(crate) fn is_valid_preflight_target_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id != "."
        && id != ".."
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Render a sanitized `text/gemini` Track D §2.5 Pre-Connect Parity Card for
/// `manifest` on `declaration`, linking to `json_link` (`*.id-preflight.json`).
#[must_use]
pub fn render_gemini_parity_card(
    manifest: &WorldPreflightManifest,
    declaration: &PlatformDeclaration,
    json_link: &str,
) -> String {
    let offered: BTreeSet<String> = declaration.offered_capabilities.iter().cloned().collect();
    let clean_platform = sanitize_gemini_text(&declaration.platform);
    let card_body = manifest.render_parity_card(&clean_platform, &offered);

    let clean_world = sanitize_gemini_text(&manifest.world_id);
    let clean_core = sanitize_gemini_text(&manifest.portable_core);
    let clean_release = sanitize_gemini_text(&manifest.release_digest);
    let clean_digest = sanitize_gemini_text(manifest.manifest_digest_hex());
    let clean_link: String = sanitize_gemini_text(json_link)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();

    let mut raw = String::new();
    let _ = writeln!(raw, "# Pre-Connect Parity Card: {clean_world}\n");
    let _ = writeln!(raw, "* Platform: {clean_platform}");
    let _ = writeln!(raw, "* Portable core: {clean_core}");
    let _ = writeln!(raw, "* Purity level: {}", manifest.purity_level.wire_name());
    let _ = writeln!(
        raw,
        "* Highest divergence: {}",
        manifest.highest_divergence.wire_name()
    );
    let _ = writeln!(raw, "* Release: {clean_release}");
    let _ = writeln!(raw, "* Manifest digest: {clean_digest}");
    if manifest.summary.required_caps.is_empty() {
        let _ = writeln!(raw, "* Required capabilities: none (pure portable)");
    } else {
        let clean_caps: Vec<String> = manifest
            .summary
            .required_caps
            .iter()
            .map(|c| sanitize_gemini_text(c))
            .collect();
        let _ = writeln!(raw, "* Required capabilities: {}", clean_caps.join(", "));
    }
    if !manifest.summary.optional_clause_ids.is_empty() {
        let clean_opts: Vec<String> = manifest
            .summary
            .optional_clause_ids
            .iter()
            .map(|id| sanitize_gemini_text(id))
            .collect();
        let _ = writeln!(raw, "* Optional clauses: {}", clean_opts.join(", "));
    }
    if let Some(scope) = &manifest.storage_scope {
        let clean_disclosure = sanitize_gemini_text(&scope.disclosure);
        let _ = writeln!(raw, "* Storage scope: {clean_disclosure}");
    }
    let _ = writeln!(raw, "\n## Platform Parity Summary\n");
    for line in card_body.lines() {
        let _ = writeln!(raw, "> {line}");
    }
    let _ = writeln!(
        raw,
        "\n=> {clean_link} Raw canonical preflight manifest (JSON)"
    );
    sanitize_gemtext_multiline(&raw)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreflightFormat {
    Gemtext,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreflightRoute {
    Default {
        format: PreflightFormat,
    },
    Target {
        id: String,
        format: PreflightFormat,
        json_link: String,
    },
}

fn bad_request(reason: &str) -> GeminiResponse {
    GeminiResponse {
        status: 59,
        meta: format!("Bad Request: {reason}"),
        body: String::new(),
    }
}

fn not_found(reason: &str) -> GeminiResponse {
    GeminiResponse {
        status: 51,
        meta: format!("Not Found: {reason}"),
        body: String::new(),
    }
}

fn contains_forbidden_path_encoding(raw: &str) -> bool {
    if raw.contains("//") || raw.contains("..") || raw.ends_with('/') {
        return true;
    }
    let lower = raw.to_ascii_lowercase();
    lower.contains("%00") || lower.contains("%2f") || lower.contains("%2e") || lower.contains("%5c")
}

fn parse_root_preflight_query(query: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(q) = query else {
        return Ok(None);
    };
    if q.is_empty() || q.contains('&') || q.contains(';') {
        return Err("malformed preflight query");
    }
    let Some((key, val)) = q.split_once('=') else {
        return Err("expected world=<id> or app=<id>");
    };
    if key != "world" && key != "app" {
        return Err("unsupported preflight query key");
    }
    if !is_valid_preflight_target_id(val) {
        return Err("invalid preflight target id");
    }
    Ok(Some(val.to_owned()))
}

fn parse_preflight_route(
    raw_path: &str,
    query: Option<&str>,
) -> Option<Result<PreflightRoute, &'static str>> {
    if !raw_path.contains(".id-preflight") {
        return None;
    }
    if !raw_path.starts_with('/') || contains_forbidden_path_encoding(raw_path) {
        return Some(Err("invalid preflight path"));
    }

    let segments: Vec<&str> = raw_path[1..].split('/').collect();
    if segments
        .iter()
        .any(|seg| seg.is_empty() || *seg == "." || *seg == "..")
    {
        return Some(Err("invalid path segment"));
    }

    let parse_leaf = |leaf: &str| -> Result<PreflightFormat, &'static str> {
        match leaf {
            ".id-preflight" => Ok(PreflightFormat::Gemtext),
            ".id-preflight.json" => Ok(PreflightFormat::Json),
            _ => Err("unsupported preflight endpoint"),
        }
    };

    match segments.as_slice() {
        [leaf] => {
            let format = match parse_leaf(leaf) {
                Ok(f) => f,
                Err(e) => return Some(Err(e)),
            };
            match parse_root_preflight_query(query) {
                Ok(None) => Some(Ok(PreflightRoute::Default { format })),
                Ok(Some(id)) => {
                    let json_link = format!("/.id-preflight.json?world={id}");
                    Some(Ok(PreflightRoute::Target {
                        id,
                        format,
                        json_link,
                    }))
                }
                Err(e) => Some(Err(e)),
            }
        }
        [id, leaf] => {
            if query.is_some() {
                return Some(Err(
                    "query parameters not allowed on scoped preflight route",
                ));
            }
            if *id == "apps" || !is_valid_preflight_target_id(id) {
                return Some(Err("invalid preflight target id"));
            }
            let format = match parse_leaf(leaf) {
                Ok(f) => f,
                Err(e) => return Some(Err(e)),
            };
            Some(Ok(PreflightRoute::Target {
                id: (*id).to_owned(),
                format,
                json_link: format!("/{id}/.id-preflight.json"),
            }))
        }
        ["apps", id, leaf] => {
            if query.is_some() {
                return Some(Err("query parameters not allowed on app preflight route"));
            }
            if !is_valid_preflight_target_id(id) {
                return Some(Err("invalid preflight app id"));
            }
            let format = match parse_leaf(leaf) {
                Ok(f) => f,
                Err(e) => return Some(Err(e)),
            };
            Some(Ok(PreflightRoute::Target {
                id: (*id).to_owned(),
                format,
                json_link: format!("/apps/{id}/.id-preflight.json"),
            }))
        }
        _ => Some(Err("unrecognized preflight path shape")),
    }
}

/// Dispatch Gemini pre-flight endpoints BEFORE `path.trim_start_matches('/')`
/// normalization so `//.id-preflight` fails closed with status `59`.
#[must_use]
pub(crate) fn try_dispatch_preflight(
    registry: &GeminiRegistry,
    raw_path: &str,
    query: Option<&str>,
) -> Option<GeminiResponse> {
    let route = match parse_preflight_route(raw_path, query)? {
        Ok(r) => r,
        Err(reason) => return Some(bad_request(reason)),
    };

    let (manifest, format, json_link) = match route {
        PreflightRoute::Default { format } => {
            let Some(m) = registry.get_default_preflight() else {
                return Some(not_found("default preflight manifest not configured"));
            };
            (m, format, "/.id-preflight.json".to_owned())
        }
        PreflightRoute::Target {
            id,
            format,
            json_link,
        } => {
            let Some(m) = registry.get_preflight(&id) else {
                return Some(not_found("preflight manifest not registered"));
            };
            (m, format, json_link)
        }
    };

    if manifest.verify_digest().is_err() {
        return Some(GeminiResponse {
            status: 40,
            meta: "Temporary Failure: preflight manifest integrity check failed".to_owned(),
            body: String::new(),
        });
    }

    match format {
        PreflightFormat::Json => Some(manifest.to_canonical_json().map_or_else(
            |_err| GeminiResponse {
                status: 40,
                meta: "Temporary Failure: preflight manifest encoding failed".to_owned(),
                body: String::new(),
            },
            |body| GeminiResponse {
                status: 20,
                meta: PREFLIGHT_MEDIA_TYPE.to_owned(),
                body,
            },
        )),
        PreflightFormat::Gemtext => {
            let decl =
                gemini_platform_declaration(default_surface_identity(BuiltinSurface::Gemini), 1, 0);
            let body = render_gemini_parity_card(&manifest, &decl, &json_link);
            Some(GeminiResponse {
                status: 20,
                meta: "text/gemini".to_owned(),
                body,
            })
        }
    }
}
