#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::attestation::{
    CLAIM_KIND, GENESIS_KIND, GenesisAgreement, ResultClaim, player_id,
};
use p2panda_core::{Hash, SigningKey};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn genesis_agreement_round_trips_and_hashes_deterministically() {
    let p1 = player_id(&key(1));
    let p2 = player_id(&key(2));
    let agreement = GenesisAgreement {
        game_id: "match-b86-1".to_owned(),
        logic_hash: Hash::digest(b"rules-v1"),
        players: [p1, p2],
        witness: None,
        objection_window_secs: 60,
        witness_terms: None,
    };

    let bytes = agreement.body().expect("encode genesis");
    let decoded = GenesisAgreement::from_body(&bytes).expect("decode genesis");
    assert_eq!(decoded, agreement);

    let h1 = agreement.agreement_hash().expect("hash 1");
    let h2 = decoded.agreement_hash().expect("hash 2");
    assert_eq!(h1, h2);
    assert_eq!(GENESIS_KIND, "attestation.genesis");
    assert_eq!(CLAIM_KIND, "attestation.claim");
}

#[test]
fn result_claim_round_trips_and_rejects_duplicate_json_keys() {
    let claim = ResultClaim {
        agreement: Hash::digest(b"agreement-1"),
        outcome: "p1-win".to_owned(),
        final_state_hash: Hash::digest(b"state-final"),
        frontiers: vec![Hash::digest(b"f1"), Hash::digest(b"f2")],
    };

    let bytes = claim.body().expect("encode claim");
    let decoded = ResultClaim::from_body(&bytes).expect("decode claim");
    assert_eq!(decoded, claim);

    let dup_json = br#"{"agreement":"00","outcome":"a","outcome":"b"}"#;
    assert!(ResultClaim::from_body(dup_json).is_err());
}

#[test]
fn player_id_is_distinct_for_distinct_signing_keys() {
    let a = player_id(&key(10));
    let b = player_id(&key(11));
    assert_ne!(a, b);
    assert_eq!(a, player_id(&key(10)));
}
