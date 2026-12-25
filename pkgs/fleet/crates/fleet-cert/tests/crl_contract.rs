#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_cert::crl::inspect;

#[test]
fn crl_inspect_rejects_empty_and_malformed_der() {
    assert!(inspect(&[]).is_err());
    assert!(inspect(b"not-a-valid-x509-crl").is_err());
    assert!(inspect(&[0x30, 0x00]).is_err());
}
