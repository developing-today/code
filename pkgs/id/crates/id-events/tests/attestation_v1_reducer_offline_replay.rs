//! Offline-replay verification tests for `id_events::attestation::v1::reducer`.
//!
//! Covers deterministic replay and permutation invariance, admission fail-closed
//! guards, witness-shopping and mislabeled evidence rejection, pinned fallback
//! delay and primary supersession, transitive cross-author fork voiding, and
//! receipt-backed closure finality vs. timely, late, and unlodged objections.

use std::error::Error;

use id_events::attestation::v1::receipt::{Closure, Receipt, ReceiptEvent, WitnessTerms};
use id_events::attestation::v1::reducer::{
    Basis, EventPosition, Evidence, Finality, ForkProof, Signed, reduce,
};
use id_events::attestation::v1::{
    Objection, V1MatchState, VERSION, WitnessDecision, WitnessEvidence,
};
use id_events::attestation::{GenesisAgreement, PlayerId, ResultClaim};
use p2panda_core::Hash;

const PLAYER_A: PlayerId = [0x11; 32];
const PLAYER_B: PlayerId = [0x22; 32];
const WITNESS: PlayerId = [0x33; 32];
const OUTSIDER: PlayerId = [0x44; 32];
const FALLBACK: PlayerId = [0x55; 32];
const ISSUER: PlayerId = [0x66; 32];

fn digest(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

fn hex_id(id: &PlayerId) -> String {
    let mut out = String::with_capacity(64);
    for byte in id {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn mk_signed<T>(label: &str, author: PlayerId, seq: u64, after: &[&str], body: T) -> Signed<T> {
    Signed {
        id: digest(label),
        author,
        seq,
        after: after.iter().map(|s| digest(s)).collect(),
        body,
    }
}

fn base_agreement(with_terms: bool) -> GenesisAgreement {
    GenesisAgreement {
        game_id: "offline-replay-match".to_owned(),
        logic_hash: digest("logic-v1"),
        players: [PLAYER_A, PLAYER_B],
        witness: Some(WITNESS),
        objection_window_secs: 3600,
        witness_terms: if with_terms {
            Some(WitnessTerms {
                fallback: Some(FALLBACK),
                fallback_delay_secs: 600,
                receipt_issuer: Some(ISSUER),
                objection_cap_secs: 7200,
            })
        } else {
            None
        },
    }
}

fn base_positions() -> Vec<EventPosition> {
    let mut pos = Vec::new();
    for (tag, author) in [("a", PLAYER_A), ("b", PLAYER_B)] {
        for seq in 1..=5 {
            pos.push(EventPosition {
                id: digest(&format!("move-{tag}-{seq}")),
                author,
                seq,
            });
        }
    }
    pos
}

fn mk_claim(
    label: &str,
    agreement_hash: Hash,
    author: PlayerId,
    outcome: &str,
    state_label: &str,
) -> Signed<ResultClaim> {
    let after = if author == PLAYER_A {
        ["move-a-5"]
    } else {
        ["move-b-5"]
    };
    mk_signed(
        label,
        author,
        6,
        &after,
        ResultClaim {
            agreement: agreement_hash,
            outcome: outcome.to_owned(),
            final_state_hash: digest(state_label),
            frontiers: vec![digest("move-a-5"), digest("move-b-5")],
        },
    )
}

fn mk_complete_decision(
    label: &str,
    agreement: &GenesisAgreement,
    agreement_hash: Hash,
    author: PlayerId,
    seq: u64,
    outcome: &str,
    claim_a: &str,
    claim_b: &str,
) -> Signed<WitnessDecision> {
    mk_signed(
        label,
        author,
        seq,
        &[],
        WitnessDecision {
            version: VERSION,
            agreement: agreement_hash,
            logic_hash: agreement.logic_hash,
            outcome: outcome.to_owned(),
            evidence: WitnessEvidence::Complete {
                claim_a: digest(claim_a),
                claim_b: digest(claim_b),
                log_hash_a: digest("log-a"),
                log_hash_b: digest("log-b"),
            },
        },
    )
}

fn mk_receipt(
    label: &str,
    agreement_hash: Hash,
    seq: u64,
    subject: &str,
    event: ReceiptEvent,
    at_secs: u64,
) -> Signed<Receipt> {
    mk_signed(
        label,
        ISSUER,
        seq,
        &[],
        Receipt {
            version: VERSION,
            agreement: agreement_hash,
            subject: digest(subject),
            event,
            at_secs,
        },
    )
}

#[test]
fn duplicate_seat_and_invalid_terms_fail_closed_to_proposed() -> Result<(), Box<dyn Error>> {
    let mut dup = base_agreement(false);
    dup.players = [PLAYER_A, PLAYER_A];
    let genesis = vec![mk_signed("g-a", PLAYER_A, 0, &[], dup.clone())];
    let ev = Evidence {
        genesis: &genesis,
        claims: &[],
        decisions: &[],
        objections: &[],
        audits: &[],
        receipts: &[],
        closures: &[],
        positions: &[],
        forks: &[],
    };
    let out = reduce(&dup, &ev);
    assert_eq!(out.state, V1MatchState::Proposed);
    assert_eq!(out.basis, Basis::None);

    // Invalid WitnessTerms: fallback equal to primary witness must fail closed.
    let mut bad_terms = base_agreement(true);
    if let Some(terms) = bad_terms.witness_terms.as_mut() {
        terms.fallback = Some(WITNESS);
    }
    let g_bad = vec![
        mk_signed("g-a", PLAYER_A, 0, &[], bad_terms.clone()),
        mk_signed("g-b", PLAYER_B, 0, &[], bad_terms.clone()),
    ];
    let ev_bad = Evidence {
        genesis: &g_bad,
        claims: &[],
        decisions: &[],
        objections: &[],
        audits: &[],
        receipts: &[],
        closures: &[],
        positions: &[],
        forks: &[],
    };
    let out_bad = reduce(&bad_terms, &ev_bad);
    assert_eq!(out_bad.state, V1MatchState::Proposed);
    assert_eq!(out_bad.basis, Basis::None);
    Ok(())
}

#[test]
fn witness_shopping_and_mislabeled_complete_evidence_are_ignored() -> Result<(), Box<dyn Error>> {
    let agreement = base_agreement(false);
    let ag_hash = agreement.agreement_hash()?;
    let winner_a = hex_id(&PLAYER_A);

    let genesis = vec![
        mk_signed("g-a", PLAYER_A, 0, &[], agreement.clone()),
        mk_signed("g-b", PLAYER_B, 0, &[], agreement.clone()),
    ];
    let claims = vec![mk_claim("claim-a", ag_hash, PLAYER_A, &winner_a, "state-1")];
    let positions = base_positions();

    // 1. Unauthorized witness (witness-shopping).
    let rogue_decision = mk_complete_decision(
        "dec-rogue",
        &agreement,
        ag_hash,
        OUTSIDER,
        0,
        &winner_a,
        "claim-a",
        "claim-b",
    );
    // 2. Mislabeled Complete evidence naming the same claim twice.
    let dup_claim_decision = mk_complete_decision(
        "dec-dup",
        &agreement,
        ag_hash,
        WITNESS,
        0,
        &winner_a,
        "claim-a",
        "claim-a",
    );
    let decisions = vec![rogue_decision, dup_claim_decision];

    let out = reduce(
        &agreement,
        &Evidence {
            genesis: &genesis,
            claims: &claims,
            decisions: &decisions,
            objections: &[],
            audits: &[],
            receipts: &[],
            closures: &[],
            positions: &positions,
            forks: &[],
        },
    );
    assert_eq!(out.state, V1MatchState::Proposed);
    assert_eq!(out.basis, Basis::None);
    assert!(out.ignored.contains(&digest("dec-rogue")));
    assert!(out.ignored.contains(&digest("dec-dup")));
    Ok(())
}

#[test]
fn fallback_delay_supersession_and_permutation_invariance() -> Result<(), Box<dyn Error>> {
    let agreement = base_agreement(true);
    let ag_hash = agreement.agreement_hash()?;
    let winner_a = hex_id(&PLAYER_A);

    let genesis = vec![
        mk_signed("g-a", PLAYER_A, 0, &[], agreement.clone()),
        mk_signed("g-b", PLAYER_B, 0, &[], agreement.clone()),
    ];
    let claims = vec![
        mk_claim("claim-a", ag_hash, PLAYER_A, &winner_a, "state-a"),
        mk_claim("claim-b", ag_hash, PLAYER_B, "draw", "state-b"),
    ];
    let positions = base_positions();

    // Premature fallback arrives at t=1500 (< 1000 + 600); effective fallback at t=1600.
    // Primary arrives at t=1600 (<= takeover 1600), so primary outranks fallback.
    let dec_early_fb = mk_complete_decision(
        "dec-fb-early",
        &agreement,
        ag_hash,
        FALLBACK,
        0,
        &winner_a,
        "claim-a",
        "claim-b",
    );
    let dec_timely_fb = mk_complete_decision(
        "dec-fb-timely",
        &agreement,
        ag_hash,
        FALLBACK,
        1,
        &winner_a,
        "claim-a",
        "claim-b",
    );
    let dec_primary = mk_complete_decision(
        "dec-primary",
        &agreement,
        ag_hash,
        WITNESS,
        0,
        &winner_a,
        "claim-a",
        "claim-b",
    );

    let receipts = vec![
        mk_receipt(
            "r-claim-a",
            ag_hash,
            0,
            "claim-a",
            ReceiptEvent::Received { from: PLAYER_A },
            1000,
        ),
        mk_receipt(
            "r-fb-early",
            ag_hash,
            1,
            "dec-fb-early",
            ReceiptEvent::Received { from: FALLBACK },
            1500,
        ),
        mk_receipt(
            "r-fb-timely",
            ag_hash,
            2,
            "dec-fb-timely",
            ReceiptEvent::Received { from: FALLBACK },
            1600,
        ),
        mk_receipt(
            "r-primary",
            ag_hash,
            3,
            "dec-primary",
            ReceiptEvent::Received { from: WITNESS },
            1600,
        ),
    ];

    let decisions_fwd = vec![
        dec_early_fb.clone(),
        dec_timely_fb.clone(),
        dec_primary.clone(),
    ];
    let out_fwd = reduce(
        &agreement,
        &Evidence {
            genesis: &genesis,
            claims: &claims,
            decisions: &decisions_fwd,
            objections: &[],
            audits: &[],
            receipts: &receipts,
            closures: &[],
            positions: &positions,
            forks: &[],
        },
    );

    // Permuted input ordering must produce identical state, premature, and superseded sets.
    let mut claims_rev = claims.clone();
    claims_rev.reverse();
    let decisions_rev = vec![dec_primary, dec_timely_fb, dec_early_fb];
    let mut receipts_rev = receipts.clone();
    receipts_rev.reverse();
    let out_rev = reduce(
        &agreement,
        &Evidence {
            genesis: &genesis,
            claims: &claims_rev,
            decisions: &decisions_rev,
            objections: &[],
            audits: &[],
            receipts: &receipts_rev,
            closures: &[],
            positions: &positions,
            forks: &[],
        },
    );

    // Claims disagree with each other (PLAYER_A vs draw), so state is Disputed,
    // while premature/superseded classification is preserved identically under replay.
    assert_eq!(out_fwd.state, V1MatchState::Disputed);
    assert_eq!(out_rev.state, out_fwd.state);
    assert!(out_fwd.premature.contains(&digest("dec-fb-early")));
    assert!(out_rev.premature.contains(&digest("dec-fb-early")));
    assert!(out_fwd.superseded.contains(&digest("dec-fb-timely")));
    assert!(out_rev.superseded.contains(&digest("dec-fb-timely")));
    Ok(())
}

#[test]
fn transitive_fork_voiding_propagates_across_authors_and_issuer_fork_blocks_finality()
-> Result<(), Box<dyn Error>> {
    let agreement = base_agreement(true);
    let ag_hash = agreement.agreement_hash()?;
    let winner_a = hex_id(&PLAYER_A);

    let genesis = vec![
        mk_signed("g-a", PLAYER_A, 0, &[], agreement.clone()),
        mk_signed("g-b", PLAYER_B, 0, &[], agreement.clone()),
    ];
    let claims = vec![
        mk_claim("claim-a", ag_hash, PLAYER_A, &winner_a, "state-1"),
        mk_claim("claim-b", ag_hash, PLAYER_B, &winner_a, "state-1"),
    ];
    let decisions = vec![mk_complete_decision(
        "dec-w",
        &agreement,
        ag_hash,
        WITNESS,
        0,
        &winner_a,
        "claim-a",
        "claim-b",
    )];
    let positions = base_positions();

    // Case 1: Fork on PLAYER_A at seq 3 transitively voids claim-a, claim-b (via move-a-5),
    // and witness decision dec-w -> V1MatchState::Void.
    let player_forks = vec![ForkProof {
        author: PLAYER_A,
        seq: 3,
    }];
    let voided = reduce(
        &agreement,
        &Evidence {
            genesis: &genesis,
            claims: &claims,
            decisions: &decisions,
            objections: &[],
            audits: &[],
            receipts: &[],
            closures: &[],
            positions: &positions,
            forks: &player_forks,
        },
    );
    assert_eq!(voided.state, V1MatchState::Void);
    assert!(voided.void.contains(&digest("claim-a")));
    assert!(voided.void.contains(&digest("dec-w")));

    // Case 2: Fork on receipt ISSUER at seq 0 voids receipts and closure without voiding
    // the match objects themselves, blocking Finality::Proven.
    let receipts = vec![
        mk_receipt(
            "r-dec",
            ag_hash,
            0,
            "dec-w",
            ReceiptEvent::Received { from: WITNESS },
            2000,
        ),
        mk_receipt(
            "r-srv-a",
            ag_hash,
            1,
            "dec-w",
            ReceiptEvent::Served { to: PLAYER_A },
            2100,
        ),
        mk_receipt(
            "r-srv-b",
            ag_hash,
            2,
            "dec-w",
            ReceiptEvent::Served { to: PLAYER_B },
            2200,
        ),
    ];
    let closures = vec![mk_signed(
        "closure-1",
        ISSUER,
        3,
        &[],
        Closure {
            version: VERSION,
            agreement: ag_hash,
            decision: digest("dec-w"),
            closed_at_secs: 10_000,
        },
    )];
    let issuer_forks = vec![ForkProof {
        author: ISSUER,
        seq: 0,
    }];
    let unfinal = reduce(
        &agreement,
        &Evidence {
            genesis: &genesis,
            claims: &[],
            decisions: &decisions,
            objections: &[],
            audits: &[],
            receipts: &receipts,
            closures: &closures,
            positions: &positions,
            forks: &issuer_forks,
        },
    );
    assert_ne!(unfinal.state, V1MatchState::Final);
    assert_eq!(unfinal.finality, Finality::Unproven);
    assert!(!unfinal.finality_proven);
    assert!(unfinal.void_receipts.contains(&digest("r-dec")));
    Ok(())
}

#[test]
fn proven_closure_filters_late_and_unlodged_objections_while_offline_stays_witnessed()
-> Result<(), Box<dyn Error>> {
    let agreement = base_agreement(true);
    let ag_hash = agreement.agreement_hash()?;
    let winner_a = hex_id(&PLAYER_A);

    let genesis = vec![
        mk_signed("g-a", PLAYER_A, 0, &[], agreement.clone()),
        mk_signed("g-b", PLAYER_B, 0, &[], agreement.clone()),
    ];
    let claims = vec![
        mk_claim("claim-a", ag_hash, PLAYER_A, &winner_a, "state-1"),
        mk_claim("claim-b", ag_hash, PLAYER_B, &winner_a, "state-1"),
    ];
    let decisions = vec![mk_complete_decision(
        "dec-w",
        &agreement,
        ag_hash,
        WITNESS,
        0,
        &winner_a,
        "claim-a",
        "claim-b",
    )];
    let positions = base_positions();

    // Decision received at t0=2000; served to A at 2100 (deadline 5700), B at 2200 (deadline 5800).
    // Closure at 6000 proves finality.
    let receipts = vec![
        mk_receipt(
            "r-dec",
            ag_hash,
            0,
            "dec-w",
            ReceiptEvent::Received { from: WITNESS },
            2000,
        ),
        mk_receipt(
            "r-srv-a",
            ag_hash,
            1,
            "dec-w",
            ReceiptEvent::Served { to: PLAYER_A },
            2100,
        ),
        mk_receipt(
            "r-srv-b",
            ag_hash,
            2,
            "dec-w",
            ReceiptEvent::Served { to: PLAYER_B },
            2200,
        ),
        mk_receipt(
            "r-obj-late",
            ag_hash,
            4,
            "obj-late",
            ReceiptEvent::Received { from: PLAYER_B },
            5801,
        ),
    ];
    let closures = vec![mk_signed(
        "closure-1",
        ISSUER,
        3,
        &[],
        Closure {
            version: VERSION,
            agreement: ag_hash,
            decision: digest("dec-w"),
            closed_at_secs: 6000,
        },
    )];
    let objections = vec![
        mk_signed(
            "obj-late",
            PLAYER_B,
            7,
            &[],
            Objection {
                version: VERSION,
                target: digest("dec-w"),
                grounds: "late objection".to_owned(),
                author_frontier: Vec::new(),
            },
        ),
        mk_signed(
            "obj-unlodged",
            PLAYER_A,
            7,
            &[],
            Objection {
                version: VERSION,
                target: digest("dec-w"),
                grounds: "never received by issuer".to_owned(),
                author_frontier: Vec::new(),
            },
        ),
    ];

    // With only claims absent (witnessed-unopposed path) + proven closure:
    // late and unlodged objections are reported but do not dispute finality.
    let final_out = reduce(
        &agreement,
        &Evidence {
            genesis: &genesis,
            claims: &[],
            decisions: &decisions,
            objections: &objections,
            audits: &[],
            receipts: &receipts,
            closures: &closures,
            positions: &positions,
            forks: &[],
        },
    );
    assert_eq!(final_out.state, V1MatchState::Final);
    assert!(final_out.finality_proven);
    assert_eq!(
        final_out.finality,
        Finality::Proven {
            closure: digest("closure-1")
        }
    );
    assert!(final_out.late_objections.contains(&digest("obj-late")));
    assert!(
        final_out
            .unlodged_objections
            .contains(&digest("obj-unlodged"))
    );

    // Offline match without a receipt issuer stays Witnessed with Finality::NoReceiptIssuer.
    let offline_agreement = base_agreement(false);
    let offline_hash = offline_agreement.agreement_hash()?;
    let offline_genesis = vec![
        mk_signed("g-a", PLAYER_A, 0, &[], offline_agreement.clone()),
        mk_signed("g-b", PLAYER_B, 0, &[], offline_agreement.clone()),
    ];
    let offline_decisions = vec![mk_complete_decision(
        "dec-off",
        &offline_agreement,
        offline_hash,
        WITNESS,
        0,
        &winner_a,
        "claim-a",
        "claim-b",
    )];
    let offline_out = reduce(
        &offline_agreement,
        &Evidence {
            genesis: &offline_genesis,
            claims: &[],
            decisions: &offline_decisions,
            objections: &[],
            audits: &[],
            receipts: &[],
            closures: &[],
            positions: &positions,
            forks: &[],
        },
    );
    assert_eq!(offline_out.state, V1MatchState::Witnessed);
    assert_eq!(offline_out.finality, Finality::NoReceiptIssuer);
    assert!(!offline_out.finality_proven);
    Ok(())
}
