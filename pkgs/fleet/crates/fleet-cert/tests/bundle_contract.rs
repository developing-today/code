#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::bundle::{base64_decode, base64_encode, pem_decode_all, pem_encode, sha256_hex};

#[test]
fn bundle_sha256_and_base64_round_trip() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );

    let payload = b"fleet-cert-bundle-contract-payload";
    let encoded = base64_encode(payload);
    let decoded = base64_decode(&encoded).unwrap();
    assert_eq!(decoded, payload);
    assert!(base64_decode("!!!invalid!!!").is_err());
}

#[test]
fn bundle_pem_encode_and_decode_all_round_trip() {
    let der_a = b"\x30\x03\x02\x01\x01";
    let der_b = b"\x30\x03\x02\x01\x02";
    let combined = format!(
        "{}\n{}",
        pem_encode("CERTIFICATE", der_a),
        pem_encode("CERTIFICATE", der_b)
    );
    let blocks = pem_decode_all(&combined).unwrap();
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].0, "CERTIFICATE");
    assert_eq!(blocks[0].1, der_a);
    assert_eq!(blocks[1].1, der_b);
}
