//! Property-based and boundary audit tests for `id_worlds::safety_report`.
//!
//! Additive audit suite verifying Ed25519 `SignedReport::sign`/`verify`
//! round-trips and tamper refusal, `intake` future-skew and `OperatorScope`
//! gating, `ReportLog` idempotent deduplication and sequence monotonicity,
//! `ReportReason` wire parsing, and size/control-character bounds.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::safety_report::{
    HostedScope, MAX_DETAIL_BYTES, MAX_FUTURE_SKEW_MS, MAX_REPORT_BYTES, MAX_WORLD_ID_BYTES,
    OperatorScope, REPORTS_FILE, ReportError, ReportFact, ReportLog, ReportReason, ReportTarget,
    SignedReport, intake,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

struct TestScope {
    worlds: BTreeSet<String>,
}

impl TestScope {
    fn hosting(world_ids: &[&str]) -> Self {
        Self {
            worlds: world_ids.iter().map(|s| (*s).to_owned()).collect(),
        }
    }
}

impl OperatorScope for TestScope {
    fn lists_program(&self, _content_hash: &str) -> bool {
        false
    }

    fn hosts_world(&self, world_id: &str) -> bool {
        self.worlds.contains(world_id)
    }

    fn hosts_published(&self, _world_id: &str, _program: &ProgramIdentity) -> bool {
        false
    }
}

fn reason_strategy() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_sign_verify_roundtrip_and_tamper_refusal(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{1,32}",
        reason in reason_strategy(),
        detail in "[a-zA-Z0-9 \n\t._-]{0,128}",
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let target = ReportTarget::HostedWorld {
            world_id: world_id.clone(),
        };

        let signed = match SignedReport::sign(target.clone(), reason, &detail, filed_at_ms, &key) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "valid report failed to sign: {err}");
                return Ok(());
            }
        };

        let verified = match signed.verify() {
            Ok(r) => r,
            Err(err) => {
                prop_assert!(false, "signed report failed to verify: {err}");
                return Ok(());
            }
        };

        prop_assert_eq!(verified.reporter, encode_hex(&key.verifying_key().to_bytes()));
        prop_assert_eq!(verified.target, target);
        prop_assert_eq!(verified.reason, reason);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let id1 = signed.id();
        let id2 = signed.id();
        prop_assert_eq!(&id1, &id2);
        prop_assert_eq!(id1.len(), 64);

        let mut tampered = signed;
        let replacement = if tampered.signature.starts_with('0') {
            "1"
        } else {
            "0"
        };
        tampered.signature.replace_range(0..1, replacement);
        prop_assert_eq!(tampered.verify(), Err(ReportError::Signature));
    }

    #[test]
    fn prop_intake_future_skew_and_scope_gating(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9-]{0,20}",
        now_ms in 0u64..=10_000_000_000u64,
        within_skew in 0u64..=MAX_FUTURE_SKEW_MS,
        over_skew in 1u64..=60_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let scope = TestScope::hosting(&[world_id.as_str()]);
        let empty = HostedScope::new();

        let ok_signed = match SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: world_id.clone(),
            },
            ReportReason::Spam,
            "within skew",
            now_ms.saturating_add(within_skew),
            &key,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                return Ok(());
            }
        };

        prop_assert!(intake(&ok_signed, &scope, now_ms).is_ok());
        prop_assert!(matches!(
            intake(&ok_signed, &empty, now_ms),
            Err(ReportError::OutOfScope(_))
        ));

        let future_ms = now_ms
            .saturating_add(MAX_FUTURE_SKEW_MS)
            .saturating_add(over_skew);
        let future_signed = match SignedReport::sign(
            ReportTarget::HostedWorld { world_id },
            ReportReason::Abuse,
            "future",
            future_ms,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                return Ok(());
            }
        };
        let future_intake = intake(&future_signed, &scope, now_ms);
        let is_from_the_future = matches!(future_intake, Err(ReportError::FromTheFuture { .. }));
        prop_assert!(is_from_the_future);
    }

    #[test]
    fn prop_report_log_idempotent_dedup_and_sequence_order(
        seed in any::<[u8; 32]>(),
        base_world in "[a-z][a-z0-9]{0,12}",
        r1 in reason_strategy(),
        r2 in reason_strategy(),
        now_ms in 0u64..=10_000_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let w1 = format!("{base_world}-one");
        let w2 = format!("{base_world}-two");
        let scope = TestScope::hosting(&[w1.as_str(), w2.as_str()]);

        let s1 = match SignedReport::sign(
            ReportTarget::HostedWorld { world_id: w1 },
            r1,
            "first",
            now_ms,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign 1 failed: {err}");
                return Ok(());
            }
        };
        let s2 = match SignedReport::sign(
            ReportTarget::HostedWorld { world_id: w2 },
            r2,
            "second",
            now_ms,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign 2 failed: {err}");
                return Ok(());
            }
        };

        let mut log = ReportLog::new();
        prop_assert!(log.is_empty());

        let f1 = match log.file(s1.clone(), &scope, now_ms, None) {
            Ok(f) => f,
            Err(err) => {
                prop_assert!(false, "file 1 failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(f1.sequence, 1);
        prop_assert_eq!(log.len(), 1);

        // Re-filing the identical signed report returns the existing fact without appending.
        let f1_dup = match log.file(s1, &scope, now_ms, None) {
            Ok(f) => f,
            Err(err) => {
                prop_assert!(false, "dedup file failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(&f1_dup, &f1);
        prop_assert_eq!(log.len(), 1);

        let f2 = match log.file(s2, &scope, now_ms, None) {
            Ok(f) => f,
            Err(err) => {
                prop_assert!(false, "file 2 failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(f2.sequence, 2);
        prop_assert_eq!(log.len(), 2);
        prop_assert_eq!(log.get(&f1.id), Some(&f1));
        prop_assert_eq!(log.facts().len(), 2);
        prop_assert!(f1.report().is_ok());
        prop_assert!(f2.report().is_ok());
    }

    #[test]
    fn prop_reason_roundtrip_and_listed_program_validation(
        seed in any::<[u8; 32]>(),
        reason in reason_strategy(),
        hash_bytes in any::<[u8; 32]>(),
        bad_suffix in "[g-z]{1,8}",
    ) {
        prop_assert_eq!(reason.as_str().parse::<ReportReason>(), Ok(reason));

        let key = SigningKey::from_bytes(&seed);
        let good_hash = encode_hex(&hash_bytes);
        let signed = match SignedReport::sign(
            ReportTarget::ListedProgram {
                content_hash: good_hash,
            },
            reason,
            "",
            1_000,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "valid listed program sign failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(signed.verify().is_ok());

        let bad_res = SignedReport::sign(
            ReportTarget::ListedProgram {
                content_hash: format!("not-hex-{bad_suffix}"),
            },
            reason,
            "",
            1_000,
            &key,
        );
        prop_assert!(matches!(bad_res, Err(ReportError::Malformed(_))));
    }
}

#[test]
fn detail_world_id_and_oversized_report_boundaries() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(REPORTS_FILE, "reports.jsonl");
    assert_eq!(MAX_DETAIL_BYTES, 2000);
    assert_eq!(MAX_WORLD_ID_BYTES, 256);
    assert_eq!(MAX_REPORT_BYTES, 16 * 1024);
    assert_eq!(MAX_FUTURE_SKEW_MS, 5 * 60 * 1000);

    let key = SigningKey::from_bytes(&[5u8; 32]);
    let max_detail = "d".repeat(MAX_DETAIL_BYTES);
    let ok = SignedReport::sign(
        ReportTarget::HostedWorld {
            world_id: "w".repeat(MAX_WORLD_ID_BYTES),
        },
        ReportReason::Other,
        &max_detail,
        0,
        &key,
    )?;
    assert!(ok.verify().is_ok());

    assert!(matches!(
        SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-1".to_owned(),
            },
            ReportReason::Other,
            &"d".repeat(MAX_DETAIL_BYTES + 1),
            0,
            &key,
        ),
        Err(ReportError::Malformed(_))
    ));
    assert!(matches!(
        SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: "world-1".to_owned(),
            },
            ReportReason::Other,
            "bad\x07ctrl",
            0,
            &key,
        ),
        Err(ReportError::Malformed(_))
    ));
    for bad_world in [
        "".to_owned(),
        "w".repeat(MAX_WORLD_ID_BYTES + 1),
        "a\nb".to_owned(),
    ] {
        assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: bad_world,
                },
                ReportReason::Spam,
                "",
                0,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ));
    }

    let oversized = SignedReport {
        report: "x".repeat(MAX_REPORT_BYTES + 1),
        signature: "00".repeat(64),
    };
    assert!(matches!(oversized.verify(), Err(ReportError::Malformed(_))));
    Ok(())
}

#[test]
fn tuple_scope_union_and_fact_id_mismatch_refusal() -> Result<(), Box<dyn std::error::Error>> {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let combined = (HostedScope::new(), TestScope::hosting(&["hosted-world"]));
    let target = ReportTarget::HostedWorld {
        world_id: "hosted-world".to_owned(),
    };
    assert!(combined.covers(&target));

    let signed = SignedReport::sign(
        target,
        ReportReason::Impersonation,
        "impersonator",
        500,
        &key,
    )?;
    assert!(intake(&signed, &combined, 500).is_ok());

    let bad_fact = ReportFact {
        sequence: 1,
        id: "00".repeat(32),
        received_at_ms: 500,
        signed,
    };
    assert!(matches!(bad_fact.report(), Err(ReportError::Malformed(_))));
    Ok(())
}
