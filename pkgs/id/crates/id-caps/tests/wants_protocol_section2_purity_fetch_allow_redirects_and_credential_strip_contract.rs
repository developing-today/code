//! Contract tests pinning `WANTS_PROTOCOL.md` Section 2.2 (lines 137-138):
//! `fetch_policy::MAX_REDIRECT_HOPS` (5) vs `MAX_HTTP_FETCH_REDIRECTS` (3),
//! `fetch_policy::CREDENTIAL_HEADERS` & `strip_credential_headers`,
//! `RedirectChain` hop-limit and HTTPS-downgrade enforcement, `check_response_size`,
//! and `http_fetch_url::MAX_HTTP_FETCH_SOURCES` (64) with `HttpFetchSource`.

use std::collections::BTreeSet;

use id_caps::fetch_policy::{
    CREDENTIAL_HEADERS, FetchAllowRule, FetchPolicy, FetchRefusal, MAX_REDIRECT_HOPS,
    RedirectChain, check_response_size, strip_credential_headers,
};
use id_caps::http_fetch_url::{
    HttpFetchSource, MAX_HTTP_FETCH_SOURCES, http_fetch_source_admits, validate_http_fetch_entry,
};
use id_caps::world_caps::MAX_HTTP_FETCH_REDIRECTS;

#[test]
fn redirect_hop_limits_and_credential_headers_match_section2() {
    assert_eq!(MAX_REDIRECT_HOPS, 5);
    assert_eq!(MAX_HTTP_FETCH_REDIRECTS, 3);
    assert_ne!(MAX_REDIRECT_HOPS, MAX_HTTP_FETCH_REDIRECTS);
    assert_eq!(
        CREDENTIAL_HEADERS,
        &[
            "authorization",
            "cookie",
            "proxy-authorization",
            "x-api-key",
            "x-auth-token",
        ]
    );

    let mut headers = vec![
        (String::from("Accept"), String::from("application/json")),
        (String::from("Authorization"), String::from("Bearer s3cr3t")),
        (String::from("COOKIE"), String::from("sid=abc")),
        (String::from("Proxy-Authorization"), String::from("Basic x")),
        (String::from("X-Api-Key"), String::from("key-1")),
        (String::from("X-Auth-Token"), String::from("tok-1")),
        (String::from("Cache-Control"), String::from("no-cache")),
    ];
    let removed = strip_credential_headers(&mut headers);
    assert_eq!(
        removed,
        vec![
            String::from("authorization"),
            String::from("cookie"),
            String::from("proxy-authorization"),
            String::from("x-api-key"),
            String::from("x-auth-token"),
        ]
    );
    assert_eq!(
        headers,
        vec![
            (String::from("Accept"), String::from("application/json")),
            (String::from("Cache-Control"), String::from("no-cache")),
        ]
    );
}

#[test]
fn redirect_chain_enforces_max_redirect_hops_and_downgrade_refusal() {
    let mut schemes = BTreeSet::new();
    schemes.insert(String::from("https"));
    let mut methods = BTreeSet::new();
    methods.insert(String::from("GET"));
    let rule = FetchAllowRule {
        host: String::from("api.example.com"),
        schemes,
        methods,
        path_prefixes: vec![String::from("/")],
        max_bytes: 1024,
        freshness_ttl_ms: Some(60_000),
    };

    assert_eq!(check_response_size(&rule, 1024), Ok(()));
    assert_eq!(
        check_response_size(&rule, 1025),
        Err(FetchRefusal::TooLarge {
            bytes: 1025,
            max_bytes: 1024,
        })
    );

    let policy = FetchPolicy::new(vec![rule]);
    assert!(policy.is_ok());
    if let Ok(policy) = policy {
        let chain = RedirectChain::start(&policy, "GET", "https://api.example.com/start");
        assert!(chain.is_ok());
        if let Ok(mut chain) = chain {
            assert_eq!(chain.hops(), 0);
            for hop in 1..=MAX_REDIRECT_HOPS {
                let next_url = format!("https://api.example.com/hop/{hop}");
                assert!(chain.follow(&policy, &next_url).is_ok());
                assert_eq!(chain.hops(), hop);
                assert_eq!(chain.current(), next_url);
            }
            // Hop MAX_REDIRECT_HOPS + 1 is refused with TooManyRedirects.
            assert_eq!(
                chain.follow(&policy, "https://api.example.com/hop/6"),
                Err(FetchRefusal::TooManyRedirects)
            );
        }

        let downgrade_chain =
            RedirectChain::start(&policy, "GET", "https://api.example.com/secure");
        assert!(downgrade_chain.is_ok());
        if let Ok(mut chain) = downgrade_chain {
            let res = chain.follow(&policy, "http://api.example.com/insecure");
            assert!(matches!(res, Err(FetchRefusal::Downgrade(_))));
        }
    }
}

#[test]
fn http_fetch_sources_limit_and_source_admission_match_section2() {
    assert_eq!(MAX_HTTP_FETCH_SOURCES, 64);

    let source = HttpFetchSource {
        entry: String::from("data.example.com"),
        capture_lifetime_ms: Some(30_000),
    };
    assert!(http_fetch_source_admits(
        &source,
        "https://data.example.com/v1/items"
    ));
    assert!(!http_fetch_source_admits(
        &source,
        "https://data.example.com:8443/v1/items"
    ));
    assert!(!http_fetch_source_admits(
        &source,
        "https://other.example.com/v1/items"
    ));

    let canon = validate_http_fetch_entry("DATA.Example.COM:8443");
    assert!(canon.is_ok());
    if let Ok(entry) = canon {
        assert_eq!(entry, "data.example.com:8443");
    }
    assert!(validate_http_fetch_entry("https://data.example.com").is_err());
    assert!(validate_http_fetch_entry("*.example.com").is_err());

    // Serde round-trip and deny_unknown_fields on HttpFetchSource.
    let parsed: Result<HttpFetchSource, _> =
        serde_json::from_str(r#"{"entry":"data.example.com","capture_lifetime_ms":30000}"#);
    assert!(parsed.is_ok());
    if let Ok(decoded) = parsed {
        assert_eq!(decoded, source);
    }
    let unknown: Result<HttpFetchSource, _> =
        serde_json::from_str(r#"{"entry":"data.example.com","extra":true}"#);
    assert!(unknown.is_err());
}
