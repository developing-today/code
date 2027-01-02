//! Property-based audit suite for `id_store::oidc_http`.
//!
//! Run telemetry:
//! - Active runtime model: Gemini (runtime exposes only the generic name `Gemini`)
//! - UTC timestamp: 2027-01-02T03:41:11Z
//! - Local timestamp: 2027-01-01T21:41:11-06:00 (America/Chicago)
//! - Selection seed: `Gemini|2027-01-02T03:41:11Z|2027-01-01T21:41:11-06:00`
//! - Target module: `pkgs/id/crates/id-store/src/oidc_http.rs` (Rank #02, `0e539dc3eba4`)
//!
//! Invariants covered:
//! 1. `ProviderEndpoints::parse` ignores arbitrary extra OIDC discovery
//!    metadata keys while preserving exact endpoint URLs verbatim.
//! 2. `ProviderEndpoints::parse` enforces exact OIDC Discovery 1.0 §4.3
//!    issuer equality (rejecting trailing-slash, case, and path mismatches).
//! 3. `ProviderEndpoints::parse` rejects missing or non-string required
//!    endpoint fields (`issuer`, `authorization_endpoint`, `token_endpoint`,
//!    `jwks_uri`) and rejects non-object or malformed JSON inputs.
//! 4. `ProviderEndpoints::parse` rejects insecure `token_endpoint` and
//!    `jwks_uri` URLs while accepting both `https://` and loopback `http://`.
//! 5. `HttpOidcProvider::discover` fails closed on insecure issuers before
//!    network I/O, and on a loopback stub redacts `client_secret` in `Debug`
//!    output while caching `jwks()` across consecutive calls.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use id_store::oidc_http::{HttpOidcProvider, ProviderEndpoints, discovery_url};
use id_store::oidc_relying_party::OidcProvider as _;
use proptest::prelude::*;
use serde_json::{Map, Value, json};

fn host_label() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9]{1,10}"
}

fn path_segment() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

fn https_origin() -> impl Strategy<Value = String> {
    (host_label(), host_label()).prop_map(|(sub, dom)| format!("https://{sub}.{dom}.example"))
}

fn secure_endpoint_url() -> impl Strategy<Value = String> {
    prop_oneof![
        (https_origin(), path_segment()).prop_map(|(origin, seg)| format!("{origin}/{seg}")),
        (1024u16..=65535u16, path_segment())
            .prop_map(|(port, seg)| format!("http://127.0.0.1:{port}/{seg}")),
        (1024u16..=65535u16, path_segment())
            .prop_map(|(port, seg)| format!("http://localhost:{port}/{seg}")),
        (1024u16..=65535u16, path_segment())
            .prop_map(|(port, seg)| format!("http://[::1]:{port}/{seg}")),
    ]
}

fn insecure_url() -> impl Strategy<Value = String> {
    prop_oneof![
        (host_label(), host_label(), path_segment())
            .prop_map(|(sub, dom, seg)| format!("http://{sub}.{dom}.example/{seg}")),
        (host_label(), path_segment())
            .prop_map(|(host, seg)| format!("ftp://{host}.example/{seg}")),
        path_segment().prop_map(|seg| format!("file:///{seg}")),
    ]
}

fn non_string_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| json!(n)),
        Just(json!(["https://idp.example/ep"])),
        Just(json!({ "nested": "https://idp.example/ep" })),
    ]
}

fn valid_doc_map(issuer: &str, auth: &str, token: &str, jwks: &str) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("issuer".to_owned(), Value::String(issuer.to_owned()));
    map.insert(
        "authorization_endpoint".to_owned(),
        Value::String(auth.to_owned()),
    );
    map.insert(
        "token_endpoint".to_owned(),
        Value::String(token.to_owned()),
    );
    map.insert("jwks_uri".to_owned(), Value::String(jwks.to_owned()));
    map
}

proptest! {
    #[test]
    fn parse_ignores_extra_metadata_fields_and_preserves_exact_endpoints(
        issuer in https_origin(),
        auth in secure_endpoint_url(),
        token in secure_endpoint_url(),
        jwks in secure_endpoint_url(),
        extra_key in "[a-z_]{3,14}",
        extra_num in any::<i64>(),
    ) {
        prop_assume!(
            extra_key != "issuer"
                && extra_key != "authorization_endpoint"
                && extra_key != "token_endpoint"
                && extra_key != "jwks_uri"
        );

        let mut map = valid_doc_map(&issuer, &auth, &token, &jwks);
        map.insert(extra_key, json!([extra_num, "extra-meta"]));
        map.insert(
            "scopes_supported".to_owned(),
            json!(["openid", "profile", "email"]),
        );

        let doc = Value::Object(map).to_string();
        let parsed = ProviderEndpoints::parse(&doc, &issuer)
            .map_err(|err| TestCaseError::fail(format!("expected valid parse, got {err}")))?;

        prop_assert_eq!(parsed.issuer, issuer);
        prop_assert_eq!(parsed.authorization_endpoint, auth);
        prop_assert_eq!(parsed.token_endpoint, token);
        prop_assert_eq!(parsed.jwks_uri, jwks);
    }

    #[test]
    fn parse_enforces_exact_issuer_equality_against_mutations(
        issuer in https_origin(),
        auth in secure_endpoint_url(),
        token in secure_endpoint_url(),
        jwks in secure_endpoint_url(),
        mutation in 0u8..3u8,
        suffix in path_segment(),
    ) {
        let mutated_issuer = match mutation {
            0 => format!("{issuer}/"),
            1 => issuer.to_ascii_uppercase(),
            _ => format!("{issuer}/{suffix}"),
        };
        prop_assume!(mutated_issuer != issuer);

        let doc =
            Value::Object(valid_doc_map(&mutated_issuer, &auth, &token, &jwks)).to_string();
        let err = match ProviderEndpoints::parse(&doc, &issuer) {
            Ok(ep) => {
                return Err(TestCaseError::fail(format!(
                    "expected issuer mismatch rejection, got {ep:?}"
                )));
            }
            Err(err) => err,
        };
        let msg = format!("{err}");
        prop_assert!(
            msg.contains("another issuer"),
            "unexpected issuer mismatch error: {msg}"
        );
    }

    #[test]
    fn parse_rejects_missing_or_non_string_required_fields(
        issuer in https_origin(),
        auth in secure_endpoint_url(),
        token in secure_endpoint_url(),
        jwks in secure_endpoint_url(),
        field_idx in 0usize..4usize,
        omit in any::<bool>(),
        bad_val in non_string_value(),
    ) {
        let required = [
            "issuer",
            "authorization_endpoint",
            "token_endpoint",
            "jwks_uri",
        ];
        let target = required[field_idx];
        let mut map = valid_doc_map(&issuer, &auth, &token, &jwks);
        if omit {
            map.remove(target);
        } else {
            map.insert(target.to_owned(), bad_val);
        }

        let doc = Value::Object(map).to_string();
        let err = match ProviderEndpoints::parse(&doc, &issuer) {
            Ok(ep) => {
                return Err(TestCaseError::fail(format!(
                    "expected rejection for invalid `{target}`, got {ep:?}"
                )));
            }
            Err(err) => err,
        };
        let msg = format!("{err}");
        prop_assert!(
            msg.contains(target),
            "error `{msg}` did not mention missing/invalid field `{target}`"
        );
    }

    #[test]
    fn parse_rejects_non_object_or_malformed_json_and_insecure_token_or_jwks(
        issuer in https_origin(),
        auth in secure_endpoint_url(),
        good_ep in secure_endpoint_url(),
        bad_ep in insecure_url(),
        corrupt_token in any::<bool>(),
        non_obj in non_string_value(),
    ) {
        // Non-object JSON root never succeeds.
        let non_obj_doc = format!("{non_obj}");
        prop_assert!(ProviderEndpoints::parse(&non_obj_doc, &issuer).is_err());

        // Truncated JSON never succeeds. Bound first: a message-less
        // `prop_assert!` stringifies its condition into a format string,
        // and the JSON brace would not survive that.
        let truncated_rejected =
            ProviderEndpoints::parse("{\"issuer\":", &issuer).is_err();
        prop_assert!(truncated_rejected);

        // Insecure token_endpoint or jwks_uri is rejected.
        let (token, jwks) = if corrupt_token {
            (bad_ep.as_str(), good_ep.as_str())
        } else {
            (good_ep.as_str(), bad_ep.as_str())
        };
        let doc =
            Value::Object(valid_doc_map(&issuer, &auth, token, jwks)).to_string();
        let err = match ProviderEndpoints::parse(&doc, &issuer) {
            Ok(ep) => {
                return Err(TestCaseError::fail(format!(
                    "expected insecure endpoint rejection, got {ep:?}"
                )));
            }
            Err(err) => err,
        };
        let msg = format!("{err}");
        prop_assert!(
            msg.contains("https URL"),
            "unexpected insecure endpoint error: {msg}"
        );
    }

    #[test]
    fn discover_rejects_insecure_issuer_and_discovery_url_is_idempotent_under_trailing_slashes(
        bad_issuer in insecure_url(),
        good_origin in https_origin(),
        slashes in 0usize..=5usize,
    ) {
        let with_slashes = format!("{good_origin}{}", "/".repeat(slashes));
        prop_assert_eq!(
            discovery_url(&with_slashes),
            format!("{good_origin}/.well-known/openid-configuration")
        );

        let err = match HttpOidcProvider::discover(
            &bad_issuer,
            "client-id",
            Some("secret".to_owned()),
            "https://app.example/cb",
            60,
        ) {
            Ok(_) => {
                return Err(TestCaseError::fail(format!(
                    "expected insecure issuer `{bad_issuer}` to fail before network I/O"
                )));
            }
            Err(err) => err,
        };
        let msg = format!("{err}");
        prop_assert!(
            msg.contains("https URL"),
            "unexpected insecure issuer error: {msg}"
        );
    }
}

#[test]
fn loopback_discover_redacts_secret_in_debug_and_caches_jwks() -> anyhow::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?;
    let base = format!("http://{addr}");
    let jwks_hits = Arc::new(AtomicUsize::new(0));
    let thread_jwks_hits = Arc::clone(&jwks_hits);
    let thread_base = base.clone();

    let handle = std::thread::spawn(move || -> std::io::Result<()> {
        // Expect exactly 2 HTTP requests: 1 discovery GET + 1 JWKS GET (second JWKS call is cached).
        for _ in 0..2 {
            let (stream, _) = listener.accept()?;
            let mut writer = stream.try_clone()?;
            let mut reader = BufReader::new(stream);
            let mut req_line = String::new();
            reader.read_line(&mut req_line)?;
            loop {
                let mut hdr = String::new();
                reader.read_line(&mut hdr)?;
                if hdr.trim().is_empty() {
                    break;
                }
            }
            let path = req_line.split(' ').nth(1).unwrap_or_default();
            let (status, body) = match path {
                "/.well-known/openid-configuration" => (
                    200u16,
                    json!({
                        "issuer": thread_base,
                        "authorization_endpoint": format!("{thread_base}/authorize"),
                        "token_endpoint": format!("{thread_base}/token"),
                        "jwks_uri": format!("{thread_base}/jwks"),
                    })
                    .to_string(),
                ),
                "/jwks" => {
                    thread_jwks_hits.fetch_add(1, Ordering::SeqCst);
                    (200u16, r#"{"keys":[]}"#.to_owned())
                }
                _ => (404u16, "{}".to_owned()),
            };
            write!(
                writer,
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )?;
            writer.flush()?;
        }
        Ok(())
    });

    let secret = "super-secret-oidc-credential-034111";
    let (config, provider) = HttpOidcProvider::discover(
        &base,
        "audit-client",
        Some(secret.to_owned()),
        "http://127.0.0.1:9/login/oidc/callback",
        60,
    )?;

    assert_eq!(config.policy.issuer, base);
    assert_eq!(provider.endpoints().issuer, base);
    assert_eq!(provider.endpoints().jwks_uri, format!("{base}/jwks"));

    let debug_repr = format!("{provider:?}");
    assert!(!debug_repr.contains(secret));
    assert!(debug_repr.contains(".."));

    let first_jwks = provider.jwks()?;
    let second_jwks = provider.jwks()?;
    assert_eq!(first_jwks, r#"{"keys":[]}"#);
    assert_eq!(second_jwks, first_jwks);
    assert_eq!(jwks_hits.load(Ordering::SeqCst), 1);

    let thread_res = handle
        .join()
        .map_err(|_| anyhow::anyhow!("loopback server thread panicked"))?;
    thread_res?;
    Ok(())
}
