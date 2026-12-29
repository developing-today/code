//! Cross-module property-based tests for `guest_burn`, `safety_report`, and
//! `world_owner_report` (run 20261223-064449, Refs #20785).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::sync::Arc;

use ed25519_dalek::SigningKey;
use id_worlds::guest_burn::GuestBurnBudget;
use id_worlds::safety_report::{
    HostedScope, MAX_DETAIL_BYTES, MAX_FUTURE_SKEW_MS, OperatorScope, ReportError, ReportLog,
    ReportReason, ReportTarget, SignedReport, intake,
};
use id_worlds::world_owner_report::{
    OWNER_REPORT_SCHEMA_VERSION, OwnerReportError, PreflightShortfallAccumulator,
    PreflightShortfallError, PreflightShortfallKind, PreflightShortfallSample, ReportLimits,
    ReportRequest, ReportWindow, aggregate_preflight_shortfalls, check_schema_version, project,
};
use proptest::prelude::*;

struct SingleWorldScope {
    world_id: String,
}

impl OperatorScope for SingleWorldScope {
    fn lists_program(&self, _content_hash: &str) -> bool {
        false
    }

    fn hosts_world(&self, world_id: &str) -> bool {
        world_id == self.world_id
    }

    fn hosts_published(
        &self,
        _world_id: &str,
        _program: &id_worlds::program_bundle::ProgramIdentity,
    ) -> bool {
        false
    }
}

fn arb_report_reason() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

fn arb_shortfall_kind() -> impl Strategy<Value = PreflightShortfallKind> {
    prop_oneof![
        Just(PreflightShortfallKind::MissingCapability),
        Just(PreflightShortfallKind::IncompatibleProvider),
        Just(PreflightShortfallKind::InsufficientBudget),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_guest_burn_budget_clamping_and_settlement_accounting(
        raw_max_concurrent in 0usize..=16,
        raw_account_bound in 0usize..=16,
        key in "[a-z0-9_-]{1,16}",
        account in "[a-z0-9_-]{1,16}",
        allowance in 1u64..=10_000_000,
        partial_spend in 0u64..=5_000_000,
        final_spend in 0u64..=10_000_000,
    ) {
        let budget = Arc::new(GuestBurnBudget::new_with_account_bound(
            raw_max_concurrent,
            raw_account_bound,
        ));
        prop_assert_eq!(budget.max_concurrent(), raw_max_concurrent.max(1));
        prop_assert_eq!(budget.account_bound(), Some(raw_account_bound.max(1)));

        let mut permit = budget.acquire_charged(&key, &account, allowance);
        let active_snap = budget.snapshot();
        prop_assert_eq!(active_snap.in_flight, 1);
        prop_assert!(active_snap.in_flight_max >= 1);
        prop_assert_eq!(active_snap.keys.get(&key).map(|k| k.admitted), Some(1));
        prop_assert_eq!(active_snap.accounts.get(&account).map(|a| a.admitted), Some(1));

        let yielded = permit.yield_turn(partial_spend);
        prop_assert!(!yielded);
        permit.settle(final_spend);

        let settled_snap = budget.snapshot();
        prop_assert_eq!(settled_snap.in_flight, 0);
        let expected_charged = final_spend.max(partial_spend);
        prop_assert_eq!(
            settled_snap.keys.get(&key).map(|k| k.settled_fuel),
            Some(expected_charged)
        );
        prop_assert_eq!(
            settled_snap.accounts.get(&account).map(|a| a.settled_fuel),
            Some(expected_charged)
        );
    }

    #[test]
    fn prop_safety_report_sign_verify_intake_and_idempotent_log(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{1,32}",
        reason in arb_report_reason(),
        detail in "[a-zA-Z0-9 ._-]{0,120}",
        filed_at_ms in 0u64..=2_000_000_000_000u64,
        now_ms in 0u64..=2_000_000_000_000u64,
    ) {
        prop_assume!(detail.len() <= MAX_DETAIL_BYTES);
        let signing_key = SigningKey::from_bytes(&seed);
        let target = ReportTarget::HostedWorld {
            world_id: world_id.clone(),
        };

        let signed = match SignedReport::sign(
            target.clone(),
            reason,
            &detail,
            filed_at_ms,
            &signing_key,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };

        let verified = match signed.verify() {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("verify failed: {err}"))),
        };
        prop_assert_eq!(&verified.target, &target);
        prop_assert_eq!(verified.reason, reason);
        prop_assert_eq!(&verified.detail, &detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let id_a = signed.id();
        let id_b = signed.id();
        prop_assert_eq!(&id_a, &id_b);
        prop_assert_eq!(id_a.len(), 64);
        prop_assert!(id_a.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));

        // Tampered signature must never verify.
        let mut tampered = signed.clone();
        tampered.signature = "00".repeat(64);
        if tampered.signature != signed.signature {
            prop_assert!(matches!(tampered.verify(), Err(ReportError::Signature)));
        }

        // Empty HostedScope enforces future skew first, then out-of-scope refusal.
        let empty_scope = HostedScope::new();
        let empty_res = intake(&signed, &empty_scope, now_ms);
        if filed_at_ms > now_ms.saturating_add(MAX_FUTURE_SKEW_MS) {
            prop_assert!(matches!(empty_res, Err(ReportError::FromTheFuture { .. })), "assertion failed");
        } else {
            prop_assert!(matches!(empty_res, Err(ReportError::OutOfScope(_))));

            // Matching scope accepts and ReportLog::file is idempotent on duplicate filings.
            let scope = SingleWorldScope { world_id };
            let mut log = ReportLog::new();
            let first = match log.file(signed.clone(), &scope, now_ms, None) {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("first file failed: {err}"))),
            };
            let second = match log.file(signed, &scope, now_ms, None) {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("second file failed: {err}"))),
            };
            prop_assert_eq!(log.len(), 1);
            prop_assert_eq!(first.sequence, 1);
            prop_assert_eq!(first, second);
        }
    }

    #[test]
    fn prop_owner_report_shortfall_suppression_and_empty_journal_window(
        raw_samples in prop::collection::vec((0u8..=7, arb_shortfall_kind()), 0..=40),
        min_participants in 0usize..=6,
        sample_budget in 0usize..=48,
        from_unix_ms in 0u64..=10_000_000u64,
        to_unix_ms in 0u64..=10_000_000u64,
        world_id in "[a-z0-9_-]{1,24}",
    ) {
        let samples: Vec<PreflightShortfallSample> = raw_samples
            .iter()
            .map(|&(p, kind)| PreflightShortfallSample {
                participant: [p; 16],
                kind,
            })
            .collect();

        let agg = aggregate_preflight_shortfalls(&samples, min_participants, sample_budget);
        if min_participants < 2 {
            prop_assert_eq!(agg, Err(PreflightShortfallError::InvalidThreshold));
        } else if samples.len() > sample_budget {
            prop_assert_eq!(agg, Err(PreflightShortfallError::TooManySamples));
            // Streaming accumulator must also poison the window on overflow.
            if let Ok(mut acc) = PreflightShortfallAccumulator::new(min_participants, sample_budget) {
                let mut saw_err = false;
                for &s in &samples {
                    if acc.observe(s).is_err() {
                        saw_err = true;
                    }
                }
                prop_assert!(saw_err);
                prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
            }
        } else {
            let cells = match agg {
                Ok(c) => c,
                Err(err) => return Err(TestCaseError::fail(format!("unexpected shortfall err: {err:?}"))),
            };
            let mut expected: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
            for s in &samples {
                expected.entry(s.kind).or_default().insert(s.participant);
            }
            for cell in &cells {
                prop_assert!(cell.participants >= min_participants);
                let exp_count = expected.get(&cell.kind).map_or(0, BTreeSet::len);
                prop_assert_eq!(cell.participants, exp_count);
            }
            let expected_released = expected
                .values()
                .filter(|set| set.len() >= min_participants)
                .count();
            prop_assert_eq!(cells.len(), expected_released);
        }

        let req = ReportRequest {
            world_id,
            generated_at_unix_ms: from_unix_ms.max(to_unix_ms),
            window: ReportWindow {
                from_unix_ms,
                to_unix_ms,
            },
            limits: ReportLimits::default(),
        };
        let proj = project(Cursor::new(Vec::<u8>::new()), &req, None);
        if to_unix_ms < from_unix_ms {
            prop_assert!(matches!(proj, Err(OwnerReportError::InvalidWindow)));
        } else {
            let report = match proj {
                Ok(r) => r,
                Err(err) => return Err(TestCaseError::fail(format!("project failed: {err}"))),
            };
            prop_assert_eq!(report.schema_version, OWNER_REPORT_SCHEMA_VERSION);
            prop_assert_eq!(report.journal.entries, 0);
            let serialized = match serde_json::to_value(&report) {
                Ok(v) => v,
                Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
            };
            prop_assert_eq!(
                check_schema_version(&serialized),
                Ok(OWNER_REPORT_SCHEMA_VERSION)
            );
        }
    }
}
