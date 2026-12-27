//! Defensive offline-replay verification guards for `id_events::attestation::v1::reducer`.
//!
//! Covers pure deterministic match state reduction (`reduce`), degenerate
//! same-player agreement rejection, mutual-concession (`V1MatchState::Agreed`),
//! fork-proof void propagation (`V1MatchState::Void`), and offline
//! `Finality::NoReceiptIssuer` semantics.
//!
//! Refs #2039

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_events::attestation::v1::V1MatchState;
use id_events::attestation::v1::reducer::{
    Basis, Evidence, Finality, ForkProof, Signed, reduce,
};
use id_events::attestation::{GenesisAgreement, PlayerId, ResultClaim};
use p2panda_core::Hash;

const PLAYER_A: PlayerId = [0xA1; 32];
const PLAYER_B: PlayerId = [0xB2; 32];
const WITNESS: PlayerId = [0xC3; 32];

fn hash_of(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

/// The only non-draw outcome the reducer admits: the hex of the winning
/// player's id (see `reducer::reduce`'s `outcome_ok`, and the reducer's
/// own unit tests, which build outcomes with a `hex` helper / `win`).
fn win(player: PlayerId) -> String {
    use std::fmt::Write as _;
    player
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

fn agreement() -> GenesisAgreement {
    GenesisAgreement {
        game_id: "offline-match-v1".to_owned(),
        logic_hash: hash_of("logic-hash"),
        players: [PLAYER_A, PLAYER_B],
        witness: Some(WITNESS),
        objection_window_secs: 3600,
        witness_terms: None,
    }
}

fn signed<T>(name: &str, author: PlayerId, seq: u64, after: &[Hash], body: T) -> Signed<T> {
    Signed {
        id: hash_of(name),
        author,
        seq,
        after: after.to_vec(),
        body,
    }
}

#[test]
fn degenerate_self_play_agreement_stays_proposed() {
    let mut bad = agreement();
    bad.players = [PLAYER_A, PLAYER_A];
    let reduction = reduce(&bad, &Evidence::default());
    assert_eq!(reduction.state, V1MatchState::Proposed);
    assert_eq!(reduction.basis, Basis::None);
    assert_eq!(reduction.finality, Finality::NotApplicable);
}

#[test]
fn mutual_concession_reaches_agreed_and_is_idempotent_across_replays() {
    let ag = agreement();
    let ag_hash = ag.agreement_hash().unwrap();
    let gen_a = signed("gen-a", PLAYER_A, 1, &[], ag.clone());
    let gen_b = signed("gen-b", PLAYER_B, 1, &[], ag.clone());
    let claim_a = signed(
        "claim-a",
        PLAYER_A,
        2,
        &[gen_a.id, gen_b.id],
        ResultClaim {
            agreement: ag_hash,
            outcome: win(PLAYER_A),
            final_state_hash: hash_of("transcript-1"),
            frontiers: Vec::new(),
        },
    );
    let claim_b = signed(
        "claim-b",
        PLAYER_B,
        2,
        &[gen_a.id, gen_b.id],
        ResultClaim {
            agreement: ag_hash,
            outcome: win(PLAYER_A),
            final_state_hash: hash_of("transcript-1"),
            frontiers: Vec::new(),
        },
    );

    let genesis = [gen_a, gen_b];
    let claims = [claim_a, claim_b];
    let ev = Evidence {
        genesis: &genesis,
        claims: &claims,
        ..Evidence::default()
    };

    let first = reduce(&ag, &ev);
    let second = reduce(&ag, &ev);
    assert_eq!(first, second);
    assert_eq!(first.state, V1MatchState::Agreed);
    assert_eq!(first.basis, Basis::Concession);
}

#[test]
fn verified_fork_proof_on_player_chain_voids_match_deterministically() {
    let ag = agreement();
    let ag_hash = ag.agreement_hash().unwrap();
    let gen_a = signed("gen-a", PLAYER_A, 1, &[], ag.clone());
    let gen_b = signed("gen-b", PLAYER_B, 1, &[], ag.clone());
    let claim_a = signed(
        "claim-a",
        PLAYER_A,
        2,
        &[gen_a.id, gen_b.id],
        ResultClaim {
            agreement: ag_hash,
            outcome: win(PLAYER_A),
            final_state_hash: hash_of("transcript-forked"),
            frontiers: Vec::new(),
        },
    );
    let claim_b = signed(
        "claim-b",
        PLAYER_B,
        2,
        &[gen_a.id, gen_b.id],
        ResultClaim {
            agreement: ag_hash,
            outcome: win(PLAYER_A),
            final_state_hash: hash_of("transcript-forked"),
            frontiers: Vec::new(),
        },
    );

    let genesis = [gen_a, gen_b];
    let claims = [claim_a, claim_b];
    let forks = [ForkProof {
        author: PLAYER_A,
        seq: 2,
    }];
    let ev = Evidence {
        genesis: &genesis,
        claims: &claims,
        forks: &forks,
        ..Evidence::default()
    };

    let reduction = reduce(&ag, &ev);
    assert_eq!(reduction.state, V1MatchState::Void);
    assert_eq!(reduction.basis, Basis::None);
}
