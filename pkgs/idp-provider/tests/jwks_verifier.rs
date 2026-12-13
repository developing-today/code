//! JWKS verifier tests (issue #24977). Oracles: RFC 7638 §3.1 —
//! the worked-example RSA JWK's SHA-256 thumbprint is
//! `NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs`; RFC 7518 §6 —
//! private members (`d`, `p`, `q`, `dp`, `dq`, `qi`, `oth`) and
//! the symmetric member `k` never appear in public key material,
//! so a verifier rejects any key carrying one; RFC 7517 §5 — a
//! JWK Set is an object with a `keys` array. Rotation policy
//! (issue #24977): an unknown `kid` triggers at most one refetch
//! per cooldown window, and every attempt consumes the window.

use std::cell::Cell;

use idp_provider::jwks::{
    FetchError, Jwk, JwkError, Jwks, KeyCache, ResolveOutcome,
    PRIVATE_OR_SYMMETRIC_MEMBERS,
};
use serde_json::json;

/// The RFC 7638 §3.1 example RSA modulus.
const RFC7638_N: &str = "0vx7agoebGcQSuuPiLJXZptN9nndrQmbXEps2aiAFbWhM78LhWx4cbbfAAtVT86zwu1RK7aPFFxuhDR1L6tSoc_BJECPebWKRXjBZCiFV4n3oknjhMstn64tZ_2W-5JsGY4Hc5n9yBXArwl93lqt7_RN5w6Cf0h4QyQ5v-65YGjQR0_FDW2QvzqY368QQMicAtaSqzs8KJZgnYb9c7d0zgdAZHzu6qMQvRL5hajrn1n91CbOpbISD08qNLyrdkt-bFTWhAI4vMQFh6WeZu0fM4lFd2NcRwr3XPksINHaQ-G_xBniIqbw0Ls1jF44-csFCur-kEgU8awapJzKnqDKgw";

fn rsa_jwk(kid: &str) -> serde_json::Value {
    json!({"kty": "RSA", "n": RFC7638_N, "e": "AQAB", "kid": kid})
}

fn ec_jwk(kid: &str) -> serde_json::Value {
    json!({
        "kty": "EC", "crv": "P-256",
        "x": "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc",
        "y": "CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk",
        "kid": kid,
    })
}

#[test]
fn rfc7638_worked_example_thumbprint() {
    // The §3.1 JWK, extra members (alg, kid) and all.
    let jwk = Jwk::parse(&json!({
        "kty": "RSA",
        "n": RFC7638_N,
        "e": "AQAB",
        "alg": "RS256",
        "kid": "2011-04-29",
    }))
    .expect("the RFC example key parses");
    assert_eq!(
        jwk.thumbprint_input(),
        format!("{{\"e\":\"AQAB\",\"kty\":\"RSA\",\"n\":\"{RFC7638_N}\"}}")
    );
    assert_eq!(
        jwk.thumbprint(),
        "NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs"
    );
}

#[test]
fn thumbprint_ignores_extra_members_and_member_order() {
    let plain = Jwk::parse(&rsa_jwk("a")).unwrap();
    let shuffled = Jwk::parse(&json!({
        "kid": "someone-else",
        "use": "sig",
        "alg": "RS384",
        "e": "AQAB",
        "n": RFC7638_N,
        "kty": "RSA",
    }))
    .unwrap();
    assert_eq!(plain.thumbprint(), shuffled.thumbprint());
}

#[test]
fn ec_and_okp_thumbprints_are_canonical() {
    let ec = Jwk::parse(&ec_jwk("ec-1")).unwrap();
    assert_eq!(
        ec.thumbprint_input(),
        "{\"crv\":\"P-256\",\"kty\":\"EC\",\"x\":\"BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc\",\"y\":\"CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk\"}"
    );
    // A SHA-256 digest is 32 bytes → 43 unpadded base64url chars.
    assert_eq!(ec.thumbprint().len(), 43);

    let okp = Jwk::parse(&json!({
        "kty": "OKP", "crv": "Ed25519",
        "x": "CwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCws",
        "kid": "okp-1",
    }))
    .unwrap();
    assert_eq!(
        okp.thumbprint_input(),
        "{\"crv\":\"Ed25519\",\"kty\":\"OKP\",\"x\":\"CwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCws\"}"
    );
    assert_ne!(ec.thumbprint(), okp.thumbprint());
}

#[test]
fn private_and_symmetric_members_are_rejected() {
    for member in PRIVATE_OR_SYMMETRIC_MEMBERS {
        let mut doc = rsa_jwk("victim").as_object().unwrap().clone();
        doc.insert(member.to_string(), json!("AAAA"));
        assert_eq!(
            Jwk::parse(&serde_json::Value::Object(doc)),
            Err(JwkError::PrivateMaterial(member)),
            "member {member} must reject the key",
        );
    }
    // EC and OKP private keys ride in `d` too (RFC 7518 §6.4.1/§6.5.1).
    let mut ec = ec_jwk("ec-1").as_object().unwrap().clone();
    ec.insert("d".to_string(), json!("AAAA"));
    assert_eq!(
        Jwk::parse(&serde_json::Value::Object(ec)),
        Err(JwkError::PrivateMaterial("d"))
    );
    // A symmetric key is nothing but its secret `k` (RFC 7518 §6.4).
    assert_eq!(
        Jwk::parse(&json!({"kty": "oct", "k": "AAAA"})),
        Err(JwkError::PrivateMaterial("k"))
    );
    assert_eq!(
        Jwk::parse(&json!({"kty": "oct"})),
        Err(JwkError::UnsupportedKty("oct".to_string()))
    );
}

#[test]
fn malformed_keys_are_rejected() {
    // Missing a required member.
    assert_eq!(
        Jwk::parse(&json!({"kty": "RSA", "e": "AQAB"})),
        Err(JwkError::MissingMember("n"))
    );
    assert_eq!(
        Jwk::parse(&json!({"kty": "EC", "crv": "P-256", "x": "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc"})),
        Err(JwkError::MissingMember("y"))
    );
    // Unknown family.
    assert_eq!(
        Jwk::parse(&json!({"kty": "OKP2", "crv": "Ed25519", "x": "CwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCwsLCws"})),
        Err(JwkError::UnsupportedKty("OKP2".to_string()))
    );
    // Base64url members must decode as unpadded base64url:
    // padding and non-alphabet characters both fail.
    assert_eq!(
        Jwk::parse(&json!({"kty": "RSA", "n": "AQAB=", "e": "AQAB"})),
        Err(JwkError::InvalidBase64Url("n"))
    );
    assert_eq!(
        Jwk::parse(&json!({"kty": "RSA", "n": "not!base64url", "e": "AQAB"})),
        Err(JwkError::InvalidBase64Url("n"))
    );
    // Not an object at all.
    assert_eq!(Jwk::parse(&json!("RSA")), Err(JwkError::NotAnObject));
}

#[test]
fn jwks_set_parses_looks_up_and_fails_closed() {
    let set = Jwks::parse(&json!({"keys": [rsa_jwk("rsa-1"), ec_jwk("ec-1")]})).unwrap();
    assert_eq!(set.len(), 2);
    assert_eq!(set.get("rsa-1").unwrap().kty(), "RSA");
    assert_eq!(set.get("ec-1").unwrap().kty(), "EC");
    assert!(set.get("nope").is_none());

    // No `keys` array → not a JWKS document.
    assert_eq!(Jwks::parse(&json!({})), Err(JwkError::MissingKeys));
    // A duplicated kid makes selection ambiguous.
    assert_eq!(
        Jwks::parse(&json!({"keys": [rsa_jwk("dup"), ec_jwk("dup")]})),
        Err(JwkError::DuplicateKid("dup".to_string()))
    );
    // One poisoned key rejects the whole set.
    let mut poisoned = rsa_jwk("bad").as_object().unwrap().clone();
    poisoned.insert("d".to_string(), json!("AAAA"));
    assert_eq!(
        Jwks::parse(&json!({"keys": [rsa_jwk("good"), poisoned]})),
        Err(JwkError::PrivateMaterial("d"))
    );
}

#[test]
fn unknown_kid_refetches_once_and_caches() {
    let mut cache = KeyCache::new(
        Jwks::parse(&json!({"keys": [rsa_jwk("old")]})).unwrap(),
        60,
    );
    let calls = Cell::new(0);
    let fetch = |calls: &Cell<i32>| {
        calls.set(calls.get() + 1);
        Ok(Jwks::parse(&json!({"keys": [rsa_jwk("old"), ec_jwk("new")]})).unwrap())
    };

    // Cached kid: no fetch.
    assert_eq!(cache.resolve("old", 100, || fetch(&calls)), ResolveOutcome::Cached);
    assert_eq!(calls.get(), 0);

    // Unknown kid: exactly one fetch, fresh set installed.
    assert_eq!(
        cache.resolve("new", 100, || fetch(&calls)),
        ResolveOutcome::Refreshed
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(cache.last_refetch_at(), Some(100));

    // Now cached: still no second fetch.
    assert_eq!(cache.resolve("new", 101, || fetch(&calls)), ResolveOutcome::Cached);
    assert_eq!(calls.get(), 1);
}

#[test]
fn unknown_kid_refetch_is_rate_limited_by_cooldown() {
    let mut cache = KeyCache::new(
        Jwks::parse(&json!({"keys": [rsa_jwk("old")]})).unwrap(),
        60,
    );
    let calls = Cell::new(0);
    let fetch = |calls: &Cell<i32>| {
        calls.set(calls.get() + 1);
        Ok(Jwks::parse(&json!({"keys": [rsa_jwk("old")]})).unwrap())
    };

    // First unknown kid spends the window even though the fresh
    // set still lacks it.
    assert_eq!(
        cache.resolve("ghost-1", 100, || fetch(&calls)),
        ResolveOutcome::UnknownAfterRefetch
    );
    assert_eq!(calls.get(), 1);

    // A flood of other unknown kids inside the window fetches
    // nothing — the verifier is not a request amplifier.
    assert_eq!(
        cache.resolve("ghost-2", 130, || fetch(&calls)),
        ResolveOutcome::RateLimited
    );
    assert_eq!(
        cache.resolve("ghost-3", 159, || fetch(&calls)),
        ResolveOutcome::RateLimited
    );
    assert_eq!(calls.get(), 1);

    // At the boundary the next refetch is allowed again.
    assert_eq!(
        cache.resolve("ghost-4", 160, || fetch(&calls)),
        ResolveOutcome::UnknownAfterRefetch
    );
    assert_eq!(calls.get(), 2);
}

#[test]
fn failed_fetch_keeps_old_set_and_consumes_cooldown() {
    let mut cache = KeyCache::new(
        Jwks::parse(&json!({"keys": [rsa_jwk("old")]})).unwrap(),
        60,
    );
    let calls = Cell::new(0);
    let failing = |calls: &Cell<i32>| {
        calls.set(calls.get() + 1);
        Err(FetchError)
    };

    assert_eq!(
        cache.resolve("new", 100, || failing(&calls)),
        ResolveOutcome::FetchFailed
    );
    assert_eq!(calls.get(), 1);
    // The previous set survives the failed fetch.
    assert_eq!(cache.resolve("old", 101, || failing(&calls)), ResolveOutcome::Cached);
    assert!(cache.get("old").is_some());
    // And the failed attempt still rate-limits the next one.
    assert_eq!(
        cache.resolve("new", 120, || failing(&calls)),
        ResolveOutcome::RateLimited
    );
    assert_eq!(calls.get(), 1);
}
