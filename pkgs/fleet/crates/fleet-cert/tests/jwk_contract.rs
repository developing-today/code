#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::algorithm::AlgorithmId;
use fleet_cert::jwk::{public_from_pkcs8, public_to_raw};
use serde_json::json;

#[test]
fn jwk_rejects_invalid_pkcs8_and_unsupported_jwk() {
    assert!(public_from_pkcs8(AlgorithmId::Ed25519, b"not-pkcs8").is_err());
    assert!(public_from_pkcs8(AlgorithmId::P256, &[]).is_err());

    assert!(public_to_raw(&json!({})).is_err());
    assert!(public_to_raw(&json!({"kty": "UNSUPPORTED"})).is_err());
}
