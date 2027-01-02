//! Standalone TLS Gemini (`gemini://`) platform server (`roc-gemini`) and
//! web-compat HTML gateway.
//!
//! Serves pure Roc apps natively over TLS 1.2/1.3 using Gemini status codes:
//! - `10 <prompt>` / `11 <prompt>` for standard and sensitive inputs
//! - `20 text/gemini` for Gemtext views
//! - `30 <url>` for temporary redirects
//! - `40` for temporary failures
//! - `51` / `59` for not-found and bad-request errors
//! - `60` for client-certificate-required routes.
//!
//! ## Submodules
//!
//! - [`curator`] (#18845 slice 2): the `gemini-viewer` curator that files
//!   fetched Gemini pages and `=>` links under an `id_caps::creation_cap`
//!   grant with travelling provenance and visible quota handling.
//! - [`preflight`] (`IDEA-0452`/`IDEA-0539`, `IDEA-0579`): pre-connect
//!   metadata transport (`/.id-preflight`, `/.id-preflight.json`) and
//!   honest `roc-gemini` `PlatformDeclaration`.

pub mod curator;
pub mod preflight;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use id_caps::session_synth::WorldPreflightManifest;
use id_caps::world_caps::PROVIDER_REGISTRY;
use id_core::world_presentation::{WorldSurface, parse_surface};
use id_platform_html::to_render_doc;
use id_render::lower_semantic::{
    HtmlLowerOptions, SemanticDoc, SemanticDocNode, lower_semantic_gemini, lower_semantic_html,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error as RustlsError, SignatureScheme};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
pub use tokio_rustls::TlsAcceptor;
use tokio_rustls::TlsConnector;

const MAX_GEMINI_META_BYTES: usize = 1024;

fn sanitize_gemini_text(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !c.is_control() && c != '\u{2028}' && c != '\u{2029}')
        .collect()
}

fn sanitize_and_truncate_meta(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if out.len() + ch.len_utf8() > MAX_GEMINI_META_BYTES {
            break;
        }
        out.push(ch);
    }
    out
}

fn sanitize_gemtext_multiline(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for (idx, line) in raw.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        for ch in line.chars() {
            if !ch.is_control() && ch != '\u{2028}' && ch != '\u{2029}' {
                out.push(ch);
            }
        }
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// One Gemini response produced by [`GeminiRegistry::dispatch_request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiResponse {
    /// Two-digit Gemini status code (`10`, `11`, `20`, `30`, `40`, `51`, `59`, `60`).
    pub status: u16,
    /// Status meta string (MIME type, prompt text, redirect URL, or error).
    pub meta: String,
    /// Optional Gemtext body (present only on `2x` responses).
    pub body: String,
}

impl GeminiResponse {
    /// Format into wire bytes: `<STATUS> <META>\r\n[<BODY>]`, strictly enforcing
    /// the Gemini specification's 1024-byte `<META>` ceiling with CR/LF and
    /// control characters stripped on a valid UTF-8 boundary.
    #[must_use]
    pub fn to_wire_bytes(&self) -> Vec<u8> {
        let clean_meta = sanitize_and_truncate_meta(&self.meta);
        let mut out = format!("{} {}\r\n", self.status, clean_meta);
        if (20..30).contains(&self.status) {
            out.push_str(&self.body);
        }
        out.into_bytes()
    }
}

/// App driver plugged into a [`GeminiRegistry`].
pub trait GeminiAppDriver: Send + Sync {
    /// Handle a path and optional query string, returning a `semantic/1` JSON
    /// or plain-text view.
    fn handle_path(&self, path: &str, query: Option<&str>) -> String;
}

/// Shared registry of Gemini apps and optional verified pre-flight manifests.
#[derive(Clone, Default)]
pub struct GeminiRegistry {
    apps: Arc<Mutex<BTreeMap<String, Arc<dyn GeminiAppDriver>>>>,
    preflight_manifests: Arc<Mutex<BTreeMap<String, WorldPreflightManifest>>>,
    default_preflight: Arc<Mutex<Option<WorldPreflightManifest>>>,
}

impl std::fmt::Debug for GeminiRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.apps.lock().map_or(0, |g| g.len());
        let preflight_count = self.preflight_manifests.lock().map_or(0, |g| g.len());
        let has_default_preflight = self.default_preflight.lock().is_ok_and(|g| g.is_some());
        f.debug_struct("GeminiRegistry")
            .field("app_count", &count)
            .field("preflight_count", &preflight_count)
            .field("has_default_preflight", &has_default_preflight)
            .finish()
    }
}

impl GeminiRegistry {
    /// Create an empty Gemini registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register an app driver under `app_id`.
    pub fn register(&self, app_id: impl Into<String>, driver: Arc<dyn GeminiAppDriver>) {
        if let Ok(mut guard) = self.apps.lock() {
            guard.insert(app_id.into(), driver);
        }
    }

    /// Validate and register a content-addressed [`WorldPreflightManifest`]
    /// for `target_id` (failing closed on invalid ID or digest mismatch).
    pub fn register_preflight(
        &self,
        target_id: impl Into<String>,
        manifest: WorldPreflightManifest,
    ) -> Result<()> {
        let target_id = target_id.into();
        anyhow::ensure!(
            preflight::is_valid_preflight_target_id(&target_id),
            "invalid preflight target id `{target_id}`"
        );
        manifest
            .validate(&PROVIDER_REGISTRY)
            .context("preflight manifest failed validation")?;
        if let Ok(mut guard) = self.preflight_manifests.lock() {
            guard.insert(target_id, manifest);
        }
        Ok(())
    }

    /// Validate and set the default capsule [`WorldPreflightManifest`] served
    /// at `/.id-preflight` and `/.id-preflight.json`.
    pub fn set_default_preflight(&self, manifest: WorldPreflightManifest) -> Result<()> {
        manifest
            .validate(&PROVIDER_REGISTRY)
            .context("default preflight manifest failed validation")?;
        if let Ok(mut guard) = self.default_preflight.lock() {
            *guard = Some(manifest);
        }
        Ok(())
    }

    /// Atomically validate `manifest` and register both the app driver and its
    /// pre-flight manifest under `app_id`.
    pub fn register_with_preflight(
        &self,
        app_id: impl Into<String>,
        driver: Arc<dyn GeminiAppDriver>,
        manifest: WorldPreflightManifest,
    ) -> Result<()> {
        let app_id = app_id.into();
        self.register_preflight(app_id.clone(), manifest)?;
        self.register(app_id, driver);
        Ok(())
    }

    pub(crate) fn get_preflight(&self, target_id: &str) -> Option<WorldPreflightManifest> {
        self.preflight_manifests
            .lock()
            .ok()
            .and_then(|g| g.get(target_id).cloned())
    }

    pub(crate) fn get_default_preflight(&self) -> Option<WorldPreflightManifest> {
        self.default_preflight.lock().ok().and_then(|g| g.clone())
    }

    /// Parse and dispatch one Gemini request line (`gemini://host/path[?query]\r\n`).
    #[must_use]
    pub fn dispatch_request(&self, raw_line: &str) -> GeminiResponse {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        if line.is_empty() || line.len() > 1024 {
            return GeminiResponse {
                status: 59,
                meta: "Bad Request: empty or oversize URL".to_owned(),
                body: String::new(),
            };
        }
        if line.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return GeminiResponse {
                status: 59,
                meta: "Bad Request: control or whitespace characters in URL".to_owned(),
                body: String::new(),
            };
        }
        if line.contains('#') {
            return GeminiResponse {
                status: 59,
                meta: "Bad Request: URL fragments are not permitted".to_owned(),
                body: String::new(),
            };
        }
        let Some(after_scheme) = line.strip_prefix("gemini://") else {
            return GeminiResponse {
                status: 59,
                meta: "Bad Request: expected gemini:// URL".to_owned(),
                body: String::new(),
            };
        };
        let (authority, path_and_query) = match after_scheme.find(['/', '?']) {
            Some(idx) if after_scheme.as_bytes()[idx] == b'/' => {
                (&after_scheme[..idx], after_scheme[idx..].to_owned())
            }
            Some(idx) => (&after_scheme[..idx], format!("/{}", &after_scheme[idx..])),
            None => (after_scheme, "/".to_owned()),
        };
        if authority.contains('@') {
            return GeminiResponse {
                status: 59,
                meta: "Bad Request: userinfo is not permitted in gemini:// URLs".to_owned(),
                body: String::new(),
            };
        }
        let clean_authority = authority.to_owned();
        if clean_authority.is_empty() {
            return GeminiResponse {
                status: 59,
                meta: "Bad Request: missing host".to_owned(),
                body: String::new(),
            };
        }
        let (path, query) = match path_and_query.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (path_and_query.as_str(), None),
        };

        if let Some(resp) = preflight::try_dispatch_preflight(self, path, query) {
            return resp;
        }

        let trimmed_path = path.trim_start_matches('/');
        if trimmed_path.is_empty() {
            let mut body = String::from(concat!(
                "# id Gemini Platform\n\n",
                "## Overview\n\n",
                "Standalone app surface - not a world session: apps here run outside any world, with no world authority, history, or journal.\n\n",
                "* Native TLS 1.2/1.3 Gemini capsule (zero WebAssembly)\n",
                "* Supports Gemini status classes 1x through 6x\n",
                "> Served directly by id-platform-gemini with SHA-256 TOFU pinning.\n",
                "```txt\n",
                "gemini://localhost/ (Gemini platform capsule)\n",
                "```\n\n",
                "## Routes & Apps\n\n",
                "=> /input Standard Input Prompt\n",
                "=> /secret Sensitive Input Prompt\n",
                "=> /redirect Redirect to Root\n",
            ));
            if self.get_default_preflight().is_some() {
                body.push_str("=> /.id-preflight Platform behavior & capabilities\n");
            }
            let names: Vec<String> = self
                .apps
                .lock()
                .map(|g| g.keys().cloned().collect())
                .unwrap_or_default();
            for name in names {
                let clean_name = sanitize_gemini_text(&name);
                let _ = writeln!(body, "=> /apps/{clean_name} {clean_name}");
            }
            return GeminiResponse {
                status: 20,
                meta: "text/gemini".to_owned(),
                body,
            };
        }

        match trimmed_path {
            "input" => {
                return query.map_or_else(
                    || GeminiResponse {
                        status: 10,
                        meta: "Enter input".to_owned(),
                        body: String::new(),
                    },
                    |q| {
                        let clean_q = sanitize_gemini_text(q);
                        GeminiResponse {
                            status: 20,
                            meta: "text/gemini".to_owned(),
                            body: format!("# Input Received\n\nQuery: {clean_q}\n"),
                        }
                    },
                );
            }
            "secret" => {
                return query.map_or_else(
                    || GeminiResponse {
                        status: 11,
                        meta: "Enter sensitive input".to_owned(),
                        body: String::new(),
                    },
                    |_| GeminiResponse {
                        status: 20,
                        meta: "text/gemini".to_owned(),
                        body: "# Sensitive Input Received\n\nSecret accepted (redacted).\n"
                            .to_owned(),
                    },
                );
            }
            "redirect" => {
                return GeminiResponse {
                    status: 30,
                    meta: format!("gemini://{clean_authority}/"),
                    body: String::new(),
                };
            }
            "loop" => {
                return GeminiResponse {
                    status: 30,
                    meta: format!("gemini://{clean_authority}/loop"),
                    body: String::new(),
                };
            }
            "temp-fail" => {
                return GeminiResponse {
                    status: 40,
                    meta: "Temporary failure".to_owned(),
                    body: String::new(),
                };
            }
            "missing" => {
                return GeminiResponse {
                    status: 51,
                    meta: "Not Found".to_owned(),
                    body: String::new(),
                };
            }
            "cert-required" => {
                return GeminiResponse {
                    status: 60,
                    meta: "Client certificate required".to_owned(),
                    body: String::new(),
                };
            }
            _ => {}
        }

        let rest = trimmed_path.strip_prefix("apps/").unwrap_or(trimmed_path);
        let (app_id, sub_path) = match rest.split_once('/') {
            Some((a, sub)) => (a, format!("/{sub}")),
            None => (rest, "/".to_owned()),
        };

        let driver = self.apps.lock().ok().and_then(|g| g.get(app_id).cloned());
        let Some(driver) = driver else {
            let clean_id = sanitize_gemini_text(app_id);
            return GeminiResponse {
                status: 51,
                meta: sanitize_and_truncate_meta(&format!("Not Found: {clean_id}")),
                body: String::new(),
            };
        };

        let (base_route, inner_sub_path, session_preview_path) =
            extract_session_route(app_id, &sub_path);

        // Check if this is an input prompt route without a query yet (status 10/11)
        if (inner_sub_path == "/input" || inner_sub_path.starts_with("/input/")) && query.is_none() {
            let raw_preview = driver.handle_path(&session_preview_path, None);
            if let Ok(Some(WorldSurface::Semantic(surface))) = parse_surface(&raw_preview) {
                let doc = to_render_doc(&surface);
                let lowered = lower_semantic_gemini(&doc, &base_route);
                let full_route = format!("{base_route}{inner_sub_path}");
                for (route, label, sensitive) in lowered.input_prompts {
                    if route == full_route {
                        return GeminiResponse {
                            status: if sensitive { 11 } else { 10 },
                            meta: sanitize_and_truncate_meta(&label),
                            body: String::new(),
                        };
                    }
                }
            }
            return GeminiResponse {
                status: 10,
                meta: sanitize_and_truncate_meta(&format!("Input for {inner_sub_path}")),
                body: String::new(),
            };
        }

        let raw_view = driver.handle_path(&sub_path, query);
        let body = render_view_as_gemtext_with_base(app_id, &base_route, &raw_view);
        GeminiResponse {
            status: 20,
            meta: "text/gemini".to_owned(),
            body,
        }
    }
}

fn is_valid_session_id(sid: &str) -> bool {
    !sid.is_empty()
        && sid.len() <= 64
        && sid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn extract_session_route(app_id: &str, sub_path: &str) -> (String, String, String) {
    let clean_app = sanitize_gemini_text(app_id);
    if let Some(rest) = sub_path.strip_prefix("/s/") {
        let (sid, tail) = match rest.split_once('/') {
            Some((s, t)) => (s, format!("/{t}")),
            None => (rest, "/".to_owned()),
        };
        if is_valid_session_id(sid) {
            return (
                format!("/apps/{clean_app}/s/{sid}"),
                tail,
                format!("/s/{sid}"),
            );
        }
    }
    (
        format!("/apps/{clean_app}"),
        sub_path.to_owned(),
        "/".to_owned(),
    )
}

/// Render a guest view string (`semantic/1` or plain text) into `text/gemini`.
#[must_use]
pub fn render_view_as_gemtext(app_id: &str, raw_view: &str) -> String {
    let base_route = format!("/apps/{}", sanitize_gemini_text(app_id));
    render_view_as_gemtext_with_base(app_id, &base_route, raw_view)
}

fn render_view_as_gemtext_with_base(app_id: &str, base_route: &str, raw_view: &str) -> String {
    match parse_surface(raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = to_render_doc(&surface);
            lower_semantic_gemini(&doc, base_route).body
        }
        Ok(Some(other)) => {
            let clean_app = sanitize_gemini_text(app_id);
            let clean_body = sanitize_gemtext_multiline(&other.text_projection());
            format!("# {clean_app}\n\n{clean_body}\n")
        }
        _ => {
            let clean_app = sanitize_gemini_text(app_id);
            let clean_body = sanitize_gemtext_multiline(raw_view);
            format!("# {clean_app}\n\n{clean_body}\n")
        }
    }
}

/// Render a `text/gemini` document into semantic HTML5 for the
/// `/compat/gemini/{app}/{*path}` web compatibility gateway.
#[must_use]
pub fn gemtext_to_compat_html(app_id: &str, gemtext: &str) -> String {
    let mut children = Vec::new();
    for line in gemtext.lines() {
        if let Some(rest) = line.strip_prefix("### ") {
            children.push(SemanticDocNode::Element {
                kind: "heading".to_owned(),
                attrs: BTreeMap::from([("level".to_owned(), "3".to_owned())]),
                text: Some(rest.to_owned()),
                children: Vec::new(),
            });
        } else if let Some(rest) = line.strip_prefix("## ") {
            children.push(SemanticDocNode::Element {
                kind: "heading".to_owned(),
                attrs: BTreeMap::from([("level".to_owned(), "2".to_owned())]),
                text: Some(rest.to_owned()),
                children: Vec::new(),
            });
        } else if let Some(rest) = line.strip_prefix("# ") {
            children.push(SemanticDocNode::Element {
                kind: "heading".to_owned(),
                attrs: BTreeMap::from([("level".to_owned(), "1".to_owned())]),
                text: Some(rest.to_owned()),
                children: Vec::new(),
            });
        } else if let Some(rest) = line.strip_prefix("=> ") {
            let mut parts = rest.trim().splitn(2, char::is_whitespace);
            let url = parts.next().unwrap_or("/");
            let label = parts
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(url);
            let target = if url.starts_with("http://") || url.starts_with("https://") {
                url.to_owned()
            } else {
                format!("/compat/gemini/{}/{}", app_id, url.trim_start_matches('/'))
            };
            children.push(SemanticDocNode::Element {
                kind: "link".to_owned(),
                attrs: BTreeMap::from([("to".to_owned(), target)]),
                text: Some(label.to_owned()),
                children: Vec::new(),
            });
        } else if let Some(rest) = line.strip_prefix("* ") {
            children.push(SemanticDocNode::Element {
                kind: "item".to_owned(),
                attrs: BTreeMap::new(),
                text: Some(rest.to_owned()),
                children: Vec::new(),
            });
        } else if let Some(rest) = line.strip_prefix("> ") {
            children.push(SemanticDocNode::Element {
                kind: "note".to_owned(),
                attrs: BTreeMap::new(),
                text: Some(rest.to_owned()),
                children: Vec::new(),
            });
        } else if !line.trim().is_empty() {
            children.push(SemanticDocNode::Element {
                kind: "text".to_owned(),
                attrs: BTreeMap::new(),
                text: Some(line.to_owned()),
                children: Vec::new(),
            });
        }
    }

    let doc = SemanticDoc {
        title: format!("Gemini: {app_id}"),
        root: SemanticDocNode::Element {
            kind: "page".to_owned(),
            attrs: BTreeMap::from([("title".to_owned(), format!("Gemini Compat — {app_id}"))]),
            text: None,
            children,
        },
        actions: Vec::new(),
    };
    lower_semantic_html(
        &doc,
        &HtmlLowerOptions {
            action_route: format!("/compat/gemini/{app_id}"),
            full_document: true,
            wasm_embed_script: None,
        },
    )
}

/// Generated self-signed TLS identity for a Gemini server, with its lowercase
/// hex SHA-256 certificate fingerprint (for TOFU pinning).
#[derive(Debug, Clone)]
pub struct GeminiTlsIdentity {
    /// DER-encoded leaf certificate.
    pub cert_der: Vec<u8>,
    /// PKCS#8 DER-encoded private key.
    pub key_der: Vec<u8>,
    /// Lowercase hex SHA-256 fingerprint of `cert_der`.
    pub sha256_fingerprint: String,
}

/// Generate a self-signed TLS certificate for the given subject alternative
/// names (e.g., `["localhost", "127.0.0.1"]`).
pub fn generate_self_signed_tls(san_names: Vec<String>) -> Result<GeminiTlsIdentity> {
    let certified = rcgen::generate_simple_self_signed(san_names)
        .context("generate self-signed Gemini TLS certificate")?;
    let cert_der = certified.cert.der().to_vec();
    let key_der = certified.signing_key.serialize_der();
    let sha256_fingerprint = sha256_hex(&cert_der);
    Ok(GeminiTlsIdentity {
        cert_der,
        key_der,
        sha256_fingerprint,
    })
}

/// Build a [`TlsAcceptor`] from a [`GeminiTlsIdentity`].
pub fn build_tls_acceptor(identity: &GeminiTlsIdentity) -> Result<TlsAcceptor> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let certs = vec![CertificateDer::from(identity.cert_der.clone())];
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identity.key_der.clone()));
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .context("build Gemini rustls ServerConfig")?;
    Ok(TlsAcceptor::from(Arc::new(config)))
}

#[derive(Debug)]
struct TofuAcceptAnyCert {
    supported_algs: WebPkiSupportedAlgorithms,
    captured_sha256: Arc<Mutex<Option<String>>>,
}

impl ServerCertVerifier for TofuAcceptAnyCert {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, RustlsError> {
        let fingerprint = sha256_hex(end_entity.as_ref());
        let mut guard = self
            .captured_sha256
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(fingerprint);
        drop(guard);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.supported_algs)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.supported_algs)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.supported_algs.supported_schemes()
    }
}

/// Fetch one `gemini://` request over TLS 1.2/1.3 using TOFU (no `WebPKI` CA
/// verification, while verifying TLS handshake signatures), returning
/// `(leaf_cert_sha256_hex, raw_response_bytes)`.
pub async fn fetch_gemini_tofu(
    addr: SocketAddr,
    server_name: &str,
    request_url: &str,
) -> Result<(String, Vec<u8>)> {
    let provider = rustls::crypto::ring::default_provider();
    let supported_algs = provider.signature_verification_algorithms;
    let _ = provider.install_default();

    let captured_sha256 = Arc::new(Mutex::new(None));
    let verifier = Arc::new(TofuAcceptAnyCert {
        supported_algs,
        captured_sha256: Arc::clone(&captured_sha256),
    });
    let client_config = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(client_config));

    let tcp = TcpStream::connect(addr)
        .await
        .with_context(|| format!("connect Gemini TCP socket {addr}"))?;
    let sni = ServerName::try_from(server_name.to_owned())
        .with_context(|| format!("invalid Gemini TLS server name {server_name:?}"))?;
    let mut tls = connector
        .connect(sni, tcp)
        .await
        .context("Gemini TLS handshake failed")?;

    let wire_req = if request_url.ends_with("\r\n") {
        request_url.to_owned()
    } else {
        format!("{request_url}\r\n")
    };
    tls.write_all(wire_req.as_bytes())
        .await
        .context("write Gemini request")?;
    tls.flush().await.context("flush Gemini request")?;

    let mut response = Vec::new();
    match tls.read_to_end(&mut response).await {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof && !response.is_empty() => {}
        Err(err) => return Err(err).context("read Gemini response"),
    }

    let fingerprint = captured_sha256
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .context("missing peer leaf certificate during Gemini TLS handshake")?;
    Ok((fingerprint, response))
}

/// Serve TLS `gemini://` requests on `listener`.
pub async fn serve_gemini(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    registry: GeminiRegistry,
) -> Result<()> {
    loop {
        let (stream, _) = listener.accept().await?;
        let acc = acceptor.clone();
        let reg = registry.clone();
        tokio::spawn(async move {
            if let Ok(tls) = acc.accept(stream).await {
                let (reader, mut writer) = tokio::io::split(tls);
                let mut buf = BufReader::new(reader.take(2049));
                let mut raw = Vec::new();
                if let Ok(n) = buf.read_until(b'\n', &mut raw).await {
                    if n == 0 {
                        return;
                    }
                    let resp = std::str::from_utf8(&raw).map_or_else(
                        |_| GeminiResponse {
                            status: 59,
                            meta: "Bad Request: invalid UTF-8".to_owned(),
                            body: String::new(),
                        },
                        |line| reg.dispatch_request(line),
                    );
                    let _ = writer.write_all(&resp.to_wire_bytes()).await;
                    let _ = writer.shutdown().await;
                }
            }
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    struct EchoGeminiApp;
    impl GeminiAppDriver for EchoGeminiApp {
        fn handle_path(&self, path: &str, query: Option<&str>) -> String {
            let q = query.unwrap_or("");
            format!(
                r#"{{"kind":"semantic","version":1,"title":"Capsule","root":{{"kind":"page","attrs":{{"title":"Path {path}"}},"children":[{{"kind":"text","text":"Query={q}"}},{{"kind":"field","attrs":{{"name":"secret","label":"Enter PIN","kind":"secret"}}}}]}},"actions":[]}}"#
            )
        }
    }

    #[test]
    fn dispatches_20_gemtext_and_11_sensitive_prompt_and_compat_html() {
        let reg = GeminiRegistry::new();
        reg.register("vault", Arc::new(EchoGeminiApp));

        let r20 = reg.dispatch_request("gemini://localhost/apps/vault\r\n");
        assert_eq!(r20.status, 20);
        assert_eq!(r20.meta, "text/gemini");
        assert!(r20.body.contains("# Capsule"));
        assert!(r20.body.contains("=> /apps/vault/input/secret"));

        let r11 = reg.dispatch_request("gemini://localhost/apps/vault/input/secret\r\n");
        assert_eq!(r11.status, 11);
        assert_eq!(r11.meta, "Enter PIN");

        let r51 = reg.dispatch_request("gemini://localhost/apps/missing\r\n");
        assert_eq!(r51.status, 51);

        let html = gemtext_to_compat_html("vault", &r20.body);
        assert!(html.contains("Capsule"));
        assert!(!html.contains("WebAssembly"));
    }

    #[test]
    fn root_gemtext_declares_standalone_non_world_surface() {
        // Oracle: #18621 acceptance — the Gemini root, visible before a
        // client opens any app, declares this platform a separate,
        // non-world surface.
        let reg = GeminiRegistry::new();
        let root = reg.dispatch_request("gemini://localhost/\r\n");
        assert_eq!(root.status, 20);
        assert!(
            root.body.contains("not a world session"),
            "root gemtext must declare the non-world surface: {}",
            root.body
        );
        assert!(
            root.body
                .contains("no world authority, history, or journal")
        );
    }

    #[test]
    fn generates_self_signed_tls_identity_and_acceptor() {
        let id = generate_self_signed_tls(vec!["localhost".into(), "127.0.0.1".into()]).unwrap();
        assert_eq!(id.sha256_fingerprint.len(), 64);
        assert!(build_tls_acceptor(&id).is_ok());
    }

    #[test]
    fn root_gemtext_and_all_builtin_status_routes_are_spec_compliant() {
        let reg = GeminiRegistry::new();
        reg.register("vault", Arc::new(EchoGeminiApp));

        let root = reg.dispatch_request("gemini://localhost:1965/\r\n");
        assert_eq!(root.status, 20);
        assert_eq!(root.meta, "text/gemini");
        assert!(!root.body.contains('\x1b'));
        assert!(!root.body.contains('\u{009b}'));
        let heading_count = root.body.lines().filter(|l| l.starts_with('#')).count();
        assert!(heading_count >= 2, "expected >= 2 headings: {}", root.body);
        assert!(root.body.lines().any(|l| l.starts_with("# ")));
        assert!(root.body.lines().any(|l| l.starts_with("## ")));
        assert!(root.body.lines().any(|l| l.starts_with("=> /apps/vault ")));
        assert!(root.body.lines().any(|l| l.starts_with("=> /input ")));
        assert!(root.body.lines().any(|l| l.starts_with("* ")));
        assert!(root.body.lines().any(|l| l.starts_with("> ")));
        let fence_count = root.body.lines().filter(|l| l.starts_with("```")).count();
        assert_eq!(fence_count, 2, "expected closed preformatted fence block");

        let cases = [
            ("gemini://localhost:1965/input\r\n", 10u16, None),
            ("gemini://localhost:1965/secret\r\n", 11, None),
            (
                "gemini://localhost:1965/redirect\r\n",
                30,
                Some("gemini://localhost:1965/"),
            ),
            (
                "gemini://localhost:1965/loop\r\n",
                30,
                Some("gemini://localhost:1965/loop"),
            ),
            ("gemini://localhost:1965/temp-fail\r\n", 40, None),
            ("gemini://localhost:1965/missing\r\n", 51, None),
            ("gemini://localhost:1965/cert-required\r\n", 60, None),
            ("gemini://localhost:1965/bad\x1burl\r\n", 59, None),
        ];
        for (url, expected_status, expected_meta) in cases {
            let resp = reg.dispatch_request(url);
            assert_eq!(resp.status, expected_status, "url={url:?}");
            assert!(
                resp.body.is_empty(),
                "non-2x body must be empty for {url:?}"
            );
            if let Some(meta) = expected_meta {
                assert_eq!(resp.meta, meta, "url={url:?}");
            }
            let wire = String::from_utf8(resp.to_wire_bytes()).unwrap();
            assert!(!wire.contains('\x1b'));
            assert!(wire.ends_with("\r\n"));
            let (_header, after_crlf) = wire.split_once("\r\n").unwrap();
            assert!(
                after_crlf.is_empty(),
                "non-2x wire bytes must have empty body for {url:?}"
            );
        }

        let input_echo = reg.dispatch_request("gemini://localhost:1965/input?hello\r\n");
        assert_eq!(input_echo.status, 20);
        assert_eq!(input_echo.meta, "text/gemini");
        assert!(input_echo.body.contains("hello"));

        let secret_masked = reg.dispatch_request("gemini://localhost:1965/secret?topsecret\r\n");
        assert_eq!(secret_masked.status, 20);
        assert_eq!(secret_masked.meta, "text/gemini");
        assert!(!secret_masked.body.contains("topsecret"));
    }

    #[tokio::test]
    async fn live_tls_serve_gemini_and_fetch_gemini_tofu_verify_sha256() {
        let reg = GeminiRegistry::new();
        reg.register("vault", Arc::new(EchoGeminiApp));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let tls_id =
            generate_self_signed_tls(vec!["localhost".into(), "127.0.0.1".into()]).unwrap();
        let expected_fp = tls_id.sha256_fingerprint.clone();
        let acceptor = build_tls_acceptor(&tls_id).unwrap();
        let handle = tokio::spawn(serve_gemini(listener, acceptor, reg));

        let (fp_root, raw_root) =
            fetch_gemini_tofu(addr, "localhost", &format!("gemini://{addr}/"))
                .await
                .unwrap();
        assert_eq!(fp_root, expected_fp);
        let root_text = String::from_utf8(raw_root).unwrap();
        assert!(root_text.starts_with("20 text/gemini\r\n"));
        assert!(root_text.contains("# id Gemini Platform"));
        assert!(root_text.contains("=> /apps/vault vault"));

        let (fp_redir, raw_redir) =
            fetch_gemini_tofu(addr, "localhost", &format!("gemini://{addr}/redirect"))
                .await
                .unwrap();
        assert_eq!(fp_redir, expected_fp);
        assert_eq!(
            String::from_utf8(raw_redir).unwrap(),
            format!("30 gemini://{addr}/\r\n")
        );

        let (fp_missing, raw_missing) =
            fetch_gemini_tofu(addr, "localhost", &format!("gemini://{addr}/missing"))
                .await
                .unwrap();
        assert_eq!(fp_missing, expected_fp);
        assert_eq!(String::from_utf8(raw_missing).unwrap(), "51 Not Found\r\n");

        // Raw invalid UTF-8 bytes over TLS must yield Gemini 59 (not 0-byte EOF).
        let provider = rustls::crypto::ring::default_provider();
        let supported_algs = provider.signature_verification_algorithms;
        let _ = provider.install_default();
        let verifier = Arc::new(TofuAcceptAnyCert {
            supported_algs,
            captured_sha256: Arc::new(Mutex::new(None)),
        });
        let client_cfg = rustls::ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(verifier)
            .with_no_client_auth();
        let connector = TlsConnector::from(Arc::new(client_cfg));
        let tcp = TcpStream::connect(addr).await.unwrap();
        let sni = ServerName::try_from("localhost".to_owned()).unwrap();
        let mut tls = connector.connect(sni, tcp).await.unwrap();
        tls.write_all(b"gemini://localhost/\xff\xfe\r\n")
            .await
            .unwrap();
        tls.flush().await.unwrap();
        let mut bad_utf8_resp = Vec::new();
        if let Err(err) = tls.read_to_end(&mut bad_utf8_resp).await {
            assert!(
                err.kind() == std::io::ErrorKind::UnexpectedEof && !bad_utf8_resp.is_empty(),
                "unexpected TLS read error: {err}"
            );
        }
        let bad_utf8_text = String::from_utf8(bad_utf8_resp).unwrap();
        assert!(
            bad_utf8_text.starts_with("59 "),
            "expected 59 for invalid UTF-8 request, got: {bad_utf8_text:?}"
        );
        let (_, body) = bad_utf8_text.split_once("\r\n").unwrap();
        assert_eq!(body, "");

        handle.abort();
    }

    #[test]
    fn enforces_empty_authority_59_meta_1024_byte_cap_utf8_truncation_and_esc_stripping() {
        let reg = GeminiRegistry::new();

        // 1. Exact 1024-byte empty-authority URL (`gemini:///` + 1014 'x's) -> 59 with empty body.
        let empty_auth_url = format!("gemini:///{}\r\n", "x".repeat(1014));
        assert_eq!(empty_auth_url.trim_end().len(), 1024);
        let r_empty = reg.dispatch_request(&empty_auth_url);
        assert_eq!(r_empty.status, 59);
        assert_eq!(r_empty.body, "");
        let wire_empty = String::from_utf8(r_empty.to_wire_bytes()).unwrap();
        assert!(wire_empty.starts_with("59 "));
        assert!(wire_empty.ends_with("\r\n"));
        assert_eq!(wire_empty.split_once("\r\n").unwrap().1, "");

        // 2. Exact 1024-byte valid-authority unknown URL (`gemini://localhost/` + 1005 'x's) -> 51
        //    whose wire <META> is <= 1024 bytes (total header before \r\n <= 1027 bytes) and empty body.
        let long_valid_url = format!("gemini://localhost/{}\r\n", "x".repeat(1005));
        assert_eq!(long_valid_url.trim_end().len(), 1024);
        let r_long = reg.dispatch_request(&long_valid_url);
        assert_eq!(r_long.status, 51);
        assert_eq!(r_long.body, "");
        let wire_long = String::from_utf8(r_long.to_wire_bytes()).unwrap();
        let (header, body) = wire_long.split_once("\r\n").unwrap();
        assert_eq!(body, "");
        assert!(
            header.len() <= 1027,
            "header before CRLF exceeded 1027 bytes: {}",
            header.len()
        );
        let (_, meta) = header.split_once(' ').unwrap();
        assert!(
            meta.len() <= 1024,
            "META exceeded 1024 bytes: {}",
            meta.len()
        );

        // Also test exact 1024-byte short-host URL (`gemini://a/` + 1013 'x's -> "Not Found: " + 1013 = 1024).
        let short_host_url = format!("gemini://a/{}\r\n", "x".repeat(1013));
        assert_eq!(short_host_url.trim_end().len(), 1024);
        let r_short = reg.dispatch_request(&short_host_url);
        assert_eq!(r_short.status, 51);
        let wire_short = String::from_utf8(r_short.to_wire_bytes()).unwrap();
        let (hdr_short, body_short) = wire_short.split_once("\r\n").unwrap();
        assert_eq!(body_short, "");
        assert!(hdr_short.len() <= 1027);

        // 3. Multi-byte UTF-8 truncation boundary + CR/LF & control char stripping in to_wire_bytes().
        // 300 x 4-byte emoji = 1200 bytes > 1024 -> truncates cleanly at 256 * 4 = 1024 bytes,
        // and with 1 leading ASCII byte -> 1 + 255 * 4 = 1021 bytes without splitting codepoints.
        let oversized_utf8 = GeminiResponse {
            status: 51,
            meta: format!("A{}\r\n\x1b[31m\u{009b}2J", "😀".repeat(300)),
            body: "ignored on non-2x".to_owned(),
        };
        let wire_utf8 = String::from_utf8(oversized_utf8.to_wire_bytes()).unwrap();
        let (hdr_utf8, body_utf8) = wire_utf8.split_once("\r\n").unwrap();
        assert_eq!(body_utf8, "");
        assert!(hdr_utf8.len() <= 1027);
        let (_, meta_utf8) = hdr_utf8.split_once(' ').unwrap();
        assert_eq!(meta_utf8.len(), 1021);
        assert!(!meta_utf8.contains('\r'));
        assert!(!meta_utf8.contains('\n'));
        assert!(!meta_utf8.contains('\x1b'));
        assert!(!meta_utf8.contains('\u{009b}'));

        // 4. Plain-text fallback in render_view_as_gemtext strips 0x1B and U+009B control bytes.
        let plain = render_view_as_gemtext("demo", "line1\x1b[31mRED\x1b[0m\nline2\u{009b}2J");
        assert!(!plain.contains('\x1b'));
        assert!(!plain.contains('\u{009b}'));
        assert!(plain.contains("# demo\n\n"));
        assert!(plain.contains("line1"));
        assert!(plain.contains("line2"));
    }

    #[test]
    fn rejects_userinfo_fragments_whitespace_and_supports_root_query_without_slash() {
        let reg = GeminiRegistry::new();

        for bad in [
            "gemini://user:pass@localhost/\r\n",
            "gemini://localhost/#frag\r\n",
            "gemini://local host/\r\n",
        ] {
            let resp = reg.dispatch_request(bad);
            assert_eq!(resp.status, 59, "expected 59 for {bad:?}");
            assert_eq!(resp.body, "");
        }

        let root_query = reg.dispatch_request("gemini://localhost?hello=world\r\n");
        assert_eq!(root_query.status, 20);
        assert!(root_query.body.contains("# id Gemini Platform"));
    }

    #[test]
    fn session_scoped_routes_preserve_sid_in_links_and_trigger_input_prompts() {
        struct SessionFormDriver;
        impl GeminiAppDriver for SessionFormDriver {
            fn handle_path(&self, _path: &str, _query: Option<&str>) -> String {
                r#"{"kind":"semantic","version":1,"title":"Login","root":{"kind":"page","children":[{"kind":"field","attrs":{"name":"user","label":"Username"}},{"kind":"field","attrs":{"name":"secret","label":"Passphrase","kind":"secret"}}]},"actions":[{"id":"go","action":"submit","label":"Submit"}]}"#
                    .to_owned()
            }
        }

        let reg = GeminiRegistry::new();
        reg.register("auth", Arc::new(SessionFormDriver));

        // 1. Rendered links on /apps/auth/s/sess-42 preserve /s/sess-42.
        let view = reg.dispatch_request("gemini://localhost/apps/auth/s/sess-42\r\n");
        assert_eq!(view.status, 20);
        assert!(
            view.body.contains("/apps/auth/s/sess-42/input/user"),
            "expected session-scoped user input link in:\n{}",
            view.body
        );
        assert!(
            view.body.contains("/apps/auth/s/sess-42/input/secret"),
            "expected session-scoped secret input link in:\n{}",
            view.body
        );
        assert!(
            view.body.contains("/apps/auth/s/sess-42/action/submit"),
            "expected session-scoped action link in:\n{}",
            view.body
        );
        assert!(
            !view.body.contains("=> /apps/auth/input/"),
            "must not drop /s/<sid> from rendered links:\n{}",
            view.body
        );

        // 2. Queryless /s/<sid>/input/<field> triggers status 10 (normal) and 11 (sensitive).
        let prompt_user =
            reg.dispatch_request("gemini://localhost/apps/auth/s/sess-42/input/user\r\n");
        assert_eq!(prompt_user.status, 10);
        assert_eq!(prompt_user.meta, "Username");
        assert!(prompt_user.body.is_empty());

        let prompt_secret =
            reg.dispatch_request("gemini://localhost/apps/auth/s/sess-42/input/secret\r\n");
        assert_eq!(prompt_secret.status, 11);
        assert_eq!(prompt_secret.meta, "Passphrase");
        assert!(prompt_secret.body.is_empty());
    }
}
