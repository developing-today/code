//! Defensive offline-replay, discovery validation, and transport-security tests
//! for `id_store::oidc_http` (Refs #13710, Refs #3447).
//!
//! All tests run deterministically against local loopback TCP stubs (`127.0.0.1`)
//! without external network access.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow, ensure};
use base64::Engine as _;
use id_store::oidc_http::{
    CONNECT_TIMEOUT, HttpOidcProvider, JWKS_CACHE_TTL, MAX_DOCUMENT_BYTES, ProviderEndpoints,
    REQUEST_TIMEOUT, discovery_url,
};
use id_store::oidc_relying_party::{MAX_TOKEN_RESPONSE_BYTES, OidcProvider};

#[derive(Debug, Clone)]
struct RecordedRequest {
    request_line: String,
    headers: Vec<String>,
    body: String,
}

#[derive(Debug, Clone)]
struct StubResponse {
    status: u16,
    extra_headers: Vec<(String, String)>,
    body: Vec<u8>,
    declared_length: Option<usize>,
}

impl StubResponse {
    fn json(status: u16, text: impl Into<String>) -> Self {
        Self {
            status,
            extra_headers: Vec::new(),
            body: text.into().into_bytes(),
            declared_length: None,
        }
    }

    fn raw(status: u16, body: Vec<u8>) -> Self {
        Self {
            status,
            extra_headers: Vec::new(),
            body,
            declared_length: None,
        }
    }

    fn redirect(location: &str) -> Self {
        Self {
            status: 302,
            extra_headers: vec![("Location".to_owned(), location.to_owned())],
            body: Vec::new(),
            declared_length: None,
        }
    }
}

struct LoopbackStub {
    base: String,
    hits: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl LoopbackStub {
    fn start(
        handler: impl Fn(&str, usize) -> StubResponse + Send + Sync + 'static,
    ) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let base = format!("http://{}", listener.local_addr()?);
        let hits = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let thread_hits = Arc::clone(&hits);
        let thread_seen = Arc::clone(&seen);
        let handler = Arc::new(handler);

        std::thread::spawn(move || {
            let serve = |stream: std::net::TcpStream| -> std::io::Result<()> {
                let mut writer = stream.try_clone()?;
                let mut reader = BufReader::new(stream);
                let mut request_line = String::new();
                reader.read_line(&mut request_line)?;
                let mut headers = Vec::new();
                let mut content_length = 0usize;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line)?;
                    let trimmed = line.trim_end().to_owned();
                    if trimmed.is_empty() {
                        break;
                    }
                    if let Some((name, value)) = trimmed.split_once(':')
                        && name.eq_ignore_ascii_case("content-length")
                    {
                        content_length = value.trim().parse().unwrap_or(0);
                    }
                    headers.push(trimmed);
                }
                let mut body = vec![0u8; content_length];
                reader.read_exact(&mut body)?;
                let hit_index = thread_hits.fetch_add(1, Ordering::SeqCst);
                let path = request_line
                    .split(' ')
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                if let Ok(mut guard) = thread_seen.lock() {
                    guard.push(RecordedRequest {
                        request_line: request_line.trim_end().to_owned(),
                        headers,
                        body: String::from_utf8_lossy(&body).into_owned(),
                    });
                }
                let reply = handler(&path, hit_index);
                let advertised_len = reply.declared_length.unwrap_or(reply.body.len());
                let mut head = format!(
                    "HTTP/1.1 {} TEST\r\nContent-Type: application/json\r\nContent-Length: {advertised_len}\r\nConnection: close\r\n",
                    reply.status
                );
                for (name, value) in &reply.extra_headers {
                    head.push_str(name);
                    head.push_str(": ");
                    head.push_str(value);
                    head.push_str("\r\n");
                }
                head.push_str("\r\n");
                writer.write_all(head.as_bytes())?;
                writer.write_all(&reply.body)
            };

            for stream in listener.incoming().flatten() {
                let _ = serve(stream);
            }
        });

        Ok(Self { base, hits, seen })
    }

    fn snapshot_seen(&self) -> Result<Vec<RecordedRequest>> {
        self.seen
            .lock()
            .map(|guard| guard.clone())
            .map_err(|_err| anyhow!("stub request log lock poisoned"))
    }
}

fn discovery_doc(issuer: &str, auth: &str, token: &str, jwks: &str) -> String {
    serde_json::json!({
        "issuer": issuer,
        "authorization_endpoint": auth,
        "token_endpoint": token,
        "jwks_uri": jwks,
    })
    .to_string()
}

fn standard_discovery_doc(base: &str) -> String {
    discovery_doc(
        base,
        &format!("{base}/authorize"),
        &format!("{base}/token"),
        &format!("{base}/jwks"),
    )
}

#[test]
fn constants_and_discovery_url_normalization_bounds() -> Result<()> {
    ensure!(MAX_DOCUMENT_BYTES == 64 * 1024);
    ensure!(MAX_TOKEN_RESPONSE_BYTES == 64 * 1024);
    ensure!(JWKS_CACHE_TTL == Duration::from_secs(300));
    ensure!(CONNECT_TIMEOUT == Duration::from_secs(5));
    ensure!(REQUEST_TIMEOUT == Duration::from_secs(15));
    ensure!(REQUEST_TIMEOUT >= CONNECT_TIMEOUT);

    ensure!(
        discovery_url("https://idp.example.com")
            == "https://idp.example.com/.well-known/openid-configuration"
    );
    ensure!(
        discovery_url("https://idp.example.com/")
            == "https://idp.example.com/.well-known/openid-configuration"
    );
    ensure!(
        discovery_url("https://idp.example.com///")
            == "https://idp.example.com/.well-known/openid-configuration"
    );
    ensure!(
        discovery_url("https://idp.example.com/tenant/alpha/")
            == "https://idp.example.com/tenant/alpha/.well-known/openid-configuration"
    );
    Ok(())
}

#[test]
fn provider_endpoints_parse_rejects_issuer_confusion_and_malformed_documents() -> Result<()> {
    let issuer = "https://idp.example.com";
    let valid = standard_discovery_doc(issuer);
    let parsed = ProviderEndpoints::parse(&valid, issuer)?;
    ensure!(parsed.issuer == issuer);
    ensure!(parsed.authorization_endpoint == "https://idp.example.com/authorize");
    ensure!(parsed.token_endpoint == "https://idp.example.com/token");
    ensure!(parsed.jwks_uri == "https://idp.example.com/jwks");

    // Exact issuer match required (OIDC Discovery 1.0 §4.3): reject trailing slash,
    // case drift, or different host.
    ensure!(ProviderEndpoints::parse(&valid, "https://idp.example.com/").is_err());
    ensure!(ProviderEndpoints::parse(&valid, "https://IDP.EXAMPLE.COM").is_err());
    ensure!(ProviderEndpoints::parse(&valid, "https://attacker.example.com").is_err());

    // Non-JSON and non-object JSON payloads must be rejected.
    for raw in ["", "not-json", "[]", "null", "42", "\"https://idp.example.com\""] {
        ensure!(ProviderEndpoints::parse(raw, issuer).is_err());
    }

    // Missing any required endpoint field must fail closed.
    let missing_auth = serde_json::json!({
        "issuer": issuer,
        "token_endpoint": "https://idp.example.com/token",
        "jwks_uri": "https://idp.example.com/jwks",
    })
    .to_string();
    ensure!(ProviderEndpoints::parse(&missing_auth, issuer).is_err());

    let missing_token = serde_json::json!({
        "issuer": issuer,
        "authorization_endpoint": "https://idp.example.com/authorize",
        "jwks_uri": "https://idp.example.com/jwks",
    })
    .to_string();
    ensure!(ProviderEndpoints::parse(&missing_token, issuer).is_err());

    let missing_jwks = serde_json::json!({
        "issuer": issuer,
        "authorization_endpoint": "https://idp.example.com/authorize",
        "token_endpoint": "https://idp.example.com/token",
    })
    .to_string();
    ensure!(ProviderEndpoints::parse(&missing_jwks, issuer).is_err());

    // Non-string field types must fail closed rather than coercing.
    let wrong_type = serde_json::json!({
        "issuer": issuer,
        "authorization_endpoint": "https://idp.example.com/authorize",
        "token_endpoint": 12345,
        "jwks_uri": "https://idp.example.com/jwks",
    })
    .to_string();
    ensure!(ProviderEndpoints::parse(&wrong_type, issuer).is_err());

    Ok(())
}

#[test]
fn provider_endpoints_parse_enforces_secure_url_for_token_and_jwks() -> Result<()> {
    let issuer = "https://idp.example.com";

    // Loopback http endpoints are permitted for local providers/tests.
    for loopback in [
        "http://127.0.0.1:8080",
        "http://localhost:8080",
        "http://[::1]:8080",
    ] {
        let doc = discovery_doc(
            loopback,
            &format!("{loopback}/authorize"),
            &format!("{loopback}/token"),
            &format!("{loopback}/jwks"),
        );
        let parsed = ProviderEndpoints::parse(&doc, loopback)?;
        ensure!(parsed.token_endpoint == format!("{loopback}/token"));
        ensure!(parsed.jwks_uri == format!("{loopback}/jwks"));
    }

    // Plaintext non-loopback http or non-http schemes for token_endpoint or jwks_uri are refused.
    for bad_url in [
        "http://idp.example.com/token",
        "ftp://idp.example.com/token",
        "javascript:alert(1)",
        "/relative/token",
    ] {
        let bad_token = discovery_doc(
            issuer,
            "https://idp.example.com/authorize",
            bad_url,
            "https://idp.example.com/jwks",
        );
        ensure!(ProviderEndpoints::parse(&bad_token, issuer).is_err());

        let bad_jwks = discovery_doc(
            issuer,
            "https://idp.example.com/authorize",
            "https://idp.example.com/token",
            bad_url,
        );
        ensure!(ProviderEndpoints::parse(&bad_jwks, issuer).is_err());
    }

    Ok(())
}

#[test]
fn discover_refuses_insecure_issuer_redirect_uri_and_authorization_endpoint() -> Result<()> {
    // Non-loopback http issuer is rejected before any network call.
    let err = match HttpOidcProvider::discover(
        "http://idp.example.com",
        "client-a",
        None,
        "https://app.example.com/cb",
        60,
    ) {
        Ok(_) => return Err(anyhow!("expected insecure issuer to fail")),
        Err(err) => err,
    };
    ensure!(err.to_string().contains("https URL"));

    // A loopback discovery server advertising an insecure non-loopback authorization_endpoint
    // must be rejected by HttpOidcProvider::discover via OidcConfig::validate().
    let base_holder = Arc::new(Mutex::new(String::new()));
    let handler_base = Arc::clone(&base_holder);
    let server = LoopbackStub::start(move |path, _hit| {
        let base = handler_base
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        if path == "/.well-known/openid-configuration" {
            let doc = discovery_doc(
                &base,
                "http://evil.example.com/authorize",
                &format!("{base}/token"),
                &format!("{base}/jwks"),
            );
            StubResponse::json(200, doc)
        } else {
            StubResponse::json(404, "{}")
        }
    })?;
    if let Ok(mut guard) = base_holder.lock() {
        *guard = server.base.clone();
    }

    ensure!(
        HttpOidcProvider::discover(
            &server.base,
            "client-a",
            None,
            "http://127.0.0.1:9999/cb",
            60,
        )
        .is_err()
    );

    // Non-loopback plaintext redirect_uri must also be refused even with valid discovery.
    let base_holder_ok = Arc::new(Mutex::new(String::new()));
    let handler_base_ok = Arc::clone(&base_holder_ok);
    let ok_server = LoopbackStub::start(move |path, _hit| {
        let base = handler_base_ok
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        if path == "/.well-known/openid-configuration" {
            StubResponse::json(200, standard_discovery_doc(&base))
        } else {
            StubResponse::json(404, "{}")
        }
    })?;
    if let Ok(mut guard) = base_holder_ok.lock() {
        *guard = ok_server.base.clone();
    }

    ensure!(
        HttpOidcProvider::discover(
            &ok_server.base,
            "client-a",
            None,
            "http://app.example.com/cb",
            60,
        )
        .is_err()
    );

    Ok(())
}

#[test]
fn discover_refuses_redirects_non_2xx_over_cap_and_non_utf8_documents() -> Result<()> {
    // 302 redirect on discovery endpoint must be refused (no redirect following).
    let redirect_server = LoopbackStub::start(|_path, _hit| {
        StubResponse::redirect("https://attacker.example.com/.well-known/openid-configuration")
    })?;
    ensure!(
        HttpOidcProvider::discover(
            &redirect_server.base,
            "client-a",
            None,
            "http://127.0.0.1:9/cb",
            60,
        )
        .is_err()
    );
    ensure!(redirect_server.hits.load(Ordering::SeqCst) == 1);

    // 503 non-2xx on discovery endpoint must be refused.
    let err_server = LoopbackStub::start(|_path, _hit| StubResponse::json(503, "{}"))?;
    ensure!(
        HttpOidcProvider::discover(
            &err_server.base,
            "client-a",
            None,
            "http://127.0.0.1:9/cb",
            60,
        )
        .is_err()
    );

    // Over-cap discovery document (MAX_DOCUMENT_BYTES + 1) must be refused.
    let huge_server = LoopbackStub::start(|_path, _hit| {
        StubResponse::raw(200, vec![b'a'; MAX_DOCUMENT_BYTES + 1])
    })?;
    ensure!(
        HttpOidcProvider::discover(
            &huge_server.base,
            "client-a",
            None,
            "http://127.0.0.1:9/cb",
            60,
        )
        .is_err()
    );

    // Invalid UTF-8 bytes in discovery document must be refused.
    let bad_utf8_server = LoopbackStub::start(|_path, _hit| {
        StubResponse::raw(200, vec![0xFF, 0xFE, 0xFD, 0xFC])
    })?;
    ensure!(
        HttpOidcProvider::discover(
            &bad_utf8_server.base,
            "client-a",
            None,
            "http://127.0.0.1:9/cb",
            60,
        )
        .is_err()
    );

    Ok(())
}

#[test]
fn exchange_code_redacts_secret_and_applies_rfc6749_basic_auth_encoding() -> Result<()> {
    let base_holder = Arc::new(Mutex::new(String::new()));
    let handler_base = Arc::clone(&base_holder);
    let server = LoopbackStub::start(move |path, _hit| {
        let base = handler_base
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        match path {
            "/.well-known/openid-configuration" => {
                StubResponse::json(200, standard_discovery_doc(&base))
            }
            "/token" => StubResponse::json(200, r#"{"id_token":"h.p.s","token_type":"Bearer"}"#),
            "/jwks" => StubResponse::json(200, r#"{"keys":[]}"#),
            _ => StubResponse::json(404, "{}"),
        }
    })?;
    if let Ok(mut guard) = base_holder.lock() {
        *guard = server.base.clone();
    }

    let raw_secret = "p@ss:word/+=100% -._*";
    let (config, provider_with_secret) = HttpOidcProvider::discover(
        &server.base,
        "client id:1",
        Some(raw_secret.to_owned()),
        "http://127.0.0.1:9/cb",
        30,
    )?;
    ensure!(config.policy.issuer == server.base);
    ensure!(provider_with_secret.endpoints().token_endpoint == format!("{}/token", server.base));

    // Debug output must never disclose the secret material.
    let debug_repr = format!("{provider_with_secret:?}");
    ensure!(!debug_repr.contains("p@ss"));
    ensure!(!debug_repr.contains("word"));
    ensure!(debug_repr.contains("client_secret"));

    let response_body = provider_with_secret.exchange_code("grant_type=authorization_code&code=ok")?;
    ensure!(response_body.contains("h.p.s"));

    // Verify RFC 6749 §2.3.1 client_secret_basic form-encoding before Base64.
    let expected_user = "client+id%3A1";
    let expected_pass = "p%40ss%3Aword%2F%2B%3D100%25+-._*";
    let expected_basic = base64::engine::general_purpose::STANDARD
        .encode(format!("{expected_user}:{expected_pass}"));

    let seen = server.snapshot_seen()?;
    let token_req = seen
        .iter()
        .find(|req| req.request_line.starts_with("POST /token"))
        .ok_or_else(|| anyhow!("missing POST /token request"))?;
    ensure!(token_req.body == "grant_type=authorization_code&code=ok");
    ensure!(token_req.headers.iter().any(|header| {
        header.split_once(':').is_some_and(|(name, value)| {
            name.eq_ignore_ascii_case("authorization")
                && value.trim() == format!("Basic {expected_basic}")
        })
    }));
    ensure!(token_req.headers.iter().any(|header| {
        header.split_once(':').is_some_and(|(name, value)| {
            name.eq_ignore_ascii_case("content-type")
                && value.trim().eq_ignore_ascii_case("application/x-www-form-urlencoded")
        })
    }));

    // Public client (client_secret = None) must not send any Authorization header.
    let (_cfg2, public_provider) = HttpOidcProvider::discover(
        &server.base,
        "public-client",
        None,
        "http://127.0.0.1:9/cb",
        30,
    )?;
    let _ = public_provider.exchange_code("grant_type=authorization_code&code=pub")?;
    let seen_after = server.snapshot_seen()?;
    let public_token_req = seen_after
        .iter()
        .rfind(|req| req.request_line.starts_with("POST /token"))
        .ok_or_else(|| anyhow!("missing second POST /token request"))?;
    ensure!(public_token_req.body == "grant_type=authorization_code&code=pub");
    ensure!(!public_token_req.headers.iter().any(|header| {
        header
            .split_once(':')
            .is_some_and(|(name, _)| name.eq_ignore_ascii_case("authorization"))
    }));

    Ok(())
}

#[test]
fn exchange_code_passes_oauth_400_401_and_refuses_redirects_5xx_over_cap_and_non_utf8() -> Result<()>
{
    let base_holder = Arc::new(Mutex::new(String::new()));
    let handler_base = Arc::clone(&base_holder);
    let token_step = Arc::new(AtomicUsize::new(0));
    let handler_step = Arc::clone(&token_step);

    let server = LoopbackStub::start(move |path, _hit| {
        let base = handler_base
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        match path {
            "/.well-known/openid-configuration" => {
                StubResponse::json(200, standard_discovery_doc(&base))
            }
            "/token" => match handler_step.fetch_add(1, Ordering::SeqCst) {
                0 => StubResponse::json(400, r#"{"error":"invalid_grant"}"#),
                1 => StubResponse::json(401, r#"{"error":"invalid_client"}"#),
                2 => StubResponse::redirect("https://attacker.example.com/token"),
                3 => StubResponse::json(500, r#"{"error":"server_error"}"#),
                4 => StubResponse::json(404, r#"{"error":"not_found"}"#),
                5 => StubResponse::raw(200, vec![b'x'; MAX_TOKEN_RESPONSE_BYTES + 1]),
                _ => StubResponse::raw(200, vec![0x80, 0x81, 0xFF]),
            },
            _ => StubResponse::json(200, r#"{"keys":[]}"#),
        }
    })?;
    if let Ok(mut guard) = base_holder.lock() {
        *guard = server.base.clone();
    }

    let (_config, provider) = HttpOidcProvider::discover(
        &server.base,
        "client-a",
        None,
        "http://127.0.0.1:9/cb",
        60,
    )?;

    // 400 and 401 OAuth error bodies pass through for structured caller parsing.
    ensure!(provider.exchange_code("code=0")?.contains("invalid_grant"));
    ensure!(provider.exchange_code("code=1")?.contains("invalid_client"));

    // 302 redirect, 500, 404, over-cap body, and non-UTF-8 body are all refused.
    ensure!(provider.exchange_code("code=2").is_err());
    ensure!(provider.exchange_code("code=3").is_err());
    ensure!(provider.exchange_code("code=4").is_err());
    ensure!(provider.exchange_code("code=5").is_err());
    ensure!(provider.exchange_code("code=6").is_err());

    Ok(())
}

#[test]
fn jwks_caches_on_success_and_does_not_cache_failures() -> Result<()> {
    let base_holder = Arc::new(Mutex::new(String::new()));
    let handler_base = Arc::clone(&base_holder);
    let jwks_step = Arc::new(AtomicUsize::new(0));
    let handler_step = Arc::clone(&jwks_step);

    let server = LoopbackStub::start(move |path, _hit| {
        let base = handler_base
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        match path {
            "/.well-known/openid-configuration" => {
                StubResponse::json(200, standard_discovery_doc(&base))
            }
            "/jwks" => match handler_step.fetch_add(1, Ordering::SeqCst) {
                0 => StubResponse::redirect("https://attacker.example.com/jwks"),
                1 => StubResponse::json(500, "{}"),
                2 => StubResponse::raw(200, vec![b'k'; MAX_DOCUMENT_BYTES + 1]),
                3 => StubResponse::raw(200, vec![0xFF, 0xFE]),
                4 => StubResponse::json(200, r#"{"keys":[{"kid":"k1"}]}"#),
                _ => StubResponse::json(200, r#"{"keys":[{"kid":"k2"}]}"#),
            },
            _ => StubResponse::json(200, "{}"),
        }
    })?;
    if let Ok(mut guard) = base_holder.lock() {
        *guard = server.base.clone();
    }

    let (_config, provider) = HttpOidcProvider::discover(
        &server.base,
        "client-a",
        None,
        "http://127.0.0.1:9/cb",
        60,
    )?;

    // Failed fetches (302, 500, over-cap, non-UTF-8) must fail and not populate cache.
    ensure!(provider.jwks().is_err());
    ensure!(provider.jwks().is_err());
    ensure!(provider.jwks().is_err());
    ensure!(provider.jwks().is_err());

    // First successful fetch populates cache; subsequent calls within TTL replay cached JSON
    // without issuing additional network requests.
    let first = provider.jwks()?;
    let second = provider.jwks()?;
    let third = provider.jwks()?;
    ensure!(first == r#"{"keys":[{"kid":"k1"}]}"#);
    ensure!(second == first);
    ensure!(third == first);
    ensure!(jwks_step.load(Ordering::SeqCst) == 5);

    Ok(())
}

#[test]
fn independent_providers_are_isolated_across_endpoints_and_jwks_caches() -> Result<()> {
    let make_provider = |kid: &'static str| -> Result<(LoopbackStub, HttpOidcProvider)> {
        let base_holder = Arc::new(Mutex::new(String::new()));
        let handler_base = Arc::clone(&base_holder);
        let server = LoopbackStub::start(move |path, _hit| {
            let base = handler_base
                .lock()
                .map(|guard| guard.clone())
                .unwrap_or_default();
            match path {
                "/.well-known/openid-configuration" => {
                    StubResponse::json(200, standard_discovery_doc(&base))
                }
                "/jwks" => StubResponse::json(200, format!(r#"{{"keys":[{{"kid":"{kid}"}}]}}"#)),
                _ => StubResponse::json(200, "{}"),
            }
        })?;
        if let Ok(mut guard) = base_holder.lock() {
            *guard = server.base.clone();
        }
        let (_cfg, provider) = HttpOidcProvider::discover(
            &server.base,
            kid,
            None,
            "http://127.0.0.1:9/cb",
            60,
        )?;
        Ok((server, provider))
    };

    let (stub_a, provider_a) = make_provider("alpha")?;
    let (stub_b, provider_b) = make_provider("beta")?;

    ensure!(provider_a.endpoints().issuer == stub_a.base);
    ensure!(provider_b.endpoints().issuer == stub_b.base);
    ensure!(provider_a.endpoints().issuer != provider_b.endpoints().issuer);

    let jwks_a = provider_a.jwks()?;
    let jwks_b = provider_b.jwks()?;
    ensure!(jwks_a.contains("\"alpha\""));
    ensure!(jwks_b.contains("\"beta\""));
    ensure!(provider_a.jwks()? == jwks_a);
    ensure!(provider_b.jwks()? == jwks_b);

    Ok(())
}
