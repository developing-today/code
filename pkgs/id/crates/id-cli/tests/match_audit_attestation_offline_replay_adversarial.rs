//! Defensive offline-replay adversarial tests for `id_cli::match_audit::attestation`
//! (`Refs #2039`).
//!
//! Verifies fail-closed behavior at the v0-to-v1 attestation bridge:
//! - undecodable, empty, or truncated log bytes fail closed (`Undecodable`)
//! - agreement `logic_hash` mismatches override optimistic caller verdicts
//! - inverted, unknown, or footer-only start tick intervals fail closed (`UnknownCheckpoint`)
//! - sampled replay preserves exact honest-scope rules (rejecting empty, touching,
//!   overlapping, and unsorted intervals, as well as blank `runtime` / `tool_version`)
//! - inconclusive reasons and L3 plausibility screening map cleanly without mutating L2 verdicts
//! - seated players are refused when signing audit reports while independent auditors succeed

#![cfg(feature = "sandbox-exec")]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_cli::match_audit::attestation::{
    AttestationContext, AttestationReportError, attestation_report,
};
use id_cli::match_audit::{
    ActualValidityV0, AuditReportV0, CheatingSignalV0, CheckpointIntervalV0, EntryBodyV0,
    InconclusiveReasonV0, MatchLogV0, RuntimeScopeV0, ScreeningDepthV0,
    TIC_TAC_TOE_REFERENCE_WASM, TechnicalVerdictV0, export_tic_tac_toe_reference,
    verify_tic_tac_toe_v0,
};
use id_events::attestation::v1::V1SignError;
use id_events::attestation::v1::audit::{
    AuditScope, AuditVerdict, AuditorRole, CheckpointInterval, Plausibility, sign_audit_report,
};
use id_events::attestation::{GenesisAgreement, player_id};
use p2panda_core::{Hash, SigningKey};

const RUNTIME: &str = "id-worlds-sandbox/wasm";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn agreement() -> GenesisAgreement {
    GenesisAgreement {
        game_id: "tic-tac-toe".to_owned(),
        logic_hash: Hash::digest(TIC_TAC_TOE_REFERENCE_WASM),
        players: [player_id(&key(1)), player_id(&key(2))],
        witness: None,
        objection_window_secs: 3600,
        witness_terms: None,
    }
}

fn context(agreement: &GenesisAgreement) -> AttestationContext<'_> {
    AttestationContext {
        agreement,
        role: AuditorRole::Independent,
        evidence: vec![Hash::digest(b"claim-a"), Hash::digest(b"claim-b")],
        runtime: RUNTIME.to_owned(),
        tool_version: "match-audit v0".to_owned(),
    }
}

fn reference_log() -> (MatchLogV0, Vec<u8>) {
    let log = export_tic_tac_toe_reference([&key(1), &key(2)], "match-r124", "world-r124", 11)
        .unwrap();
    let bytes = log.encode().unwrap();
    (log, bytes)
}

fn checkpoint_ticks(log: &MatchLogV0) -> Vec<u64> {
    log.entries
        .iter()
        .filter_map(|entry| match &entry.body {
            EntryBodyV0::Checkpoint(checkpoint) => Some(checkpoint.tick),
            EntryBodyV0::InputBlock(_) | EntryBodyV0::Event(_) => None,
        })
        .collect()
}

fn ticks(start_tick: u64, end_tick: u64) -> CheckpointIntervalV0 {
    CheckpointIntervalV0 {
        start_tick,
        end_tick,
    }
}

fn with_technical(technical: TechnicalVerdictV0) -> AuditReportV0 {
    AuditReportV0 {
        technical,
        actual: ActualValidityV0::InconclusiveNoObservedMetadata,
    }
}

#[test]
fn undecodable_empty_truncated_and_garbage_bytes_fail_closed() {
    let agreement = agreement();
    let (_, valid_bytes) = reference_log();
    let truncated = &valid_bytes[..valid_bytes.len() / 2];

    for bad in [&[][..], b"not-a-postcard-log", truncated] {
        let verdict = verify_tic_tac_toe_v0(bad);
        let err = attestation_report(bad, &verdict, context(&agreement)).unwrap_err();
        assert!(matches!(err, AttestationReportError::Undecodable));
    }
}

#[test]
fn program_hash_mismatch_overrides_confirmed_and_sampled_verdicts() {
    let mut foreign_agreement = agreement();
    foreign_agreement.logic_hash = Hash::digest(b"other-program-build");
    let (log, bytes) = reference_log();
    let cps = checkpoint_ticks(&log);
    assert!(cps.len() >= 2);

    let confirmed = with_technical(TechnicalVerdictV0::ResultConfirmed {
        runtime: RuntimeScopeV0::PinnedRuntime,
    });
    let report = attestation_report(&bytes, &confirmed, context(&foreign_agreement)).unwrap();
    assert_eq!(report.scope, AuditScope::FullHistory);
    assert!(matches!(report.verdict, AuditVerdict::InvalidRecord { .. }));
    assert_eq!(report.logic_hash, foreign_agreement.logic_hash);
    assert_eq!(report.transcript, Hash::digest(&bytes));

    let sampled = with_technical(TechnicalVerdictV0::PartiallyVerified {
        intervals: vec![ticks(log.header.start_tick, cps[0])],
        runtime: RuntimeScopeV0::PinnedRuntime,
    });
    let sampled_report = attestation_report(&bytes, &sampled, context(&foreign_agreement)).unwrap();
    assert_eq!(sampled_report.scope, AuditScope::FullHistory);
    assert!(matches!(
        sampled_report.verdict,
        AuditVerdict::InvalidRecord { .. }
    ));
}

#[test]
fn inverted_unknown_and_footer_only_tick_intervals_fail_closed() {
    let agreement = agreement();
    let (log, bytes) = reference_log();
    let cps = checkpoint_ticks(&log);
    assert!(cps.len() >= 2);

    // Inverted interval: end_tick < start_tick
    let inverted = attestation_report(
        &bytes,
        &with_technical(TechnicalVerdictV0::ReplayDiverges {
            first_mismatching_interval: ticks(cps[1], cps[0]),
        }),
        context(&agreement),
    );
    assert!(matches!(
        inverted,
        Err(AttestationReportError::UnknownCheckpoint(t)) if t == cps[0]
    ));

    // Unknown start tick
    let unknown_start = attestation_report(
        &bytes,
        &with_technical(TechnicalVerdictV0::ReplayDiverges {
            first_mismatching_interval: ticks(u64::MAX - 1, u64::MAX),
        }),
        context(&agreement),
    );
    assert!(matches!(
        unknown_start,
        Err(AttestationReportError::UnknownCheckpoint(t)) if t == u64::MAX - 1
    ));

    // Unknown end tick
    let unknown_end = attestation_report(
        &bytes,
        &with_technical(TechnicalVerdictV0::ReplayDiverges {
            first_mismatching_interval: ticks(log.header.start_tick, u64::MAX),
        }),
        context(&agreement),
    );
    assert!(matches!(
        unknown_end,
        Err(AttestationReportError::UnknownCheckpoint(u64::MAX))
    ));

    // Footer final_tick cannot be used as start_tick when no earlier checkpoint shares it.
    if !cps.contains(&log.footer.final_tick) && log.header.start_tick != log.footer.final_tick {
        let footer_start = attestation_report(
            &bytes,
            &with_technical(TechnicalVerdictV0::ReplayDiverges {
                first_mismatching_interval: ticks(log.footer.final_tick, log.footer.final_tick),
            }),
            context(&agreement),
        );
        assert!(matches!(
            footer_start,
            Err(AttestationReportError::UnknownCheckpoint(t)) if t == log.footer.final_tick
        ));
    }
}

#[test]
fn sampled_replay_honest_scope_rejects_empty_touching_overlapping_and_unsorted_intervals() {
    let agreement = agreement();
    let (log, bytes) = reference_log();
    let cps = checkpoint_ticks(&log);
    assert!(cps.len() >= 4);

    // Empty sampled intervals are refused by v1 validation.
    let empty = attestation_report(
        &bytes,
        &with_technical(TechnicalVerdictV0::PartiallyVerified {
            intervals: Vec::new(),
            runtime: RuntimeScopeV0::PinnedRuntime,
        }),
        context(&agreement),
    );
    assert!(matches!(empty, Err(AttestationReportError::Scope(_))));

    // Touching intervals: (0, 1) and (1, 2) must be refused, not silently coalesced.
    let touching = attestation_report(
        &bytes,
        &with_technical(TechnicalVerdictV0::PartiallyVerified {
            intervals: vec![
                ticks(log.header.start_tick, cps[0]),
                ticks(cps[0], cps[1]),
            ],
            runtime: RuntimeScopeV0::PinnedRuntime,
        }),
        context(&agreement),
    );
    assert!(matches!(touching, Err(AttestationReportError::Scope(_))));

    // Overlapping intervals: (0, 2) and (1, 3) must be refused.
    let overlapping = attestation_report(
        &bytes,
        &with_technical(TechnicalVerdictV0::PartiallyVerified {
            intervals: vec![
                ticks(log.header.start_tick, cps[1]),
                ticks(cps[0], cps[2]),
            ],
            runtime: RuntimeScopeV0::PinnedRuntime,
        }),
        context(&agreement),
    );
    assert!(matches!(overlapping, Err(AttestationReportError::Scope(_))));

    // Unsorted disjoint intervals: (3, 4) before (0, 1) must be refused.
    let unsorted = attestation_report(
        &bytes,
        &with_technical(TechnicalVerdictV0::PartiallyVerified {
            intervals: vec![
                ticks(cps[2], cps[3]),
                ticks(log.header.start_tick, cps[0]),
            ],
            runtime: RuntimeScopeV0::PinnedRuntime,
        }),
        context(&agreement),
    );
    assert!(matches!(unsorted, Err(AttestationReportError::Scope(_))));

    // Strictly disjoint ascending intervals succeed with exact index mapping.
    let valid = attestation_report(
        &bytes,
        &with_technical(TechnicalVerdictV0::PartiallyVerified {
            intervals: vec![
                ticks(log.header.start_tick, cps[0]),
                ticks(cps[2], cps[3]),
            ],
            runtime: RuntimeScopeV0::PinnedRuntime,
        }),
        context(&agreement),
    )
    .unwrap();
    let expected = vec![
        CheckpointInterval { first: 0, last: 1 },
        CheckpointInterval { first: 3, last: 4 },
    ];
    assert_eq!(
        valid.scope,
        AuditScope::Sampled {
            intervals: expected.clone()
        }
    );
    assert_eq!(
        valid.verdict,
        AuditVerdict::PartiallyVerified {
            intervals: expected
        }
    );
}

#[test]
fn empty_runtime_or_tool_version_fails_v1_scope_validation() {
    let agreement = agreement();
    let (_, bytes) = reference_log();
    let verdict = verify_tic_tac_toe_v0(&bytes);

    let mut no_runtime = context(&agreement);
    no_runtime.runtime.clear();
    assert!(matches!(
        attestation_report(&bytes, &verdict, no_runtime),
        Err(AttestationReportError::Scope(_))
    ));

    let mut no_tool = context(&agreement);
    no_tool.tool_version.clear();
    assert!(matches!(
        attestation_report(&bytes, &verdict, no_tool),
        Err(AttestationReportError::Scope(_))
    ));
}

#[test]
fn inconclusive_reasons_and_plausibility_depths_map_without_mutating_verdict() {
    let agreement = agreement();
    let (_, bytes) = reference_log();

    let reasons = [
        (InconclusiveReasonV0::MissingProgramBuild, "missing program build"),
        (InconclusiveReasonV0::UnsupportedRules, "unsupported rules"),
        (
            InconclusiveReasonV0::MissingReplayCapability,
            "missing replay capability",
        ),
        (InconclusiveReasonV0::IncompleteHistory, "incomplete history"),
    ];
    for (reason, expected_text) in reasons {
        let report = attestation_report(
            &bytes,
            &with_technical(TechnicalVerdictV0::Inconclusive { reason }),
            context(&agreement),
        )
        .unwrap();
        assert_eq!(report.scope, AuditScope::FullHistory);
        assert_eq!(
            report.verdict,
            AuditVerdict::Inconclusive {
                reason: expected_text.to_owned()
            }
        );
    }

    let depths = [
        (ScreeningDepthV0::IntegrityOnly, 0u8),
        (ScreeningDepthV0::Standard, 1u8),
        (ScreeningDepthV0::Full, 2u8),
    ];
    for (depth, expected_depth) in depths {
        let report = attestation_report(
            &bytes,
            &AuditReportV0 {
                technical: TechnicalVerdictV0::ResultConfirmed {
                    runtime: RuntimeScopeV0::PinnedRuntime,
                },
                actual: ActualValidityV0::NoFlags { depth },
            },
            context(&agreement),
        )
        .unwrap();
        assert_eq!(report.verdict, AuditVerdict::ResultConfirmed);
        assert_eq!(
            report.plausibility,
            Some(Plausibility::NoFlags {
                depth: expected_depth
            })
        );
    }

    let unavailable = attestation_report(
        &bytes,
        &AuditReportV0 {
            technical: TechnicalVerdictV0::ResultConfirmed {
                runtime: RuntimeScopeV0::PinnedRuntime,
            },
            actual: ActualValidityV0::InconclusiveScreeningUnavailable,
        },
        context(&agreement),
    )
    .unwrap();
    assert_eq!(
        unavailable.plausibility,
        Some(Plausibility::Inconclusive {
            reason: "screening unavailable".to_owned()
        })
    );

    let flagged = attestation_report(
        &bytes,
        &AuditReportV0 {
            technical: TechnicalVerdictV0::ResultConfirmed {
                runtime: RuntimeScopeV0::PinnedRuntime,
            },
            actual: ActualValidityV0::Flagged {
                signals: vec![CheatingSignalV0::EntropyCollapse],
            },
        },
        context(&agreement),
    )
    .unwrap();
    assert_eq!(flagged.verdict, AuditVerdict::ResultConfirmed);
    assert_eq!(
        flagged.plausibility,
        Some(Plausibility::Flagged {
            flags: vec!["EntropyCollapse".to_owned()]
        })
    );
}

#[test]
fn seated_players_cannot_sign_audited_report_while_independent_auditor_can() {
    let agreement = agreement();
    let (_, bytes) = reference_log();
    let verdict = verify_tic_tac_toe_v0(&bytes);
    let report = attestation_report(&bytes, &verdict, context(&agreement)).unwrap();

    // Neither seated player may sign an independent audit report for their own match.
    for seat in [1u8, 2u8] {
        let err = sign_audit_report(&key(seat), 0, None, &agreement, &report, Vec::new())
            .unwrap_err();
        assert!(matches!(err, V1SignError::WrongRole));
    }

    // An independent auditor signs cleanly and binds the exact canonical report body hash.
    let signed = sign_audit_report(&key(7), 0, None, &agreement, &report, Vec::new()).unwrap();
    assert_eq!(
        signed.header.payload_hash,
        Some(Hash::digest(report.body().unwrap()))
    );
}
