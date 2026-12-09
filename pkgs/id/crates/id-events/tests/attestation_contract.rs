#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_events::attestation::{
    CLAIM_KIND, GENESIS_KIND, GenesisAgreement, MatchState, ResultClaim,
};
use iroh_blobs::Hash;

#[test]
fn attestation_kind_constants_are_stable() {
    assert_eq!(GENESIS_KIND, "attestation.genesis");
    assert_eq!(CLAIM_KIND, "attestation.claim");
}

#[test]
fn genesis_agreement_body_round_trip_and_hash_determinism() {
    let agreement = GenesisAgreement {
        game_id: "chess-001".to_owned(),
        logic_hash: Hash::new(b"logic-v1"),
        players: [[1u8; 32], [2u8; 32]],
        witness: None,
        objection_window_secs: 600,
        witness_terms: None,
    };

    let body_a = agreement.body().expect("encode genesis body");
    let body_b = agreement.body().expect("encode genesis body again");
    assert_eq!(body_a, body_b);

    let decoded = GenesisAgreement::from_body(&body_a).expect("decode genesis body");
    assert_eq!(decoded, agreement);

    let hash_a = agreement.agreement_hash().expect("hash genesis");
    let hash_b = decoded.agreement_hash().expect("hash decoded genesis");
    assert_eq!(hash_a, hash_b);
}

#[test]
fn result_claim_body_round_trip_and_match_state_variants() {
    let claim = ResultClaim {
        agreement: Hash::new(b"agreement-1"),
        outcome: "p1-win".to_owned(),
        final_state_hash: Hash::new(b"final-state-1"),
        frontiers: vec![Hash::new(b"f1"), Hash::new(b"f2")],
    };

    let bytes = claim.body().expect("encode result claim");
    let decoded = ResultClaim::from_body(&bytes).expect("decode result claim");
    assert_eq!(decoded, claim);

    assert_ne!(MatchState::Proposed, MatchState::Agreed);
    assert_ne!(MatchState::Agreed, MatchState::Disputed);
    assert_ne!(MatchState::Proposed, MatchState::Disputed);
}
