#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::admission::AdmissionClaims;

#[test]
fn admission_claims_bridge_preserves_optional_peer_key() {
    let pk = [0x33_u8; 32];
    let with_key =
        AdmissionClaims::bridge("peer-1", "bind-1", "topic-1", Some(pk), Vec::new()).unwrap();
    assert_eq!(with_key.peer_key(), Some(&pk));
    assert_eq!(with_key.peer_id(), "peer-1");
    assert_eq!(with_key.binding_id(), "bind-1");
    assert_eq!(with_key.topic(), "topic-1");

    let without_key =
        AdmissionClaims::bridge("peer-2", "bind-2", "topic-2", None, Vec::new()).unwrap();
    assert_eq!(without_key.peer_key(), None);
}
