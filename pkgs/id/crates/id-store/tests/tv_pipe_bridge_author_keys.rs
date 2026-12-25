#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::admission::AdmissionClaims;

#[test]
fn admission_claims_bridge_preserves_author_keys_in_order() {
    let k1 = [0x41_u8; 32];
    let k2 = [0x42_u8; 32];
    let claims =
        AdmissionClaims::bridge("peer-a", "bind-a", "topic-a", None, vec![k1, k2]).unwrap();
    assert_eq!(claims.author_keys(), &[k1, k2]);
}
