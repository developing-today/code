//! Offline-replay verification tests for `id_events::attestation::v1::tracking`.
//!
//! Covers permutation/duplication invariance of `EvidenceSet::ingest`,
//! monotonic lower-bound merging of `ForkProof` records, set-normalized
//! `ViewConfig::hash`, `count_witness_partial` policy gating, and
//! deterministic first-write behavior on duplicate `EventPosition` IDs.

use id_events::attestation::v1::audit::{AuditReport, AuditScope, AuditVerdict, AuditorRole};
use id_events::attestation::v1::reducer::{EventPosition, Evidence, ForkProof, Signed};
use id_events::attestation::v1::registry::{AuditPolicy, CountingBasis};
use id_events::attestation::v1::tracking::{Count, EvidenceSet, NotCounted, ViewConfig, rebuild};
use id_events::attestation::v1::{
    CountingPolicy, Objection, V1MatchState, VERSION, WitnessDecision, WitnessEvidence,
};
use id_events::attestation::{GenesisAgreement, PlayerId, ResultClaim};
use p2panda_core::Hash;

const PLAYER_A: PlayerId = [0x11; 32];
const PLAYER_B: PlayerId = [0x22; 32];
const PLAYER_C: PlayerId = [0x44; 32];
const WITNESS: PlayerId = [0x33; 32];
const AUDITOR: PlayerId = [0x77; 32];
const RUNTIME: &str = "x86_64-linux";

fn digest(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

fn hex_player(player: PlayerId) -> String {
    let mut out = String::with_capacity(64);
    for byte in player {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn make_agreement(game_id: &str) -> GenesisAgreement {
    GenesisAgreement {
        game_id: game_id.to_owned(),
        logic_hash: digest("logic-v1"),
        players: [PLAYER_A, PLAYER_B],
        witness: Some(WITNESS),
        objection_window_secs: 3600,
        witness_terms: None,
    }
}

fn make_signed<T>(label: &str, author: PlayerId, seq: u64, body: T) -> Signed<T> {
    Signed {
        id: digest(label),
        author,
        seq,
        after: Vec::new(),
        body,
    }
}

#[derive(Default, Clone)]
struct ReplayBatch {
    genesis: Vec<Signed<GenesisAgreement>>,
    claims: Vec<Signed<ResultClaim>>,
    decisions: Vec<Signed<WitnessDecision>>,
    objections: Vec<Signed<Objection>>,
    audits: Vec<Signed<AuditReport>>,
    positions: Vec<EventPosition>,
    forks: Vec<ForkProof>,
}

impl ReplayBatch {
    fn as_evidence(&self) -> Evidence<'_> {
        Evidence {
            genesis: &self.genesis,
            claims: &self.claims,
            decisions: &self.decisions,
            objections: &self.objections,
            audits: &self.audits,
            positions: &self.positions,
            forks: &self.forks,
            ..Evidence::default()
        }
    }

    fn add_genesis(&mut self, game: &str) {
        let agreement = make_agreement(game);
        self.genesis.push(make_signed(
            &format!("{game}-genesis-a"),
            PLAYER_A,
            0,
            agreement.clone(),
        ));
        self.genesis.push(make_signed(
            &format!("{game}-genesis-b"),
            PLAYER_B,
            0,
            agreement,
        ));
    }

    fn add_claim(
        &mut self,
        game: &str,
        author: PlayerId,
        winner: PlayerId,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let seat = if author == PLAYER_A { "a" } else { "b" };
        let agreement_hash = make_agreement(game).agreement_hash()?;
        let body = ResultClaim {
            agreement: agreement_hash,
            outcome: hex_player(winner),
            final_state_hash: digest(&format!("{game}-final-{}", hex_player(winner))),
            frontiers: Vec::new(),
        };
        self.claims.push(make_signed(
            &format!("{game}-claim-{seat}"),
            author,
            2,
            body,
        ));
        Ok(())
    }

    fn add_decision(
        &mut self,
        game: &str,
        winner: PlayerId,
        partial: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let agreement_hash = make_agreement(game).agreement_hash()?;
        let evidence = if partial {
            WitnessEvidence::Partial {
                received: vec![digest(&format!("{game}-claim-a"))],
                missing_from: PLAYER_B,
                deadline_secs: 3600,
                non_receipt_statement: digest("non-receipt"),
            }
        } else {
            WitnessEvidence::Complete {
                claim_a: digest(&format!("{game}-claim-a")),
                claim_b: digest(&format!("{game}-claim-b")),
                log_hash_a: digest("log-a"),
                log_hash_b: digest("log-b"),
            }
        };
        let body = WitnessDecision {
            version: VERSION,
            agreement: agreement_hash,
            logic_hash: digest("logic-v1"),
            outcome: hex_player(winner),
            evidence,
        };
        self.decisions
            .push(make_signed(&format!("{game}-decision"), WITNESS, 0, body));
        Ok(())
    }

    fn add_audit_confirmation(
        &mut self,
        game: &str,
        auditor: PlayerId,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let agreement = make_agreement(game);
        let agreement_hash = agreement.agreement_hash()?;
        let body = AuditReport {
            version: VERSION,
            role: AuditorRole::Independent,
            match_id: agreement.game_id.clone(),
            agreement: agreement_hash,
            transcript: digest(&format!("{game}-transcript")),
            evidence: vec![digest(&format!("{game}-claim-a"))],
            logic_hash: agreement.logic_hash,
            rules: digest("rules-v1"),
            runtime: RUNTIME.to_owned(),
            tool_version: "match-audit 1".to_owned(),
            scope: AuditScope::FullHistory,
            verdict: AuditVerdict::ResultConfirmed,
            plausibility: None,
            metadata: Vec::new(),
        };
        self.audits
            .push(make_signed(&format!("{game}-audit"), auditor, 0, body));
        self.positions.push(EventPosition {
            id: digest(&format!("{game}-transcript")),
            author: PLAYER_A,
            seq: 1,
        });
        Ok(())
    }
}

fn default_config() -> ViewConfig {
    ViewConfig {
        name: "offline-replay-ladder".to_owned(),
        version: 1,
        players: Vec::new(),
        counting: CountingPolicy {
            accepted_states: vec![
                V1MatchState::Agreed,
                V1MatchState::Witnessed,
                V1MatchState::Final,
            ],
            accepted_witnesses: vec![WITNESS],
            accepted_logic_hashes: Vec::new(),
        },
        count_witness_partial: false,
        audit: AuditPolicy {
            accept_audit_resolved: true,
            accepted_auditors: vec![AUDITOR],
            accepted_runtimes: vec![RUNTIME.to_owned()],
        },
    }
}

#[test]
fn tracking_ingest_is_permutation_and_duplicate_invariant() -> Result<(), Box<dyn std::error::Error>>
{
    let mut batch = ReplayBatch::default();
    batch.add_genesis("chess");
    batch.add_claim("chess", PLAYER_A, PLAYER_A)?;
    batch.add_claim("chess", PLAYER_B, PLAYER_A)?;
    batch.add_genesis("go");
    batch.add_decision("go", PLAYER_B, false)?;
    batch.add_genesis("shogi");
    batch.add_claim("shogi", PLAYER_A, PLAYER_A)?;
    batch.add_claim("shogi", PLAYER_B, PLAYER_B)?;
    batch.add_audit_confirmation("shogi", AUDITOR)?;

    let config = default_config();
    let mut forward_set = EvidenceSet::new();
    let first_added = forward_set.ingest(&batch.as_evidence());
    let duplicate_added = forward_set.ingest(&batch.as_evidence());
    assert!(first_added > 0);
    assert_eq!(duplicate_added, 0);
    let forward_view = rebuild(&config, &forward_set);

    let mut reversed = batch.clone();
    reversed.genesis.reverse();
    reversed.claims.reverse();
    reversed.decisions.reverse();
    reversed.audits.reverse();

    let mut reverse_set = EvidenceSet::new();
    reverse_set.ingest(&reversed.as_evidence());
    let reverse_view = rebuild(&config, &reverse_set);

    assert_eq!(forward_set.frontier(), reverse_set.frontier());
    assert_eq!(forward_view, reverse_view);
    assert_eq!(forward_view.counted().count(), 3);
    Ok(())
}

#[test]
fn tracking_fork_proof_lower_bound_merge_is_order_invariant()
-> Result<(), Box<dyn std::error::Error>> {
    let mut base = ReplayBatch::default();
    base.add_genesis("chess");
    base.add_claim("chess", PLAYER_A, PLAYER_A)?;
    base.add_claim("chess", PLAYER_B, PLAYER_A)?;

    let high_fork = ForkProof {
        author: PLAYER_A,
        seq: 9,
    };
    let low_fork = ForkProof {
        author: PLAYER_A,
        seq: 1,
    };

    let mut batch_high_first = base.clone();
    batch_high_first.forks.push(high_fork.clone());
    batch_high_first.forks.push(low_fork.clone());

    let mut batch_low_first = base;
    batch_low_first.forks.push(low_fork);
    batch_low_first.forks.push(high_fork);

    let mut set_a = EvidenceSet::new();
    set_a.ingest(&batch_high_first.as_evidence());
    let mut set_b = EvidenceSet::new();
    set_b.ingest(&batch_low_first.as_evidence());

    let config = default_config();
    assert_eq!(set_a.frontier(), set_b.frontier());
    assert_eq!(rebuild(&config, &set_a), rebuild(&config, &set_b));
    Ok(())
}

#[test]
fn tracking_view_config_hash_treats_policy_lists_as_sets_and_gates_untracked_players()
-> Result<(), Box<dyn std::error::Error>> {
    let mut base = default_config();
    base.players = vec![PLAYER_A, PLAYER_B];
    base.counting.accepted_logic_hashes = vec![digest("logic-v1"), digest("logic-v2")];

    let mut permuted = base.clone();
    permuted.players = vec![PLAYER_B, PLAYER_A, PLAYER_A];
    permuted.counting.accepted_states.reverse();
    permuted.counting.accepted_states.push(V1MatchState::Agreed);
    permuted.counting.accepted_witnesses.push(WITNESS);
    permuted.counting.accepted_logic_hashes.reverse();
    permuted.audit.accepted_auditors.push(AUDITOR);
    permuted.audit.accepted_runtimes.push(RUNTIME.to_owned());

    assert_eq!(base.hash(), permuted.hash());

    let mut batch = ReplayBatch::default();
    batch.add_genesis("chess");
    batch.add_claim("chess", PLAYER_A, PLAYER_A)?;
    batch.add_claim("chess", PLAYER_B, PLAYER_A)?;
    let mut set = EvidenceSet::new();
    set.ingest(&batch.as_evidence());
    let frontier_before = set.frontier();

    let mut restricted = default_config();
    restricted.players = vec![PLAYER_C];
    let restricted_view = rebuild(&restricted, &set);

    assert_eq!(set.frontier(), frontier_before);
    assert_eq!(restricted_view.matches.len(), 1);
    assert_eq!(
        restricted_view.matches[0].count,
        Count::NotCounted(NotCounted::UntrackedPlayer)
    );
    Ok(())
}

#[test]
fn tracking_partial_witness_policy_toggle_gates_counting_deterministically()
-> Result<(), Box<dyn std::error::Error>> {
    let mut batch = ReplayBatch::default();
    batch.add_genesis("go-partial");
    batch.add_claim("go-partial", PLAYER_A, PLAYER_A)?;
    batch.add_decision("go-partial", PLAYER_A, true)?;

    let mut set = EvidenceSet::new();
    set.ingest(&batch.as_evidence());

    let strict_cfg = default_config();
    let mut permissive_cfg = default_config();
    permissive_cfg.count_witness_partial = true;

    let strict_view = rebuild(&strict_cfg, &set);
    let permissive_view = rebuild(&permissive_cfg, &set);

    assert_ne!(strict_view.config, permissive_view.config);
    assert_eq!(strict_view.frontier, permissive_view.frontier);
    assert_eq!(strict_view.matches.len(), 1);
    assert_eq!(
        strict_view.matches[0].count,
        Count::NotCounted(NotCounted::PartialWitness)
    );
    assert_eq!(
        permissive_view.matches[0].count,
        Count::Counted {
            outcome: hex_player(PLAYER_A),
        }
    );
    assert_eq!(
        strict_view.matches[0].state,
        permissive_view.matches[0].state
    );
    assert!(matches!(
        strict_view.matches[0].basis,
        CountingBasis::WitnessPartial
    ));
    Ok(())
}

#[test]
fn tracking_duplicate_position_id_preserves_first_write_deterministically()
-> Result<(), Box<dyn std::error::Error>> {
    let shared_id = digest("shared-transcript");
    let mut first_batch = ReplayBatch::default();
    first_batch.positions.push(EventPosition {
        id: shared_id,
        author: PLAYER_A,
        seq: 1,
    });

    let mut conflicting_batch = ReplayBatch::default();
    conflicting_batch.positions.push(EventPosition {
        id: shared_id,
        author: PLAYER_B,
        seq: 99,
    });

    let mut set = EvidenceSet::new();
    let added_first = set.ingest(&first_batch.as_evidence());
    let frontier_after_first = set.frontier();
    let added_conflict = set.ingest(&conflicting_batch.as_evidence());

    // ingest returns the number of newly added entries on current main:
    // the first write of the position counts 1; the conflicting duplicate
    // id is refused (first write wins) and counts 0.
    assert_eq!(added_first, 1);
    assert_eq!(added_conflict, 0);
    assert_eq!(set.frontier(), frontier_after_first);
    Ok(())
}
