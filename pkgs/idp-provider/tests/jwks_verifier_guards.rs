//! JWKS verifier guard tests (issue #24977).
//!
//! Oracles: the RFC 7638 §3.1 example JWK and its published
//! thumbprint; RFC 7517/8725 key hygiene (no private or symmetric
//! material in a public key set); the refetch-gate contract from
//! the issue (rate-limited refetch on unknown `kid`).

use idp_provider::jwks_guard::{
    parse_public_jwks, thumbprint_rfc7638, JwksGuardError, KidLookup, UnknownKidRefetchGate,
};
use serde_json::json;

/// The RFC 7638 §3.1 example RSA JWK.
fn rfc7638_example() -> serde_json::Value {
    json!({
        "kty": "RSA",
        "n": "0vx7agoebGcQSuuPiLJXZptN9nndrQmbXEps2aiAFbWhM78LhWx4cbbfAAtVT86zwu1RK7aPFFxuhDR1L6tSoc_BJECPebWKRXjBZCiFV4n3oknjhMstn64tZ_2W-5JsGY4Hc5n9yBXArwl93lqt7_RN5w6Cf0h4QyQ5v-65YGjQR0_FDW2QvzqY368QQMicAtaSqzs8KJZgnYb9c7d0zgdAZHzu6qMQvRL5hajrn1n91CbOpbISD08qNLyrdkt-bFTWhAI4vMQFh6WeZu0fM4lFd2NcRwr3XPksINHaQ-G_xBniIqbw0Ls1jF44-csFCur-kEgU8awapJzKnqDKgw",
        "e": "AQAB",
        "alg": "RS256",
        "kid": "2011-04-29"
    })
}

const RFC7638_THUMBPRINT: &str = "NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs";

#[test]
fn rfc7638_example_vector_matches_published_thumbprint() {
    let tp = thumbprint_rfc7638(&rfc7638_example()).expect("thumbprint computes");
    assert_eq!(tp, RFC7638_THUMBPRINT);
}

#[test]
fn thumbprint_ignores_member_order_and_extra_members() {
    // Same required members, different order, extra members added:
    // RFC 7638 §3 says only the required members participate.
    let shuffled = json!({
        "kid": "someone-else",
        "use": "sig",
        "e": "AQAB",
        "x5t#S256": "ignored",
        "n": "0vx7agoebGcQSuuPiLJXZptN9nndrQmbXEps2aiAFbWhM78LhWx4cbbfAAtVT86zwu1RK7aPFFxuhDR1L6tSoc_BJECPebWKRXjBZCiFV4n3oknjhMstn64tZ_2W-5JsGY4Hc5n9yBXArwl93lqt7_RN5w6Cf0h4QyQ5v-65YGjQR0_FDW2QvzqY368QQMicAtaSqzs8KJZgnYb9c7d0zgdAZHzu6qMQvRL5hajrn1n91CbOpbISD08qNLyrdkt-bFTWhAI4vMQFh6WeZu0fM4lFd2NcRwr3XPksINHaQ-G_xBniIqbw0Ls1jF44-csFCur-kEgU8awapJzKnqDKgw",
        "kty": "RSA"
    });
    assert_eq!(
        thumbprint_rfc7638(&shuffled).expect("thumbprint computes"),
        RFC7638_THUMBPRINT
    );
}

#[test]
fn parse_accepts_public_set_and_thumbprints_each_key() {
    let doc = json!({ "keys": [rfc7638_example()] });
    let keys = parse_public_jwks(&doc).expect("public set parses");
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].kid, "2011-04-29");
    assert_eq!(keys[0].kty, "RSA");
    assert_eq!(keys[0].thumbprint, RFC7638_THUMBPRINT);
}

#[test]
fn parse_rejects_rsa_private_parameter() {
    let mut key = rfc7638_example();
    key["d"] = json!("private-exponent-must-never-ship");
    let doc = json!({ "keys": [key] });
    match parse_public_jwks(&doc) {
        Err(JwksGuardError::PrivateParameter { param, .. }) => assert_eq!(param, "d"),
        other => panic!("expected PrivateParameter(d), got {other:?}"),
    }
}

#[test]
fn parse_rejects_symmetric_material() {
    // An oct key in a public set is symmetric material, full stop.
    let oct = json!({ "keys": [{ "kty": "oct", "kid": "sym1", "k": "AyM1SysPpbyDfgZld3umj1qzKObwVMkoqQ-EstJQLr_T-1qS0gZH75aKtMN3Yj0iPS4hcgUuTwjAzZr1Z9CAow" }] });
    assert!(matches!(
        parse_public_jwks(&oct),
        Err(JwksGuardError::SymmetricKey { .. })
    ));
    // A `k` member smuggled onto a public RSA key is rejected too.
    let mut key = rfc7638_example();
    key["k"] = json!("smuggled-symmetric-value");
    let doc = json!({ "keys": [key] });
    assert!(matches!(
        parse_public_jwks(&doc),
        Err(JwksGuardError::PrivateParameter { param: "k", .. })
    ));
}

#[test]
fn unknown_kid_refetch_is_rate_limited() {
    let keys = parse_public_jwks(&json!({ "keys": [rfc7638_example()] })).unwrap();
    let mut gate = UnknownKidRefetchGate::new(60);
    assert_eq!(
        gate.lookup(&keys, "unknown-1", 1_000),
        KidLookup::UnknownRefetchAllowed
    );
    assert_eq!(
        gate.lookup(&keys, "unknown-2", 1_030),
        KidLookup::UnknownRefetchRateLimited
    );
    assert_eq!(
        gate.lookup(&keys, "unknown-3", 1_061),
        KidLookup::UnknownRefetchAllowed
    );
}

#[test]
fn known_kid_never_triggers_refetch() {
    let keys = parse_public_jwks(&json!({ "keys": [rfc7638_example()] })).unwrap();
    let mut gate = UnknownKidRefetchGate::new(60);
    assert_eq!(gate.lookup(&keys, "2011-04-29", 500), KidLookup::Found(0));
    // The known-kid hit left the gate untouched: an unknown kid at
    // the same instant is still allowed its first refetch.
    assert_eq!(
        gate.lookup(&keys, "unknown", 500),
        KidLookup::UnknownRefetchAllowed
    );
}
