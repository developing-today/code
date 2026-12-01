//! Standalone TLS Gemini (`gemini://`) platform server (`roc-gemini`) and
//! web-compat HTML gateway.
//!
//! Serves pure Roc apps natively over TLS 1.2/1.3 using Gemini status codes:
//! - `20 text/gemini` for Gemtext views
//! - `10 <prompt>` / `11 <prompt>` for standard and sensitive inputs
//! - `30 <url>` for redirects
//! - `51` / `59` for not-found and bad-request errors.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use id_core::world_presentation::{WorldSurface, parse_surface};
use id_platform_html::to_render_doc;
use id_render::lower_semantic::{
    HtmlLowerOptions, SemanticDoc, SemanticDocNode, lower_semantic_gemini, lower_semantic_html,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

/// One Gemini response produced by [`GeminiRegistry::dispatch_request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiResponse {
    /// Two-digit Gemini status code (`10`, `11`, `20`, `30`, `51`, `59`).
    pub status: u16,
    /// Status meta string (MIME type, prompt text, redirect URL, or error).
    pub meta: String,
    /// Optional Gemtext body (present only on `2x` responses).
    pub body: String,
}

impl GeminiResponse {
    /// Format into wire bytes: `<STATUS> <META>\r\n[<BODY>]`.
    #[must_use]
    pub fn to_wire_bytes(&self) -> Vec<u8> {
        let mut out = format!("{} {}\r\n", self.status, self.meta);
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

/// Shared registry of Gemini apps.
#[derive(Clone, Default)]
pub struct GeminiRegistry {
    apps: Arc<Mutex<BTreeMap<String, Arc<dyn GeminiAppDriver>>>>,
}

impl std::fmt::Debug for GeminiRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let count = self.apps.lock().map_or(0, |g| g.len());
        f.debug_struct("GeminiRegistry")
            .field("app_count", &count)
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
        let Some(after_scheme) = line.strip_prefix("gemini://") else {
            return GeminiResponse {
                status: 59,
                meta: "Bad Request: expected gemini:// URL".to_owned(),
                body: String::new(),
            };
        };
        let (_host, path_and_query) = match after_scheme.split_once('/') {
            Some((h, rest)) => (h, format!("/{rest}")),
            None => (after_scheme, "/".to_owned()),
        };
        let (path, query) = match path_and_query.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (path_and_query.as_str(), None),
        };

        let trimmed_path = path.trim_start_matches('/');
        if trimmed_path.is_empty() {
            let mut body = String::from("# id Gemini Platform\n\n");
            let names: Vec<String> = self
                .apps
                .lock()
                .map(|g| g.keys().cloned().collect())
                .unwrap_or_default();
            for name in names {
                let _ = writeln!(body, "=> /apps/{name} {name}");
            }
            return GeminiResponse {
                status: 20,
                meta: "text/gemini".to_owned(),
                body,
            };
        }

        let rest = trimmed_path.strip_prefix("apps/").unwrap_or(trimmed_path);
        let (app_id, sub_path) = match rest.split_once('/') {
            Some((a, sub)) => (a, format!("/{sub}")),
            None => (rest, "/".to_owned()),
        };

        let driver = self.apps.lock().ok().and_then(|g| g.get(app_id).cloned());
        let Some(driver) = driver else {
            return GeminiResponse {
                status: 51,
                meta: format!("Not Found: {app_id}"),
                body: String::new(),
            };
        };

        // Check if this is an input prompt route without a query yet (status 10/11)
        if sub_path.starts_with("/input/") && query.is_none() {
            let raw_preview = driver.handle_path("/", None);
            if let Ok(Some(WorldSurface::Semantic(surface))) = parse_surface(&raw_preview) {
                let doc = to_render_doc(&surface);
                let lowered = lower_semantic_gemini(&doc, &format!("/apps/{app_id}"));
                let full_route = format!("/apps/{app_id}{sub_path}");
                for (route, label, sensitive) in lowered.input_prompts {
                    if route == full_route {
                        return GeminiResponse {
                            status: if sensitive { 11 } else { 10 },
                            meta: label,
                            body: String::new(),
                        };
                    }
                }
            }
            return GeminiResponse {
                status: 10,
                meta: format!("Input for {sub_path}"),
                body: String::new(),
            };
        }

        let raw_view = driver.handle_path(&sub_path, query);
        let body = render_view_as_gemtext(app_id, &raw_view);
        GeminiResponse {
            status: 20,
            meta: "text/gemini".to_owned(),
            body,
        }
    }
}

/// Render a guest view string (`semantic/1` or plain text) into `text/gemini`.
#[must_use]
pub fn render_view_as_gemtext(app_id: &str, raw_view: &str) -> String {
    match parse_surface(raw_view) {
        Ok(Some(WorldSurface::Semantic(surface))) => {
            let doc = to_render_doc(&surface);
            lower_semantic_gemini(&doc, &format!("/apps/{app_id}")).body
        }
        Ok(Some(other)) => format!("# {app_id}\n\n{}\n", other.text_projection()),
        _ => format!("# {app_id}\n\n{raw_view}\n"),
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
            let label = parts.next().map(str::trim).filter(|s| !s.is_empty()).unwrap_or(url);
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
    let digest = Sha256::digest(&cert_der);
    let mut sha256_fingerprint = String::with_capacity(64);
    for byte in digest {
        let _ = write!(sha256_fingerprint, "{byte:02x}");
    }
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
                let mut buf = BufReader::new(reader);
                let mut line = String::new();
                if buf.read_line(&mut line).await.is_ok() {
                    let resp = reg.dispatch_request(&line);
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
    fn generates_self_signed_tls_identity_and_acceptor() {
        let id = generate_self_signed_tls(vec!["localhost".into(), "127.0.0.1".into()]).unwrap();
        assert_eq!(id.sha256_fingerprint.len(), 64);
        assert!(build_tls_acceptor(&id).is_ok());
    }
}
