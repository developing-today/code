//! Property-based tests for `id_store::oidc_http` (issue #13710).
//!
//! Covers `discovery_url` trailing-slash normalization, `ProviderEndpoints::parse`
//! issuer matching, required-field validation, and `https`/loopback `http`
//! transport rules, `HttpOidcProvider::discover` pre-network insecure-issuer
//! rejection, and local loopback HTTP integration checks for `Debug` secret
//! redaction, JWKS caching, and token-endpoint status handling.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use proptest::prelude::*;
use serde_json::json;

use id_store::oidc_http::{
    CONNECT_TIMEOUT, HttpOidcProvider, JWKS_CACHE_TTL, MAX_DOCUMENT_BYTES, ProviderEndpoints,
    REQUEST_TIMEOUT, discovery_url,
};
use id_store::oidc_relying_party::OidcProvider as _;

fn host_segment_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,12}\\.[a-z]{2,6}"
}

fn path_segment_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn loopback_prefix_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        (1024_u16..=65535_u16).prop_map(|port| format!("http://localhost:{port}")),
        (1024_u16..=65535_u16).prop_map(|port| format!("http://127.0.0.1:{port}")),
        (1024_u16..=65535_u16).prop_map(|port| format!("http://[::1]:{port}")),
    ]
}

fn spawn_local_oidc_server(
    discovery_body_fn: impl Fn(u16) -> String + Send + 'static,
    jwks_body: String,
    token_status: u16,
    token_body: String,
    max_requests: usize,
) -> (u16, Arc<AtomicUsize>, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let jwks_hits = Arc::new(AtomicUsize::new(0));
    let jwks_hits_thread = Arc::clone(&jwks_hits);
    let discovery_body = discovery_body_fn(port);

    let handle = thread::spawn(move || {
        for _ in 0..max_requests {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                break;
            }
            let mut content_length = 0_usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() || line == "\r\n" || line.is_empty() {
                    break;
                }
                if let Some((k, v)) = line.split_once(':')
                    && k.eq_ignore_ascii_case("content-length")
                {
                    content_length = v.trim().parse::<usize>().unwrap_or(0);
                }
            }
            if content_length > 0 {
                let mut discard = vec![0_u8; content_length];
                let _ = std::io::Read::read_exact(&mut reader, &mut discard);
            }

            let path = request_line.split_whitespace().nth(1).unwrap_or("/");
            let (status_line, body) = if path == "/.well-known/openid-configuration" {
                ("200 OK", discovery_body.as_str())
            } else if path == "/jwks" {
                jwks_hits_thread.fetch_add(1, Ordering::SeqCst);
                ("200 OK", jwks_body.as_str())
            } else if path == "/token" {
                let status_text = match token_status {
                    200 => "200 OK",
                    400 => "400 Bad Request",
                    401 => "401 Unauthorized",
                    _ => "503 Service Unavailable",
                };
                (status_text, token_body.as_str())
            } else {
                ("404 Not Found", "{}")
            };

            let response = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });

    (port, jwks_hits, handle)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn constants_are_positive_and_discovery_url_strips_trailing_slashes(
        host in host_segment_strategy(),
        path in path_segment_strategy(),
        slashes in 0_usize..=8_usize,
    ) {
        prop_assert!(MAX_DOCUMENT_BYTES > 0);
        prop_assert!(!JWKS_CACHE_TTL.is_zero());
        prop_assert!(!CONNECT_TIMEOUT.is_zero());
        prop_assert!(REQUEST_TIMEOUT >= CONNECT_TIMEOUT);

        let base = format!("https://{host}/{path}");
        let with_slashes = format!("{base}{}", "/".repeat(slashes));
        let expected = format!("{base}/.well-known/openid-configuration");
        prop_assert_eq!(discovery_url(&with_slashes), expected);
    }

    #[test]
    fn provider_endpoints_parse_accepts_https_and_loopback_http(
        host in host_segment_strategy(),
        auth_path in path_segment_strategy(),
        tok_path in path_segment_strategy(),
        jwks_path in path_segment_strategy(),
        loopback in loopback_prefix_strategy(),
        use_loopback in any::<bool>(),
    ) {
        let issuer = format!("https://{host}");
        let origin = if use_loopback {
            loopback
        } else {
            issuer.clone()
        };
        let auth = format!("{origin}/{auth_path}");
        let token = format!("{origin}/{tok_path}");
        let jwks = format!("{origin}/{jwks_path}");

        let doc = json!({
            "issuer": issuer,
            "authorization_endpoint": auth,
            "token_endpoint": token,
            "jwks_uri": jwks,
        })
        .to_string();

        let parsed = ProviderEndpoints::parse(&doc, &issuer).unwrap();
        prop_assert_eq!(parsed.issuer, issuer);
        prop_assert_eq!(parsed.authorization_endpoint, auth);
        prop_assert_eq!(parsed.token_endpoint, token);
        prop_assert_eq!(parsed.jwks_uri, jwks);
    }

    #[test]
    fn provider_endpoints_parse_rejects_mismatch_missing_fields_and_insecure_urls(
        host_a in host_segment_strategy(),
        host_b in host_segment_strategy(),
        missing_idx in 0_usize..4_usize,
        bad_scheme in prop_oneof![Just("http://"), Just("ftp://"), Just("file://")],
    ) {
        prop_assume!(host_a != host_b);
        let issuer_a = format!("https://{host_a}");
        let issuer_b = format!("https://{host_b}");

        // Issuer mismatch is rejected.
        let mismatch_doc = json!({
            "issuer": issuer_b,
            "authorization_endpoint": format!("{issuer_b}/auth"),
            "token_endpoint": format!("{issuer_b}/token"),
            "jwks_uri": format!("{issuer_b}/jwks"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&mismatch_doc, &issuer_a).is_err());

        // Missing any required field is rejected.
        let mut obj = serde_json::Map::new();
        obj.insert("issuer".to_owned(), json!(issuer_a));
        obj.insert(
            "authorization_endpoint".to_owned(),
            json!(format!("{issuer_a}/auth")),
        );
        obj.insert("token_endpoint".to_owned(), json!(format!("{issuer_a}/token")));
        obj.insert("jwks_uri".to_owned(), json!(format!("{issuer_a}/jwks")));
        let keys = ["issuer", "authorization_endpoint", "token_endpoint", "jwks_uri"];
        obj.remove(keys[missing_idx]);
        let missing_doc = serde_json::Value::Object(obj).to_string();
        prop_assert!(ProviderEndpoints::parse(&missing_doc, &issuer_a).is_err());

        // Non-https, non-loopback token_endpoint or jwks_uri is rejected.
        let insecure_token = json!({
            "issuer": issuer_a,
            "authorization_endpoint": format!("{issuer_a}/auth"),
            "token_endpoint": format!("{bad_scheme}{host_a}/token"),
            "jwks_uri": format!("{issuer_a}/jwks"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&insecure_token, &issuer_a).is_err());

        let insecure_jwks = json!({
            "issuer": issuer_a,
            "authorization_endpoint": format!("{issuer_a}/auth"),
            "token_endpoint": format!("{issuer_a}/token"),
            "jwks_uri": format!("{bad_scheme}{host_a}/jwks"),
        })
        .to_string();
        prop_assert!(ProviderEndpoints::parse(&insecure_jwks, &issuer_a).is_err());
    }

    #[test]
    fn discover_refuses_insecure_non_loopback_issuer_before_network(
        host in host_segment_strategy(),
        scheme in prop_oneof![Just("http://"), Just("ftp://"), Just("ws://")],
    ) {
        let bad_issuer = format!("{scheme}{host}");
        prop_assert!(
            HttpOidcProvider::discover(
                &bad_issuer,
                "client-1",
                None,
                "https://rp.example/cb",
                60,
            )
            .is_err()
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(8))]

    #[test]
    fn loopback_discover_redacts_secret_caches_jwks_and_handles_token_status(
        secret in "[A-Za-z0-9_-]{12,24}",
        token_status in prop_oneof![Just(200_u16), Just(400_u16), Just(401_u16), Just(503_u16)],
    ) {
        let jwks_doc = r#"{"keys":[]}"#.to_owned();
        let token_doc = r#"{"error":"invalid_grant"}"#.to_owned();
        // Expect 1 discovery + 1 JWKS (second jwks() must hit cache) + 1 token request = 3.
        let (port, jwks_hits, handle) = spawn_local_oidc_server(
            |p| {
                let base = format!("http://127.0.0.1:{p}");
                json!({
                    "issuer": base,
                    "authorization_endpoint": format!("{base}/auth"),
                    "token_endpoint": format!("{base}/token"),
                    "jwks_uri": format!("{base}/jwks"),
                })
                .to_string()
            },
            jwks_doc.clone(),
            token_status,
            token_doc.clone(),
            3,
        );

        let issuer = format!("http://127.0.0.1:{port}");
        let (config, provider) = HttpOidcProvider::discover(
            &issuer,
            "client-prop",
            Some(secret.clone()),
            "http://127.0.0.1:9999/callback",
            30,
        )
        .unwrap();

        prop_assert_eq!(config.policy.issuer, issuer.clone());
        prop_assert_eq!(&provider.endpoints().issuer, &issuer);

        // Debug representation must never leak client_secret.
        let debug_text = format!("{provider:?}");
        prop_assert!(!debug_text.contains(&secret));

        // Second jwks() call within JWKS_CACHE_TTL reuses cache without hitting server again.
        prop_assert_eq!(provider.jwks().unwrap(), jwks_doc.clone());
        prop_assert_eq!(provider.jwks().unwrap(), jwks_doc);
        prop_assert_eq!(jwks_hits.load(Ordering::SeqCst), 1);

        // 200/400/401 return body; 503 fails.
        let res = provider.exchange_code("grant_type=authorization_code&code=abc");
        if matches!(token_status, 200 | 400 | 401) {
            prop_assert_eq!(res.unwrap(), token_doc);
        } else {
            prop_assert!(res.is_err());
        }

        let _ = handle.join();
    }
}
