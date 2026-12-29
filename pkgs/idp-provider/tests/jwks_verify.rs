//! Tests for the JWKS verifier contract (issue #24977):
//! unknown-`kid` rate-limited refetch, private/symmetric JWK
//! parameter rejection, and RFC 7638 SHA-256 thumbprints.
//! Oracles: RFC 7638 §3.1 (worked thumbprint example), FIPS 180-4
//! (SHA-256 vectors), RFC 7518 §6 (private/symmetric parameters).

use idp_provider::jwks_verify::*;
use std::cell::Cell;
use std::time::{Duration, Instant};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The RFC 7638 §3.1 example RSA JWK.
fn rfc7638_example() -> Jwk {
    Jwk::new(vec![
        ("kty", "RSA"),
        (
            "n",
            "0vx7agoebGcQSuuPiLJXZptN9nndrQmbXEps2aiAFbWhM78LhWx4cbbfAAtVT86zwu1RK7aPFFxuhDR1L6tSoc_BJECPebWKRXjBZCiFV4n3oknjhMstn64tZ_2W-5JsGY4Hc5n9yBXArwl93lqt7_RN5w6Cf0h4QyQ5v-65YGjQR0_FDW2QvzqY368QQMicAtaSqzs8KJZgnYb9c7d0zgdAZHzu6qMQvRL5hajrn1n91CbOpbISD08qNLyrdkt-bFTWhAI4vMQFh6WeZu0fM4lFd2NcRwr3XPksINHaQ-G_xBniIqbw0Ls1jF44-csFCur-kEgU8awapJzKnqDKgw",
        ),
        ("e", "AQAB"),
        ("alg", "RS256"),
        ("kid", "2011-04-29"),
    ])
}

#[test]
fn sha256_published_vectors() {
    assert_eq!(
        hex(&sha256(b"")),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        hex(&sha256(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex(&sha256(
            b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        )),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn rfc7638_example_thumbprint() {
    // RFC 7638 §3.1: the JWK Thumbprint of the example key is
    // "NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs".
    let jwk = rfc7638_example();
    assert_eq!(
        jwk_thumbprint_sha256(&jwk).unwrap(),
        "NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs"
    );
}

#[test]
fn thumbprint_json_uses_only_required_members_in_order() {
    // `alg` and `kid` are NOT thumbprint members (RFC 7638 §3.2):
    // adding or removing them must not change the hashed JSON.
    let jwk = rfc7638_example();
    let json = thumbprint_json(&jwk).unwrap();
    assert!(json.starts_with("{\"e\":\"AQAB\",\"kty\":\"RSA\",\"n\":\"0vx7"));
    assert!(json.ends_with("\"}"));
    assert!(!json.contains("kid"));
    assert!(!json.contains("alg"));
    assert!(!json.contains(' '));
    let bare = Jwk::new(vec![
        ("kty", "RSA"),
        ("n", jwk.get("n").unwrap()),
        ("e", "AQAB"),
    ]);
    assert_eq!(thumbprint_json(&bare).unwrap(), json);
}

#[test]
fn ec_thumbprint_json_member_order() {
    let jwk = Jwk::new(vec![
        ("kty", "EC"),
        ("y", "y-value"),
        ("x", "x-value"),
        ("crv", "P-256"),
        ("kid", "ignored"),
    ]);
    assert_eq!(
        thumbprint_json(&jwk).unwrap(),
        "{\"crv\":\"P-256\",\"kty\":\"EC\",\"x\":\"x-value\",\"y\":\"y-value\"}"
    );
}

#[test]
fn missing_and_unknown_members_are_errors() {
    let no_n = Jwk::new(vec![("kty", "RSA"), ("e", "AQAB")]);
    assert_eq!(
        jwk_thumbprint_sha256(&no_n),
        Err(JwksError::MissingMember("n".to_string()))
    );
    let weird = Jwk::new(vec![("kty", "ZZZ"), ("e", "AQAB")]);
    assert_eq!(
        jwk_thumbprint_sha256(&weird),
        Err(JwksError::UnsupportedKty("ZZZ".to_string()))
    );
}

#[test]
fn private_and_symmetric_params_are_rejected() {
    // Each of d, p, q, k (and the remaining private members) must
    // individually doom an otherwise-valid public key.
    for param in FORBIDDEN_PARAMS {
        let mut jwk = rfc7638_example();
        jwk.members.push((param.to_string(), "secret".to_string()));
        assert_eq!(
            forbidden_params(&jwk),
            vec![param.to_string()],
            "param {param}"
        );
        assert!(
            matches!(
                validate_public_jwk(&jwk),
                Err(JwksError::ForbiddenParams(_))
            ),
            "param {param} must be rejected"
        );
    }
    // The clean example key validates.
    assert_eq!(validate_public_jwk(&rfc7638_example()), Ok(()));
}

#[test]
fn known_kid_never_refetches() {
    let keys = vec![rfc7638_example()];
    let mut limiter = RefetchLimiter::new(Duration::from_secs(60));
    let fetches = Cell::new(0);
    let out = lookup_with_refetch(&keys, "2011-04-29", &mut limiter, Instant::now(), || {
        fetches.set(fetches.get() + 1);
        vec![]
    });
    assert!(matches!(out, LookupOutcome::Found(_)));
    assert_eq!(fetches.get(), 0);
}

#[test]
fn unknown_kid_refetches_once_then_is_rate_limited() {
    let keys = vec![rfc7638_example()];
    let mut limiter = RefetchLimiter::new(Duration::from_secs(60));
    let fetches = Cell::new(0);
    let now = Instant::now();
    // First unknown kid: exactly one refetch; still unknown.
    let out = lookup_with_refetch(&keys, "nope-1", &mut limiter, now, || {
        fetches.set(fetches.get() + 1);
        vec![]
    });
    assert_eq!(out, LookupOutcome::UnknownAfterRefetch);
    assert_eq!(fetches.get(), 1);
    // Second unknown kid inside the cooldown: NO refetch.
    let out = lookup_with_refetch(&keys, "nope-2", &mut limiter, now, || {
        fetches.set(fetches.get() + 1);
        vec![]
    });
    assert_eq!(out, LookupOutcome::UnknownRateLimited);
    assert_eq!(fetches.get(), 1);
    // After the cooldown a refetch is allowed again, and a key
    // that arrives in the refetched set is found.
    let later = now + Duration::from_secs(61);
    let mut arrived = rfc7638_example();
    arrived.members.push(("kid".to_string(), "x".to_string()));
    let fresh = Jwk::new(vec![
        ("kty", "RSA"),
        ("n", "bn"),
        ("e", "AQAB"),
        ("kid", "nope-3"),
    ]);
    let out = lookup_with_refetch(&keys, "nope-3", &mut limiter, later, || {
        fetches.set(fetches.get() + 1);
        vec![fresh.clone()]
    });
    assert_eq!(out, LookupOutcome::Found(fresh));
    assert_eq!(fetches.get(), 2);
    let _ = arrived;
}

#[test]
fn zero_cooldown_always_refetches() {
    let keys: Vec<Jwk> = vec![];
    let mut limiter = RefetchLimiter::new(Duration::ZERO);
    let now = Instant::now();
    for _ in 0..3 {
        let out = lookup_with_refetch(&keys, "ghost", &mut limiter, now, Vec::new);
        assert_eq!(out, LookupOutcome::UnknownAfterRefetch);
    }
}
