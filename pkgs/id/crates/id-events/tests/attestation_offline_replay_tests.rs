//! Offline-replay verification and signature-chain integration tests for
//! [`id_events::attestation`] (Refs #2248, #2037, #2863, #6424, #6441, #8794).
//!
//! Covers end-to-end `sign_genesis` / `sign_claim` + `id_store::chain::decode`
//! author verification, slice-permutation order independence, equivocation
//! precedence, malformed outcome rejection, canonical JSON key-order hashing,
//! and pinning the current duplicate-seat `sign_claim` and genesis-equivocation
//! gaps documented in `EXPOSITION.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_events::attestation::{
    CLAIM_KIND, GENESIS_KIND, GenesisAgreement, MatchState, PlayerId, ResultClaim, SignError,
    author_id, compute_state, player_id, sign_claim, sign_genesis,
};
use id_store::chain;
use p2panda_core::{Hash, SigningKey};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_id(id: &PlayerId) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}

fn make_agreement(p1: PlayerId, p2: PlayerId) -> GenesisAgreement {
    GenesisAgreement {
        game_id: String::from("tic-tac-toe-offline"),
        logic_hash: Hash::digest(b"logic-v1"),
        players: [p1, p2],
        witness: None,
        objection_window_secs: 120,
        witness_terms: None,
    }
}

/// Full offline sign -> chain::decode -> author_id -> from_body -> compute_state
/// round-trip verifying real Ed25519 signatures, event kinds, and seq/backlink
/// chaining.
#[test]
fn sign_genesis_and_sign_claim_chain_decode_round_trip_verified_authors() {
    let k1 = key(11);
    let k2 = key(12);
    let p1 = player_id(&k1);
    let p2 = player_id(&k2);
    let agreement = make_agreement(p1, p2);
    let ag_hash = agreement.agreement_hash().unwrap();

    let g1 = sign_genesis(&k1, 0, None, &agreement, Vec::new()).unwrap();
    let g2 = sign_genesis(&k2, 0, None, &agreement, Vec::new()).unwrap();

    let dec_g1 = chain::decode(&g1.bytes).unwrap();
    let dec_g2 = chain::decode(&g2.bytes).unwrap();
    assert_eq!(dec_g1.header.extensions.kind, GENESIS_KIND);
    assert_eq!(dec_g2.header.extensions.kind, GENESIS_KIND);
    assert_eq!(author_id(&dec_g1), p1);
    assert_eq!(author_id(&dec_g2), p2);

    let claim1 = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1),
        final_state_hash: Hash::digest(b"final-board-1"),
        frontiers: vec![dec_g1.id, dec_g2.id],
    };
    let claim2 = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1),
        final_state_hash: Hash::digest(b"final-board-1"),
        frontiers: vec![dec_g2.id, dec_g1.id],
    };

    let c1 = sign_claim(
        &k1,
        1,
        Some(dec_g1.id),
        &agreement,
        &claim1,
        vec![dec_g2.id],
    )
    .unwrap();
    let c2 = sign_claim(
        &k2,
        1,
        Some(dec_g2.id),
        &agreement,
        &claim2,
        vec![dec_g1.id],
    )
    .unwrap();

    let dec_c1 = chain::decode(&c1.bytes).unwrap();
    let dec_c2 = chain::decode(&c2.bytes).unwrap();
    assert_eq!(dec_c1.header.extensions.kind, CLAIM_KIND);
    assert_eq!(dec_c2.header.extensions.kind, CLAIM_KIND);
    assert_eq!(author_id(&dec_c1), p1);
    assert_eq!(author_id(&dec_c2), p2);

    let body_g1 = GenesisAgreement::from_body(&agreement.body().unwrap()).unwrap();
    let body_g2 = GenesisAgreement::from_body(&agreement.body().unwrap()).unwrap();
    let body_c1 = ResultClaim::from_body(&claim1.body().unwrap()).unwrap();
    let body_c2 = ResultClaim::from_body(&claim2.body().unwrap()).unwrap();

    let state = compute_state(
        &agreement,
        &[(author_id(&dec_g1), body_g1), (author_id(&dec_g2), body_g2)],
        &[(author_id(&dec_c1), body_c1), (author_id(&dec_c2), body_c2)],
    );
    assert_eq!(state, MatchState::Agreed);
}

/// Offline replay can deliver genesis and claim events in any permutation or
/// with duplicate re-deliveries; `compute_state` must be strictly order- and
/// duplicate-independent.
#[test]
fn compute_state_is_order_independent_under_offline_replay_permutations() {
    let p1 = player_id(&key(21));
    let p2 = player_id(&key(22));
    let agreement = make_agreement(p1, p2);
    let ag_hash = agreement.agreement_hash().unwrap();

    let draw_a = ResultClaim {
        agreement: ag_hash,
        outcome: String::from("draw"),
        final_state_hash: Hash::digest(b"board-draw"),
        frontiers: vec![Hash::digest(b"f1")],
    };
    let draw_b = ResultClaim {
        agreement: ag_hash,
        outcome: String::from("draw"),
        final_state_hash: Hash::digest(b"board-draw"),
        frontiers: vec![Hash::digest(b"f2")],
    };

    let g_fwd = [(p1, agreement.clone()), (p2, agreement.clone())];
    let g_rev = [(p2, agreement.clone()), (p1, agreement.clone())];
    let g_dup = [
        (p2, agreement.clone()),
        (p1, agreement.clone()),
        (p2, agreement.clone()),
    ];

    let c_fwd = [(p1, draw_a.clone()), (p2, draw_b.clone())];
    let c_rev = [(p2, draw_b.clone()), (p1, draw_a.clone())];
    let c_dup = [
        (p1, draw_a.clone()),
        (p1, draw_a),
        (p2, draw_b.clone()),
        (p2, draw_b),
    ];

    for g in [&g_fwd[..], &g_rev[..], &g_dup[..]] {
        for c in [&c_fwd[..], &c_rev[..], &c_dup[..]] {
            assert_eq!(compute_state(&agreement, g, c), MatchState::Agreed);
        }
    }
}

/// Even if both players initially concur, a later (or earlier) equivocating
/// claim from either player with a different `final_state_hash` or `outcome`
/// must force `MatchState::Disputed` regardless of replay arrival order.
#[test]
fn single_player_equivocation_beats_otherwise_concurring_pair_in_any_order() {
    let p1 = player_id(&key(31));
    let p2 = player_id(&key(32));
    let agreement = make_agreement(p1, p2);
    let ag_hash = agreement.agreement_hash().unwrap();
    let genesis = [(p1, agreement.clone()), (p2, agreement.clone())];

    let honest = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1),
        final_state_hash: Hash::digest(b"state-a"),
        frontiers: Vec::new(),
    };
    let fork_state = ResultClaim {
        agreement: ag_hash,
        outcome: hex_id(&p1),
        final_state_hash: Hash::digest(b"state-b"),
        frontiers: Vec::new(),
    };

    let orderings = [
        vec![
            (p1, honest.clone()),
            (p2, honest.clone()),
            (p1, fork_state.clone()),
        ],
        vec![
            (p1, fork_state.clone()),
            (p1, honest.clone()),
            (p2, honest.clone()),
        ],
        vec![(p2, honest.clone()), (p1, fork_state), (p1, honest)],
    ];
    for claims in &orderings {
        assert_eq!(
            compute_state(&agreement, &genesis, claims),
            MatchState::Disputed
        );
    }
}

/// If one player signs an agreement with a differing `objection_window_secs`,
/// `witness`, or `logic_hash`, mutual genesis is incomplete and `compute_state`
/// must remain `Proposed` even when both players submit concurring claims.
#[test]
fn missing_one_genesis_or_mismatched_agreement_field_stays_proposed() {
    let p1 = player_id(&key(41));
    let p2 = player_id(&key(42));
    let agreement = make_agreement(p1, p2);
    let ag_hash = agreement.agreement_hash().unwrap();

    let claim = ResultClaim {
        agreement: ag_hash,
        outcome: String::from("draw"),
        final_state_hash: Hash::digest(b"state-draw"),
        frontiers: Vec::new(),
    };
    let claims = [(p1, claim.clone()), (p2, claim)];

    // Only p1 signed genesis.
    assert_eq!(
        compute_state(&agreement, &[(p1, agreement.clone())], &claims),
        MatchState::Proposed
    );

    // p2 signed a modified objection_window_secs.
    let mut diff_window = agreement.clone();
    diff_window.objection_window_secs = 121;
    assert_eq!(
        compute_state(
            &agreement,
            &[(p1, agreement.clone()), (p2, diff_window)],
            &claims
        ),
        MatchState::Proposed
    );

    // p2 signed a different witness.
    let mut diff_witness = agreement.clone();
    diff_witness.witness = Some(player_id(&key(43)));
    assert_eq!(
        compute_state(
            &agreement,
            &[(p1, agreement.clone()), (p2, diff_witness)],
            &claims
        ),
        MatchState::Proposed
    );
}

/// Uppercase hex, wrong-length hex, and uppercase `"DRAW"` must be rejected by
/// `sign_claim` with `SignError::InvalidOutcome` and ignored by `compute_state`.
#[test]
fn uppercase_or_malformed_hex_outcome_rejected_at_sign_and_ignored_by_compute_state() {
    let k1 = key(51);
    let k2 = key(52);
    let p1 = player_id(&k1);
    let p2 = player_id(&k2);
    let agreement = make_agreement(p1, p2);
    let ag_hash = agreement.agreement_hash().unwrap();
    let genesis = [(p1, agreement.clone()), (p2, agreement.clone())];

    let bad_outcomes = [
        hex_id(&p1).to_ascii_uppercase(),
        hex_id(&p1)[..63].to_owned(),
        format!("{}0", hex_id(&p1)),
        String::from("DRAW"),
        String::new(),
    ];

    for bad in bad_outcomes {
        let claim = ResultClaim {
            agreement: ag_hash,
            outcome: bad,
            final_state_hash: Hash::digest(b"state-bad"),
            frontiers: Vec::new(),
        };
        let err = sign_claim(&k1, 0, None, &agreement, &claim, Vec::new())
            .expect_err("malformed outcome must fail sign_claim");
        assert!(matches!(err, SignError::InvalidOutcome));
        assert_eq!(
            compute_state(&agreement, &genesis, &[(p1, claim.clone()), (p2, claim)]),
            MatchState::Proposed
        );
    }
}

/// Reordered JSON object keys decode cleanly via `GenesisAgreement::from_body`
/// to an equal struct with the same canonical `agreement_hash()`, whereas hashing
/// the raw non-canonical wire bytes directly yields a distinct digest.
#[test]
fn reordered_json_keys_decode_to_equal_agreement_and_canonical_agreement_hash() {
    let p1 = player_id(&key(61));
    let p2 = player_id(&key(62));
    let agreement = make_agreement(p1, p2);
    let canonical_bytes = agreement.body().unwrap();
    let canonical_hash = agreement.agreement_hash().unwrap();

    // Reorder JSON fields (objection_window_secs first) without duplicate keys.
    let val: serde_json::Value = serde_json::from_slice(&canonical_bytes).unwrap();
    let reordered_str = format!(
        r#"{{"objection_window_secs":{},"witness":{},"players":{},"logic_hash":{},"game_id":{}}}"#,
        val["objection_window_secs"],
        val["witness"],
        val["players"],
        val["logic_hash"],
        val["game_id"],
    );
    let reordered_bytes = reordered_str.as_bytes();
    assert_ne!(reordered_bytes, canonical_bytes.as_slice());
    assert_ne!(Hash::digest(reordered_bytes), canonical_hash);

    let decoded = GenesisAgreement::from_body(reordered_bytes).unwrap();
    assert_eq!(decoded, agreement);
    assert_eq!(decoded.agreement_hash().unwrap(), canonical_hash);
}

/// Pins the current gap in `sign_claim`: unlike `sign_genesis` (which refuses
/// `DuplicateSeat`), `sign_claim` does not reject a duplicate-seat agreement
/// even though `compute_state` can never count claims for it (`Proposed`).
#[test]
fn sign_claim_currently_permits_duplicate_seat_agreement_pinning_gap() {
    let k1 = key(71);
    let p1 = player_id(&k1);
    let dup = make_agreement(p1, p1);
    let ag_hash = dup.agreement_hash().unwrap();

    let gen_err = sign_genesis(&k1, 0, None, &dup, Vec::new())
        .expect_err("sign_genesis must refuse duplicate-seat agreement");
    assert!(matches!(gen_err, SignError::DuplicateSeat));

    let claim = ResultClaim {
        agreement: ag_hash,
        outcome: String::from("draw"),
        final_state_hash: Hash::digest(b"dup-seat-state"),
        frontiers: Vec::new(),
    };
    // Current behavior: sign_claim signs the dead-on-arrival claim.
    assert!(sign_claim(&k1, 0, None, &dup, &claim, Vec::new()).is_ok());
    // Viewer still refuses to advance beyond Proposed.
    assert_eq!(
        compute_state(&dup, &[(p1, dup.clone())], &[(p1, claim)]),
        MatchState::Proposed
    );
}

/// Pins the current gap in `compute_state`: unlike claim equivocation (which
/// forces `Disputed`), a player signing a second conflicting `GenesisAgreement`
/// alongside the selected agreement does not prevent `MatchState::Agreed`.
#[test]
fn compute_state_ignores_conflicting_genesis_from_same_player_pinning_gap() {
    let p1 = player_id(&key(81));
    let p2 = player_id(&key(82));
    let agreement = make_agreement(p1, p2);
    let ag_hash = agreement.agreement_hash().unwrap();

    let mut conflicting_genesis = agreement.clone();
    conflicting_genesis.objection_window_secs = 999;

    let claim = ResultClaim {
        agreement: ag_hash,
        outcome: String::from("draw"),
        final_state_hash: Hash::digest(b"state-gen-equiv"),
        frontiers: Vec::new(),
    };
    let genesis = [
        (p1, agreement.clone()),
        (p1, conflicting_genesis),
        (p2, agreement.clone()),
    ];
    let claims = [(p1, claim.clone()), (p2, claim)];

    assert_eq!(
        compute_state(&agreement, &genesis, &claims),
        MatchState::Agreed
    );
}
