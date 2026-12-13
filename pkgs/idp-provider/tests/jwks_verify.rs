//! JWKS verifier hygiene tests (code#24977).
//!
//! Oracles: RFC 7638 §3.1's worked example (the RSA key and its
//! published thumbprint `NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs`),
//! FIPS 180-4's "abc" SHA-256 vector, and the rules modelled in
//! `idp_provider::jwks_verify`: unknown-`kid` refetch is
//! rate-limited to one fetch per interval, private/symmetric JWK
//! members (`d`, `p`, `q`, `k`, …) are rejected at ingest, and
//! optional members never enter the thumbprint.

use idp_provider::jwks_verify::{
    base64url_nopad, jwk_thumbprint_sha256, sha256, thumbprint_json, validate_public_jwk, Jwk,
    JwkError, JwksStore, LookupError, RefetchLimiter,
};

const RFC7638_N: &str = "0vx7agoebGcQSuuPiLJXZptN9nndrQmbXEps2aiAFbWhM78LhWx4cbbfAAtVT86zwu1RK7aPFFxuhDR1L6tSoc_BJECPebWKRXjBZCiFV4n3oknjhMstn64tZ_2W-5JsGY4Hc5n9yBXArwl93lqt7_RN5w6Cf0h4QyQ5v-65YGjQR0_FDW2QvzqY368QQMicAtaSqzs8KJZgnYb9c7d0zgdAZHzu6qMQvRL5hajrn1n91CbOpbISD08qNLyrdkt-bFTWhAI4vMQFh6WeZu0fM4lFd2NcRwr3XPksINHaQ-G_xBniIqbw0Ls1jF44-csFCur-kEgU8awapJzKnqDKgw";

fn rfc7638_key() -> Jwk {
    Jwk::new(&[
        ("kty", "RSA"),
        ("n", RFC7638_N),
        ("e", "AQAB"),
        ("alg", "RS256"),
        ("kid", "2011-04-29"),
    ])
}

fn rsa_key(kid: &str) -> Jwk {
    Jwk::new(&[("kty", "RSA"), ("n", "sXchDaQebHnPiGvyDOAT4saGEUetSyo9MKLOoWFsueri23bOdgWp4Dy1WlUzewgfBW_l0zo5Ea8b0m1dXbMvDTSYLJaKsfQnS9uK6zW3sP7L8mLhqD_VlrMX9J8xVrhYPcCuP6sYbA"), ("e", "AQAB"), ("kid", kid)])
}

#[test]
fn sha256_matches_fips_abc_vector() {
    let digest = sha256(b"abc");
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(
        hex,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(base64url_nopad(&[0xfb, 0xff, 0xfe]), "-__-");
}

#[test]
fn thumbprint_matches_rfc7638_worked_example() {
    let key = rfc7638_key();
    assert_eq!(
        thumbprint_json(&key).unwrap(),
        format!("{{\"e\":\"AQAB\",\"kty\":\"RSA\",\"n\":\"{RFC7638_N}\"}}")
    );
    assert_eq!(
        jwk_thumbprint_sha256(&key).unwrap(),
        "NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs"
    );
}

#[test]
fn thumbprint_ignores_optional_members() {
    let bare = Jwk::new(&[("kty", "RSA"), ("n", RFC7638_N), ("e", "AQAB")]);
    assert_eq!(
        jwk_thumbprint_sha256(&bare).unwrap(),
        jwk_thumbprint_sha256(&rfc7638_key()).unwrap()
    );
}

#[test]
fn private_and_symmetric_members_are_rejected() {
    for member in ["d", "p", "q", "dp", "dq", "qi", "k"] {
        let mut key = rsa_key("k1");
        key.members.insert(member.to_string(), "AA".to_string());
        assert_eq!(
            validate_public_jwk(&key),
            Err(JwkError::PrivateMember(member.to_string())),
            "member {member} must be rejected"
        );
    }
    let oct = Jwk::new(&[("kty", "oct"), ("k", "AyM1SysPpbyDfgZld3umj1qzKObwVMkoqQ-EstJQLr_T-1qS0gZH75aKtMN3Yj0iPS4hcgUuTwjAzZr1Z9CAow"), ("kid", "h1")]);
    assert_eq!(validate_public_jwk(&oct), Err(JwkError::SymmetricKeyType));
    let incomplete = Jwk::new(&[("kty", "RSA"), ("e", "AQAB"), ("kid", "k2")]);
    assert_eq!(
        validate_public_jwk(&incomplete),
        Err(JwkError::MissingMember("n".to_string()))
    );
}

#[test]
fn unknown_kid_refetches_once_and_finds_the_rotated_key() {
    let mut store =
        JwksStore::from_keys(vec![rsa_key("old")], RefetchLimiter::new(60)).unwrap();
    let found = store
        .resolve("new", 1_000, || Some(vec![rsa_key("old"), rsa_key("new")]))
        .unwrap();
    assert_eq!(found.kid(), Some("new"));
    assert_eq!(store.limiter.refetch_count, 1);
}

#[test]
fn unknown_kid_refetch_is_rate_limited() {
    let mut store =
        JwksStore::from_keys(vec![rsa_key("old")], RefetchLimiter::new(60)).unwrap();
    // First miss spends the one allowed fetch; the key stays unknown.
    assert_eq!(
        store.resolve("nope", 1_000, || Some(vec![rsa_key("old")])),
        Err(LookupError::UnknownKid)
    );
    assert_eq!(store.limiter.refetch_count, 1);
    // A second forged kid inside the interval must not fetch again.
    let mut fetched = false;
    let result = store.resolve("also-nope", 1_030, || {
        fetched = true;
        Some(vec![rsa_key("also-nope")])
    });
    assert_eq!(
        result,
        Err(LookupError::RateLimited {
            retry_after_seconds: 30
        })
    );
    assert!(!fetched, "rate-limited lookup must not call the fetcher");
    assert_eq!(store.limiter.refetch_count, 1);
    // After the interval the same kid resolves via a fresh fetch.
    let found = store
        .resolve("also-nope", 1_060, || Some(vec![rsa_key("also-nope")]))
        .unwrap();
    assert_eq!(found.kid(), Some("also-nope"));
    assert_eq!(store.limiter.refetch_count, 2);
}

#[test]
fn refetched_set_with_private_material_is_rejected_wholesale() {
    let mut store =
        JwksStore::from_keys(vec![rsa_key("old")], RefetchLimiter::new(60)).unwrap();
    let mut poisoned = rsa_key("new");
    poisoned.members.insert("d".to_string(), "AA".to_string());
    let result = store.resolve("new", 2_000, || Some(vec![poisoned]));
    assert_eq!(
        result,
        Err(LookupError::InvalidKey(JwkError::PrivateMember(
            "d".to_string()
        )))
    );
    // The previous set is untouched by the rejected refetch.
    assert!(store.get("old").is_some());
}
