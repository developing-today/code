//! Defensive offline-replay verification tests for `id_events::attestation::v1::registry`.
//!
//! Covers fail-closed `AuditPolicy::default()` behavior, preservation of
//! `AuditStanding::Partial` intervals without confirmation inflation,
//! conservative downgrade of malformed `(Sampled, ResultConfirmed)` reports,
//! auditor/runtime policy trust boundaries, contradiction vetoing, and
//! multi-claim evidence disagreement rejection (`Refs #2039`).

use id_events::attestation::v1::audit::{
    AuditReport, AuditScope, AuditVerdict, AuditorRole, CheckpointInterval,
};
use id_events::attestation::v1::reducer::{EventPosition, Evidence, Signed, reduce};
use id_events::attestation::v1::registry::{AuditPolicy, AuditStanding, CountingBasis, handoff};
use id_events::attestation::v1::{V1MatchState, VERSION};
use id_events::attestation::{GenesisAgreement, PlayerId, ResultClaim, player_id};
use p2panda_core::{Hash, SigningKey};

const RUNTIME: &str = "x86_64-linux";

fn h(label: &str) -> Hash {
    Hash::digest(label.as_bytes())
}

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn pid(seed: u8) -> PlayerId {
    player_id(&key(seed))
}

fn hex_id(player: PlayerId) -> String {
    player.iter().map(|b| format!("{b:02x}")).collect()
}

fn mk_agreement() -> GenesisAgreement {
    GenesisAgreement {
        game_id: "offline-replay-ttt".to_owned(),
        logic_hash: h("logic-v1"),
        players: [pid(1), pid(2)],
        witness: Some(pid(3)),
        objection_window_secs: 3600,
        witness_terms: None,
    }
}

fn mk_signed<T>(name: &str, author: PlayerId, seq: u64, body: T) -> Signed<T> {
    Signed {
        id: h(name),
        author,
        seq,
        after: Vec::new(),
        body,
    }
}

fn mk_audit(
    agreement: &GenesisAgreement,
    evidence: Vec<Hash>,
    runtime: &str,
    scope: AuditScope,
    verdict: AuditVerdict,
) -> anyhow::Result<AuditReport> {
    Ok(AuditReport {
        version: VERSION,
        role: AuditorRole::Independent,
        match_id: agreement.game_id.clone(),
        agreement: agreement.agreement_hash()?,
        transcript: h("transcript-1"),
        evidence,
        logic_hash: agreement.logic_hash,
        rules: h("rules-v1"),
        runtime: runtime.to_owned(),
        tool_version: "match-audit 1.0".to_owned(),
        scope,
        verdict,
        plausibility: None,
        metadata: Vec::new(),
    })
}

struct DisputedFixture {
    agreement: GenesisAgreement,
    genesis: Vec<Signed<GenesisAgreement>>,
    claims: Vec<Signed<ResultClaim>>,
    positions: Vec<EventPosition>,
}

impl DisputedFixture {
    fn new() -> anyhow::Result<Self> {
        let agreement = mk_agreement();
        let ag_hash = agreement.agreement_hash()?;
        let claim_a = ResultClaim {
            agreement: ag_hash,
            outcome: hex_id(pid(1)),
            final_state_hash: h("final-state-a"),
            frontiers: vec![h("transcript-1")],
        };
        let claim_b = ResultClaim {
            agreement: ag_hash,
            outcome: hex_id(pid(2)),
            final_state_hash: h("final-state-b"),
            frontiers: vec![h("transcript-1")],
        };
        Ok(Self {
            genesis: vec![
                mk_signed("genesis-a", pid(1), 0, agreement.clone()),
                mk_signed("genesis-b", pid(2), 0, agreement.clone()),
            ],
            claims: vec![
                mk_signed("claim-a", pid(1), 2, claim_a),
                mk_signed("claim-b", pid(2), 2, claim_b),
            ],
            positions: vec![EventPosition {
                id: h("transcript-1"),
                author: pid(1),
                seq: 1,
            }],
            agreement,
        })
    }

    fn evidence<'a>(&'a self, audits: &'a [Signed<AuditReport>]) -> Evidence<'a> {
        Evidence {
            genesis: &self.genesis,
            claims: &self.claims,
            audits,
            positions: &self.positions,
            ..Evidence::default()
        }
    }
}

#[test]
fn default_policy_fails_closed_on_disputed_match_even_with_confirmed_report() -> anyhow::Result<()>
{
    let fx = DisputedFixture::new()?;
    let audits = vec![mk_signed(
        "audit-1",
        pid(9),
        0,
        mk_audit(
            &fx.agreement,
            vec![h("claim-a")],
            RUNTIME,
            AuditScope::FullHistory,
            AuditVerdict::ResultConfirmed,
        )?,
    )];
    let ev = fx.evidence(&audits);
    let red = reduce(&fx.agreement, &ev);
    assert_eq!(red.state, V1MatchState::Disputed);

    let out = handoff(&AuditPolicy::default(), &fx.agreement, &ev, &red);
    assert_eq!(out.state, V1MatchState::Disputed);
    assert_eq!(out.basis, CountingBasis::None);
    assert_eq!(out.reports.len(), 1);
    assert_eq!(out.reports[0].standing, AuditStanding::Confirmed);
    assert!(!out.reports[0].relied_on);
    Ok(())
}

#[test]
fn sampled_partial_report_never_elevates_to_audit_resolved() -> anyhow::Result<()> {
    let fx = DisputedFixture::new()?;
    let intervals = vec![
        CheckpointInterval { first: 0, last: 4 },
        CheckpointInterval {
            first: 10,
            last: 15,
        },
    ];
    let audits = vec![mk_signed(
        "audit-partial",
        pid(9),
        0,
        mk_audit(
            &fx.agreement,
            vec![h("claim-a")],
            RUNTIME,
            AuditScope::Sampled {
                intervals: intervals.clone(),
            },
            AuditVerdict::PartiallyVerified {
                intervals: intervals.clone(),
            },
        )?,
    )];
    let ev = fx.evidence(&audits);
    let red = reduce(&fx.agreement, &ev);
    let policy = AuditPolicy {
        accept_audit_resolved: true,
        accepted_auditors: vec![pid(9)],
        accepted_runtimes: vec![RUNTIME.to_owned()],
    };

    let out = handoff(&policy, &fx.agreement, &ev, &red);
    assert_eq!(out.state, V1MatchState::Disputed);
    assert_eq!(out.basis, CountingBasis::None);
    assert_eq!(out.reports.len(), 1);
    assert!(out.reports[0].relied_on);
    assert_eq!(out.reports[0].standing, AuditStanding::Partial(intervals));
    Ok(())
}

#[test]
fn unaccepted_runtime_or_auditor_cannot_resolve_dispute() -> anyhow::Result<()> {
    let fx = DisputedFixture::new()?;
    let audits = vec![
        mk_signed(
            "audit-wrong-runtime",
            pid(9),
            0,
            mk_audit(
                &fx.agreement,
                vec![h("claim-a")],
                "wasm32-unknown",
                AuditScope::FullHistory,
                AuditVerdict::ResultConfirmed,
            )?,
        ),
        mk_signed(
            "audit-wrong-auditor",
            pid(10),
            0,
            mk_audit(
                &fx.agreement,
                vec![h("claim-a")],
                RUNTIME,
                AuditScope::FullHistory,
                AuditVerdict::ResultConfirmed,
            )?,
        ),
    ];
    let ev = fx.evidence(&audits);
    let red = reduce(&fx.agreement, &ev);
    let policy = AuditPolicy {
        accept_audit_resolved: true,
        accepted_auditors: vec![pid(9)],
        accepted_runtimes: vec![RUNTIME.to_owned()],
    };

    let out = handoff(&policy, &fx.agreement, &ev, &red);
    assert_eq!(out.basis, CountingBasis::None);
    assert_eq!(out.reports.len(), 2);
    assert!(out.reports.iter().all(|r| !r.relied_on));
    Ok(())
}

#[test]
fn accepted_diverging_or_invalid_report_vetoes_accepted_confirmation() -> anyhow::Result<()> {
    let fx = DisputedFixture::new()?;
    let div_interval = CheckpointInterval { first: 2, last: 3 };
    let audits = vec![
        mk_signed(
            "audit-confirm",
            pid(9),
            0,
            mk_audit(
                &fx.agreement,
                vec![h("claim-a")],
                RUNTIME,
                AuditScope::FullHistory,
                AuditVerdict::ResultConfirmed,
            )?,
        ),
        mk_signed(
            "audit-diverge",
            pid(10),
            0,
            mk_audit(
                &fx.agreement,
                vec![h("claim-a")],
                RUNTIME,
                AuditScope::FullHistory,
                AuditVerdict::ReplayDiverges {
                    interval: div_interval,
                },
            )?,
        ),
    ];
    let ev = fx.evidence(&audits);
    let red = reduce(&fx.agreement, &ev);
    let policy = AuditPolicy {
        accept_audit_resolved: true,
        accepted_auditors: vec![pid(9), pid(10)],
        accepted_runtimes: vec![RUNTIME.to_owned()],
    };

    let out = handoff(&policy, &fx.agreement, &ev, &red);
    assert_eq!(out.state, V1MatchState::Disputed);
    assert_eq!(out.basis, CountingBasis::None);
    assert_eq!(out.reports.len(), 2);
    assert_eq!(
        out.reports[1].standing,
        AuditStanding::Diverges(div_interval)
    );
    Ok(())
}

#[test]
fn confirmation_naming_conflicting_claims_resolves_nothing() -> anyhow::Result<()> {
    let fx = DisputedFixture::new()?;
    let audits = vec![mk_signed(
        "audit-ambiguous",
        pid(9),
        0,
        mk_audit(
            &fx.agreement,
            vec![h("claim-a"), h("claim-b")],
            RUNTIME,
            AuditScope::FullHistory,
            AuditVerdict::ResultConfirmed,
        )?,
    )];
    let ev = fx.evidence(&audits);
    let red = reduce(&fx.agreement, &ev);
    let policy = AuditPolicy {
        accept_audit_resolved: true,
        accepted_auditors: vec![pid(9)],
        accepted_runtimes: vec![RUNTIME.to_owned()],
    };

    let out = handoff(&policy, &fx.agreement, &ev, &red);
    assert_eq!(out.state, V1MatchState::Disputed);
    assert_eq!(out.basis, CountingBasis::None);
    Ok(())
}

#[test]
fn two_accepted_confirmations_for_different_outcomes_fail_closed() -> anyhow::Result<()> {
    let fx = DisputedFixture::new()?;
    let audits = vec![
        mk_signed(
            "audit-a",
            pid(9),
            0,
            mk_audit(
                &fx.agreement,
                vec![h("claim-a")],
                RUNTIME,
                AuditScope::FullHistory,
                AuditVerdict::ResultConfirmed,
            )?,
        ),
        mk_signed(
            "audit-b",
            pid(10),
            0,
            mk_audit(
                &fx.agreement,
                vec![h("claim-b")],
                RUNTIME,
                AuditScope::FullHistory,
                AuditVerdict::ResultConfirmed,
            )?,
        ),
    ];
    let ev = fx.evidence(&audits);
    let red = reduce(&fx.agreement, &ev);
    let policy = AuditPolicy {
        accept_audit_resolved: true,
        accepted_auditors: vec![pid(9), pid(10)],
        accepted_runtimes: vec![RUNTIME.to_owned()],
    };

    let out = handoff(&policy, &fx.agreement, &ev, &red);
    assert_eq!(out.state, V1MatchState::Disputed);
    assert_eq!(out.basis, CountingBasis::None);
    Ok(())
}
