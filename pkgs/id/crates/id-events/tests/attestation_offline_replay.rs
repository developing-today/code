//! Defensive offline-replay verification tests for `id_events::attestation` (#2248).
//!
//! Covers mutual-genesis and concurring-claim state transitions, duplicate-seat
//! and non-player signing refusals, claim signing outcome/agreement guards,
//! conflicting claims and single-player equivocation forks, ignored third-party
//! or unseated-outcome claims, and duplicate-key / unknown-field JSON decoding.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_events::attestation::{
    GenesisAgreement, MatchState, PlayerId, ResultClaim, SignError, author_id, compute_state,
    player_id, sign_claim, sign_genesis,
};
use p2panda_core::{Hash, SigningKey};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_id(id: &PlayerId) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

fn make_agreement(p1: PlayerId, p2: PlayerId) -> GenesisAgreement {
    GenesisAgreement {
        game_id: "tic-tac-toe".to_owned(),
        logic_hash: Hash::digest(b"main.roc-v1"),
        players: [p1, p2],
        witness: None,
        objection_window_secs: 120,
        witness_terms: None,
    }
}

#[test]
fn mutual_genesis_and_concurring_claims_reach_agreed_ignoring_frontier_differences() {
    let k1 = key(0x11);
    let k2 = key(0x22);
    let p1 = player_id(&k1);
    let p2 = player_id(&k2);
    let ag = make_agreement(p1, p2);
    let ag_hash = ag.agreement_hash().expect("agreement hash");

    let g1 = sign_genesis(&k1, 0, None, &ag, vec![]).expect("p1 signs genesis");
    let g2 = sign_genesis(&k2, 0, None, &ag, vec![]).expect("p2 signs genesis");
    assert_eq!(author_id(&g1), p1);
    assert_eq!(author_id(&g2), p2);

    // Only one genesis -> Proposed.
    assert_eq!(
        compute_state(&ag, &[(p1, ag.clone())], &[]),
        MatchState::Proposed
    );

    let final_hash = Hash::digest(b"final-board-p1-wins");
    let claim1 = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1),
        final_state_hash: final_hash,
        frontiers: vec![],
    };
    let claim2 = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1),
        final_state_hash: final_hash,
        frontiers: vec![Hash::digest(b"frontier-a"), Hash::digest(b"frontier-b")],
    };

    // Only one claim -> Proposed.
    let genesis = [(p1, ag.clone()), (p2, ag.clone())];
    assert_eq!(
        compute_state(&ag, &genesis, &[(p1, claim1.clone())]),
        MatchState::Proposed
    );

    // Both players concur on outcome and final_state_hash despite different frontiers -> Agreed.
    assert_eq!(
        compute_state(&ag, &genesis, &[(p1, claim1), (p2, claim2)]),
        MatchState::Agreed
    );
}

#[test]
fn duplicate_seat_and_non_player_signing_refused() {
    let k1 = key(0x31);
    let k2 = key(0x32);
    let k3 = key(0x33);
    let p1 = player_id(&k1);
    let p2 = player_id(&k2);

    let dup_ag = make_agreement(p1, p1);
    assert!(matches!(
        sign_genesis(&k1, 0, None, &dup_ag, vec![]),
        Err(SignError::DuplicateSeat)
    ));

    // Even if duplicate-seat genesis and claims are forced into compute_state, it stays Proposed.
    let dup_hash = dup_ag.agreement_hash().expect("dup hash");
    let dup_claim = ResultClaim {
        agreement: dup_hash,
        outcome: "draw".to_owned(),
        final_state_hash: Hash::digest(b"draw"),
        frontiers: vec![],
    };
    assert_eq!(
        compute_state(&dup_ag, &[(p1, dup_ag.clone())], &[(p1, dup_claim)]),
        MatchState::Proposed
    );

    // Third-party signer is refused by sign_genesis.
    let valid_ag = make_agreement(p1, p2);
    assert!(matches!(
        sign_genesis(&k3, 0, None, &valid_ag, vec![]),
        Err(SignError::NotAPlayer)
    ));
}

#[test]
fn claim_signing_guards_outcome_agreement_hash_and_player_membership() {
    let k1 = key(0x41);
    let k2 = key(0x42);
    let k3 = key(0x43);
    let p1 = player_id(&k1);
    let p2 = player_id(&k2);
    let ag = make_agreement(p1, p2);
    let ag_hash = ag.agreement_hash().expect("agreement hash");

    // Wrong agreement hash -> AgreementMismatch.
    let wrong_ag = ResultClaim {
        agreement: Hash::digest(b"other-agreement"),
        outcome: "draw".to_owned(),
        final_state_hash: Hash::digest(b"state"),
        frontiers: vec![],
    };
    assert!(matches!(
        sign_claim(&k1, 1, None, &ag, &wrong_ag, vec![]),
        Err(SignError::AgreementMismatch)
    ));

    // Non-player signer -> NotAPlayer.
    let draw_claim = ResultClaim {
        agreement: ag_hash,
        outcome: "draw".to_owned(),
        final_state_hash: Hash::digest(b"state"),
        frontiers: vec![],
    };
    assert!(matches!(
        sign_claim(&k3, 0, None, &ag, &draw_claim, vec![]),
        Err(SignError::NotAPlayer)
    ));

    // Uppercase hex or malformed outcome -> InvalidOutcome.
    let bad_outcome = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1).to_ascii_uppercase(),
        final_state_hash: Hash::digest(b"state"),
        frontiers: vec![],
    };
    assert!(matches!(
        sign_claim(&k1, 1, None, &ag, &bad_outcome, vec![]),
        Err(SignError::InvalidOutcome)
    ));

    // Valid "draw" signs cleanly.
    assert!(sign_claim(&k1, 0, None, &ag, &draw_claim, vec![]).is_ok());
}

#[test]
fn conflicting_claims_and_single_player_equivocation_fork_compute_disputed() {
    let p1 = player_id(&key(0x51));
    let p2 = player_id(&key(0x52));
    let ag = make_agreement(p1, p2);
    let ag_hash = ag.agreement_hash().expect("agreement hash");
    let genesis = [(p1, ag.clone()), (p2, ag.clone())];

    let c1 = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1),
        final_state_hash: Hash::digest(b"state-a"),
        frontiers: vec![],
    };
    let c2_wrong_winner = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p2),
        final_state_hash: Hash::digest(b"state-a"),
        frontiers: vec![],
    };
    assert_eq!(
        compute_state(&ag, &genesis, &[(p1, c1.clone()), (p2, c2_wrong_winner)]),
        MatchState::Disputed
    );

    // Same outcome but different final_state_hash -> Disputed.
    let c2_wrong_state = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1),
        final_state_hash: Hash::digest(b"state-b"),
        frontiers: vec![],
    };
    assert_eq!(
        compute_state(&ag, &genesis, &[(p1, c1.clone()), (p2, c2_wrong_state)]),
        MatchState::Disputed
    );

    // Single player equivocating with two different positions -> Disputed even without p2's claim.
    let c1_fork = ResultClaim {
        agreement: ag_hash,
        outcome: "draw".to_owned(),
        final_state_hash: Hash::digest(b"state-a"),
        frontiers: vec![],
    };
    assert_eq!(
        compute_state(&ag, &genesis, &[(p1, c1.clone()), (p1, c1_fork)]),
        MatchState::Disputed
    );

    // Replaying the same position with updated frontiers is idempotent (stays Proposed without p2).
    let c1_replay = ResultClaim {
        frontiers: vec![Hash::digest(b"later-frontier")],
        ..c1.clone()
    };
    assert_eq!(
        compute_state(&ag, &genesis, &[(p1, c1), (p1, c1_replay)]),
        MatchState::Proposed
    );
}

#[test]
fn non_player_wrong_agreement_and_unseated_hex_claims_ignored() {
    let p1 = player_id(&key(0x61));
    let p2 = player_id(&key(0x62));
    let bystander = player_id(&key(0x63));
    let ag = make_agreement(p1, p2);
    let ag_hash = ag.agreement_hash().expect("agreement hash");
    let genesis = [(p1, ag.clone()), (p2, ag.clone())];

    let valid_p1 = ResultClaim {
        agreement: ag_hash,
        outcome: "draw".to_owned(),
        final_state_hash: Hash::digest(b"final"),
        frontiers: vec![],
    };
    let bystander_claim = valid_p1.clone();
    let wrong_ag_p2 = ResultClaim {
        agreement: Hash::digest(b"other"),
        ..valid_p1.clone()
    };
    let unseated_outcome_p2 = ResultClaim {
        outcome: hex_id(&bystander),
        ..valid_p1.clone()
    };

    // None of the invalid/foreign claims can push the match out of Proposed.
    assert_eq!(
        compute_state(
            &ag,
            &genesis,
            &[
                (p1, valid_p1),
                (bystander, bystander_claim),
                (p2, wrong_ag_p2),
                (p2, unseated_outcome_p2),
            ],
        ),
        MatchState::Proposed
    );
}

#[test]
fn duplicate_json_keys_and_unknown_fields_rejected_on_decode() {
    let p1 = player_id(&key(0x71));
    let p2 = player_id(&key(0x72));
    let ag = make_agreement(p1, p2);
    let ag_bytes = ag.body().expect("serialize agreement");
    assert_eq!(
        GenesisAgreement::from_body(&ag_bytes).expect("round-trip"),
        ag
    );

    // Duplicate key injection must fail.
    let mut dup_ag = br#"{"objection_window_secs":0,"#.to_vec();
    dup_ag.extend_from_slice(&ag_bytes[1..]);
    assert!(GenesisAgreement::from_body(&dup_ag).is_err());

    // Unknown field injection on ResultClaim must fail.
    let claim = ResultClaim {
        agreement: ag.agreement_hash().expect("hash"),
        outcome: "draw".to_owned(),
        final_state_hash: Hash::digest(b"s"),
        frontiers: vec![],
    };
    let mut val = serde_json::to_value(&claim).expect("to_value");
    val.as_object_mut()
        .expect("object")
        .insert("extra".to_owned(), serde_json::json!(1));
    let smuggled = serde_json::to_vec(&val).expect("to_vec");
    assert!(ResultClaim::from_body(&smuggled).is_err());
}
