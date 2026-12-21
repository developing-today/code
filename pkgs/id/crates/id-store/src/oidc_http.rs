//! The HTTPS legs of the authorizer's OIDC login (#13710): an
//! [`OidcProvider`] that talks to a real provider.
//!
//! [`HttpOidcProvider::discover`] reads the provider's discovery
//! document (`<issuer>/.well-known/openid-configuration`, OIDC
//! Discovery 1.0 §4), checks that the document names the
//! configured issuer exactly (§4.3, so a document served for one issuer
//! cannot point a login at another), and takes the authorization,
//! token and JWKS endpoints from it. Every endpoint must be `https`
//! (plain `http` only on a loopback host, for tests and local
//! providers).
//!
//! The token request is a form POST; when the client was registered
//! with a secret (Google issues one even to PKCE clients), it is sent
//! as HTTP Basic (`client_secret_basic`). The secret is held in memory
//! only and never printed. The JWKS is cached for a short time, so a
//! burst of logins makes one fetch. No request follows a redirect, and
//! every response body is read under a byte cap.

use std::fmt;
use std::fmt::Write as _;
use std::io::Read as _;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow, bail};
use id_core::oidc_login::IdTokenPolicy;
use serde_json::Value as Json;

use crate::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcConfig, OidcProvider, secure_url};

/// Largest discovery document or JWKS read, in bytes.
pub const MAX_DOCUMENT_BYTES: usize = 64 * 1024;

/// How long a fetched JWKS is reused before it is fetched again.
pub const JWKS_CACHE_TTL: Duration = Duration::from_secs(300);

/// Connect timeout for every provider request.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Whole-request timeout for every provider request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// The endpoints a discovery document names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderEndpoints {
    /// The exact issuer the document is for.
    pub issuer: String,
    /// Where the user agent is sent to log in.
    pub authorization_endpoint: String,
    /// Where the code is exchanged.
    pub token_endpoint: String,
    /// Where the signing keys are published.
    pub jwks_uri: String,
}

impl ProviderEndpoints {
    /// Parse a discovery document fetched for `issuer`.
    ///
    /// # Errors
    ///
    /// A document that is not a JSON object, names another issuer,
    /// lacks an endpoint, or names an endpoint that is not `https`
    /// (or `http` on a loopback host).
    pub fn parse(document: &str, issuer: &str) -> Result<Self> {
        let parsed: Json = serde_json::from_str(document)
            .map_err(|_err| anyhow!("OIDC discovery document is not JSON"))?;
        let field = |name: &'static str| -> Result<String> {
            parsed
                .get(name)
                .and_then(Json::as_str)
                .map(str::to_owned)
                .ok_or_else(|| anyhow!("OIDC discovery document has no `{name}`"))
        };
        let named = field("issuer")?;
        if named != issuer {
            bail!("OIDC discovery document is for another issuer");
        }
        let endpoints = Self {
            issuer: named,
            authorization_endpoint: field("authorization_endpoint")?,
            token_endpoint: field("token_endpoint")?,
            jwks_uri: field("jwks_uri")?,
        };
        for (what, url) in [
            ("token endpoint", &endpoints.token_endpoint),
            ("JWKS URI", &endpoints.jwks_uri),
        ] {
            if !secure_url(url) {
                bail!("OIDC {what} must be an https URL (or http on a loopback host)");
            }
        }
        Ok(endpoints)
    }
}

/// The URL of `issuer`'s discovery document.
pub fn discovery_url(issuer: &str) -> String {
    format!(
        "{}/.well-known/openid-configuration",
        issuer.trim_end_matches('/')
    )
}

/// An [`OidcProvider`] over HTTPS for one provider and one client.
pub struct HttpOidcProvider {
    client: reqwest::blocking::Client,
    endpoints: ProviderEndpoints,
    client_id: String,
    client_secret: Option<String>,
    jwks: Mutex<Option<(Instant, String)>>,
}

impl fmt::Debug for HttpOidcProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpOidcProvider")
            .field("endpoints", &self.endpoints)
            .field("client_id", &self.client_id)
            .field("client_secret", &self.client_secret.as_ref().map(|_| ".."))
            .finish_non_exhaustive()
    }
}

impl HttpOidcProvider {
    /// Discover `issuer`'s endpoints and build the relying-party
    /// configuration and provider for `client_id`, redirecting to
    /// `redirect_uri`.
    ///
    /// # Errors
    ///
    /// The discovery fetch fails, or the document or the resulting
    /// configuration is refused (see [`ProviderEndpoints::parse`] and
    /// [`OidcConfig::validate`]).
    pub fn discover(
        issuer: &str,
        client_id: &str,
        client_secret: Option<String>,
        redirect_uri: &str,
        leeway_secs: u64,
    ) -> Result<(OidcConfig, Self)> {
        if !secure_url(issuer) {
            bail!("OIDC issuer must be an https URL (or http on a loopback host)");
        }
        let client = http_client()?;
        let document =
            get_capped(&client, &discovery_url(issuer)).context("OIDC discovery fetch failed")?;
        let endpoints = ProviderEndpoints::parse(&document, issuer)?;
        let config = OidcConfig {
            authorization_endpoint: endpoints.authorization_endpoint.clone(),
            redirect_uri: redirect_uri.to_owned(),
            policy: IdTokenPolicy {
                issuer: endpoints.issuer.clone(),
                client_id: client_id.to_owned(),
                leeway_secs,
            },
        };
        config.validate()?;
        let provider = Self {
            client,
            endpoints,
            client_id: client_id.to_owned(),
            client_secret,
            jwks: Mutex::new(None),
        };
        Ok((config, provider))
    }

    /// The endpoints discovery found.
    pub const fn endpoints(&self) -> &ProviderEndpoints {
        &self.endpoints
    }
}

impl OidcProvider for HttpOidcProvider {
    fn exchange_code(&self, body: &str) -> Result<String> {
        let mut request = self
            .client
            .post(&self.endpoints.token_endpoint)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .body(body.to_owned());
        if let Some(secret) = &self.client_secret {
            request = request.basic_auth(
                form_component(&self.client_id),
                Some(form_component(secret)),
            );
        }
        let response = request.send().map_err(|err| transport(&err))?;
        let status = response.status();
        let text = read_capped(response, MAX_TOKEN_RESPONSE_BYTES)?;
        // OAuth error answers (RFC 6749 §5.2) come back as 400/401 with
        // a JSON body; the caller's parser refuses them by `error`.
        if status.is_success() || status.as_u16() == 400 || status.as_u16() == 401 {
            Ok(text)
        } else {
            bail!("OIDC token endpoint answered {status}")
        }
    }

    fn jwks(&self) -> Result<String> {
        let mut cached = self
            .jwks
            .lock()
            .map_err(|_err| anyhow!("OIDC JWKS cache lock poisoned"))?;
        if let Some((fetched, document)) = cached.as_ref()
            && fetched.elapsed() < JWKS_CACHE_TTL
        {
            return Ok(document.clone());
        }
        let document = get_capped(&self.client, &self.endpoints.jwks_uri)?;
        *cached = Some((Instant::now(), document.clone()));
        drop(cached);
        Ok(document)
    }
}

fn http_client() -> Result<reqwest::blocking::Client> {
    reqwest::blocking::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|err| transport(&err))
}

fn get_capped(client: &reqwest::blocking::Client, url: &str) -> Result<String> {
    let response = client
        .get(url)
        .header("Accept", "application/json")
        .send()
        .map_err(|err| transport(&err))?;
    let status = response.status();
    if !status.is_success() {
        bail!("OIDC provider answered {status}");
    }
    read_capped(response, MAX_DOCUMENT_BYTES)
}

fn read_capped(response: reqwest::blocking::Response, cap: usize) -> Result<String> {
    if response
        .content_length()
        .is_some_and(|declared| declared > cap as u64)
    {
        bail!("OIDC provider response is too large");
    }
    let mut bytes = Vec::new();
    response
        .take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| anyhow!("OIDC provider response read failed: {err}"))?;
    if bytes.len() > cap {
        bail!("OIDC provider response is too large");
    }
    String::from_utf8(bytes).map_err(|_err| anyhow!("OIDC provider response is not UTF-8"))
}

/// `client_secret_basic` form-encodes the id and secret before Basic
/// encoding (RFC 6749 §2.3.1).
fn form_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'*') {
            out.push(char::from(byte));
        } else if byte == b' ' {
            out.push('+');
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn transport(err: &reqwest::Error) -> anyhow::Error {
    // reqwest errors can carry the full URL; the endpoints are public
    // provider URLs, but keep the message to the failure kind.
    let kind = if err.is_timeout() {
        "timed out"
    } else if err.is_connect() {
        "connection failed"
    } else if err.is_redirect() {
        "redirect refused"
    } else {
        "request failed"
    };
    anyhow!("OIDC provider {kind}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use base64::Engine as _;

    use super::*;

    /// One recorded request: method, path, headers, body.
    #[derive(Debug, Clone)]
    struct Seen {
        line: String,
        headers: Vec<String>,
        body: String,
    }

    /// A loopback HTTP server answering every request with `answer`.
    struct Stub {
        base: String,
        hits: Arc<AtomicUsize>,
        seen: Arc<Mutex<Vec<Seen>>>,
    }

    fn stub(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (thread_hits, thread_seen) = (Arc::clone(&hits), Arc::clone(&seen));
        std::thread::spawn(move || {
            // One request per connection. A client that hangs up early
            // (an over-cap answer) only ends that connection.
            let serve = |stream: std::net::TcpStream| -> std::io::Result<()> {
                let mut writer = stream.try_clone()?;
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                reader.read_line(&mut line)?;
                let mut headers = Vec::new();
                let mut length = 0usize;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header)?;
                    let header = header.trim_end().to_owned();
                    if header.is_empty() {
                        break;
                    }
                    if let Some((name, value)) = header.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                    headers.push(header);
                }
                let mut body = vec![0; length];
                std::io::Read::read_exact(&mut reader, &mut body)?;
                thread_hits.fetch_add(1, Ordering::SeqCst);
                let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                thread_seen.lock().unwrap().push(Seen {
                    line: line.trim_end().to_owned(),
                    headers,
                    body: String::from_utf8_lossy(&body).into_owned(),
                });
                let (status, text) = answer(&path);
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
                    text.len()
                );
                writer.write_all(reply.as_bytes())
            };
            for stream in listener.incoming().flatten() {
                let _ = serve(stream);
            }
        });
        Stub { base, hits, seen }
    }

    fn discovery(base: &str) -> String {
        serde_json::json!({
            "issuer": base,
            "authorization_endpoint": format!("{base}/authorize"),
            "token_endpoint": format!("{base}/token"),
            "jwks_uri": format!("{base}/jwks"),
        })
        .to_string()
    }

    /// A provider stub that answers discovery, token and JWKS paths.
    fn provider_stub() -> Stub {
        let base = Arc::new(Mutex::new(String::new()));
        let answer_base = Arc::clone(&base);
        let server = stub(move |path| {
            let base = answer_base.lock().unwrap().clone();
            match path {
                "/.well-known/openid-configuration" => (200, discovery(&base)),
                "/token" => (
                    200,
                    r#"{"id_token":"a.b.c","token_type":"Bearer"}"#.to_owned(),
                ),
                "/jwks" => (200, r#"{"keys":[]}"#.to_owned()),
                _ => (404, "{}".to_owned()),
            }
        });
        *base.lock().unwrap() = server.base.clone();
        server
    }

    #[test]
    fn discovery_documents_must_name_the_issuer_and_secure_endpoints() {
        let issuer = "https://accounts.example";
        let parsed = ProviderEndpoints::parse(&discovery(issuer), issuer).unwrap();
        assert_eq!(parsed.token_endpoint, "https://accounts.example/token");

        // A document served for one issuer cannot speak for another.
        assert!(ProviderEndpoints::parse(&discovery(issuer), "https://other.example").is_err());
        let insecure = discovery(issuer).replace(
            "https://accounts.example/token",
            "http://accounts.example/token",
        );
        assert!(ProviderEndpoints::parse(&insecure, issuer).is_err());
        assert!(
            ProviderEndpoints::parse(r#"{"issuer":"https://accounts.example"}"#, issuer).is_err()
        );
        assert!(ProviderEndpoints::parse("nope", issuer).is_err());
        assert_eq!(
            discovery_url("https://accounts.google.com/"),
            "https://accounts.google.com/.well-known/openid-configuration"
        );
    }

    #[test]
    fn discover_builds_the_config_and_runs_both_legs() {
        let server = provider_stub();
        let (config, provider) = HttpOidcProvider::discover(
            &server.base,
            "id client",
            Some("s3cret/=".to_owned()),
            "http://127.0.0.1:9/login/oidc/callback",
            60,
        )
        .unwrap();
        assert_eq!(config.policy.issuer, server.base);
        assert_eq!(
            config.authorization_endpoint,
            format!("{}/authorize", server.base)
        );
        // The secret never shows in debug output.
        assert!(!format!("{provider:?}").contains("s3cret"));

        let answer = provider
            .exchange_code("grant_type=authorization_code&code=x")
            .unwrap();
        assert!(answer.contains("a.b.c"));
        let seen = server.seen.lock().unwrap().clone();
        let token = seen
            .iter()
            .find(|seen| seen.line.starts_with("POST /token"))
            .unwrap();
        assert_eq!(token.body, "grant_type=authorization_code&code=x");
        // client_secret_basic: form-encoded id and secret, then Basic.
        let expected = base64::engine::general_purpose::STANDARD.encode("id+client:s3cret%2F%3D");
        assert!(token.headers.iter().any(|header| {
            header.split_once(':').is_some_and(|(name, value)| {
                name.eq_ignore_ascii_case("authorization")
                    && value.trim() == format!("Basic {expected}")
            })
        }));

        // The JWKS is fetched once and then served from the cache.
        let before = server.hits.load(Ordering::SeqCst);
        assert_eq!(provider.jwks().unwrap(), r#"{"keys":[]}"#);
        assert_eq!(provider.jwks().unwrap(), r#"{"keys":[]}"#);
        assert_eq!(server.hits.load(Ordering::SeqCst), before + 1);
    }

    #[test]
    fn oauth_errors_pass_through_and_other_failures_are_refused() {
        let server = stub(|path| match path {
            "/bad-grant" => (400, r#"{"error":"invalid_grant"}"#.to_owned()),
            "/broken" => (500, "oops".to_owned()),
            "/huge" => (200, "x".repeat(MAX_DOCUMENT_BYTES + 1)),
            "/moved" => (302, String::new()),
            _ => (404, String::new()),
        });
        let client = http_client().unwrap();
        let provider = |token: &str| HttpOidcProvider {
            client: client.clone(),
            endpoints: ProviderEndpoints {
                issuer: server.base.clone(),
                authorization_endpoint: format!("{}/authorize", server.base),
                token_endpoint: format!("{}{token}", server.base),
                jwks_uri: format!("{}/huge", server.base),
            },
            client_id: "id-client".to_owned(),
            client_secret: None,
            jwks: Mutex::new(None),
        };
        assert!(
            provider("/bad-grant")
                .exchange_code("code=x")
                .unwrap()
                .contains("invalid_grant")
        );
        assert!(provider("/broken").exchange_code("code=x").is_err());
        assert!(provider("/moved").exchange_code("code=x").is_err());
        // An over-cap JWKS is refused rather than buffered.
        assert!(provider("/bad-grant").jwks().is_err());
        // No secret configured: no Authorization header is sent.
        let seen = server.seen.lock().unwrap().clone();
        assert!(seen.iter().all(|seen| {
            !seen
                .headers
                .iter()
                .any(|header| header.to_ascii_lowercase().starts_with("authorization:"))
        }));
    }

    #[test]
    fn discovery_refuses_insecure_issuers_and_mismatched_documents() {
        assert!(
            HttpOidcProvider::discover(
                "http://accounts.example",
                "c",
                None,
                "https://id.example/cb",
                60
            )
            .is_err()
        );
        let server = stub(|_path| (200, discovery("https://someone-else.example")));
        let refused =
            HttpOidcProvider::discover(&server.base, "c", None, "https://id.example/cb", 60)
                .unwrap_err();
        assert!(refused.to_string().contains("another issuer"));
    }
}
