//! Property-based edge-case tests for [`id_worlds::safety_report`].
//!
//! Exercises `ReportReason` wire parsing, `SignedReport` signing/verification/id
//! determinism and tamper rejection, bounds and control-character enforcement,
//! `intake` future-skew saturation boundaries, `HostedScope` and tuple scope
//! composition, and `ReportLog` idempotent filing and sequence monotonicity.

use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{
    HostedScope, MAX_DETAIL_BYTES, MAX_FUTURE_SKEW_MS, MAX_REPORT_BYTES, MAX_WORLD_ID_BYTES,
    OperatorScope, ReportError, ReportLog, ReportReason, ReportTarget, SignedReport, intake,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let Some(first) = chars.next() else {
        return "0".to_owned();
    };
    let flipped = if first == '0' { '1' } else { '0' };
    let mut out = String::with_capacity(hex.len());
    out.push(flipped);
    out.push_str(chars.as_str());
    out
}

fn arb_reason() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn report_reason_round_trip_and_invalid_parse_refusal(
        reason in arb_reason(),
        bad_text in "[a-zA-Z0-9_-]{0,20}",
    ) {
        let wire = reason.as_str();
        let reason_str = reason.to_string();
        prop_assert_eq!(reason_str.as_str(), wire);
        let parsed = ReportReason::from_str(wire)
            .map_err(|err| TestCaseError::fail(format!("valid reason failed parse: {err}")))?;
        prop_assert_eq!(parsed, reason);

        let json_str = serde_json::to_string(&reason)
            .map_err(|err| TestCaseError::fail(format!("serialize reason failed: {err}")))?;
        let round_tripped: ReportReason = serde_json::from_str(&json_str)
            .map_err(|err| TestCaseError::fail(format!("deserialize reason failed: {err}")))?;
        prop_assert_eq!(round_tripped, reason);

        if !matches!(bad_text.as_str(), "spam" | "abuse" | "impersonation" | "other") {
            let res = ReportReason::from_str(&bad_text);
            prop_assert!(matches!(res, Err(ReportError::Malformed(_))));
        }
    }

    #[test]
    fn signed_report_verifies_id_is_deterministic_and_tampering_fails(
        seed in any::<[u8; 32]>(),
        reason in arb_reason(),
        world_id in "[a-z0-9_-]{1,32}",
        detail in "[a-zA-Z0-9 \n\t.,!?-]{0,80}",
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let target = ReportTarget::HostedWorld {
            world_id: world_id.clone(),
        };
        let signed = SignedReport::sign(target.clone(), reason, &detail, filed_at_ms, &key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        let signed_again = SignedReport::sign(target.clone(), reason, &detail, filed_at_ms, &key)
            .map_err(|err| TestCaseError::fail(format!("second sign failed: {err}")))?;

        prop_assert_eq!(signed.id(), signed_again.id());
        prop_assert_eq!(signed.id().len(), 64);

        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;
        prop_assert_eq!(verified.target, target);
        prop_assert_eq!(verified.reason, reason);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let mut bad_sig = signed.clone();
        bad_sig.signature = flip_first_hex_nibble(&bad_sig.signature);
        prop_assert_eq!(bad_sig.verify(), Err(ReportError::Signature));

        let mut bad_body = signed;
        bad_body.report.push(' ');
        prop_assert_eq!(bad_body.verify(), Err(ReportError::Signature));
    }

    #[test]
    fn bounds_and_control_characters_are_enforced(
        seed in any::<[u8; 32]>(),
        reason in arb_reason(),
        bad_ctrl in prop_oneof![Just('\x00'), Just('\x07'), Just('\r'), Just('\x1b')],
        overshoot in 1usize..=32,
    ) {
        let key = SigningKey::from_bytes(&seed);

        // Empty and overlong world_id are rejected.
        let matched_1 = matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id: String::new() },
                reason,
                "",
                1,
                &key,
            ),
            Err(ReportError::Malformed(_))
        );
        prop_assert!(matched_1);
        let matched_2 = matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "w".repeat(MAX_WORLD_ID_BYTES + overshoot),
                },
                reason,
                "",
                1,
                &key,
            ),
            Err(ReportError::Malformed(_))
        );
        prop_assert!(matched_2);
        let matched_3 = matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: format!("world{bad_ctrl}id"),
                },
                reason,
                "",
                1,
                &key,
            ),
            Err(ReportError::Malformed(_))
        );
        prop_assert!(matched_3);

        // Invalid content_hash for ListedProgram is rejected (non-hex or uppercase).
        let matched_4 = matches!(
            SignedReport::sign(
                ReportTarget::ListedProgram {
                    content_hash: "A".repeat(64),
                },
                reason,
                "",
                1,
                &key,
            ),
            Err(ReportError::Malformed(_))
        );
        prop_assert!(matched_4);

        // Overlong detail or disallowed control char is rejected.
        let matched_5 = matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id: "ok-world".to_owned() },
                reason,
                &"d".repeat(MAX_DETAIL_BYTES + overshoot),
                1,
                &key,
            ),
            Err(ReportError::Malformed(_))
        );
        prop_assert!(matched_5);
        let matched_6 = matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id: "ok-world".to_owned() },
                reason,
                &format!("bad{bad_ctrl}detail"),
                1,
                &key,
            ),
            Err(ReportError::Malformed(_))
        );
        prop_assert!(matched_6);

        // Oversized SignedReport document is rejected by verify().
        let oversized = SignedReport {
            report: " ".repeat(MAX_REPORT_BYTES + overshoot),
            signature: "0".repeat(128),
        };
        prop_assert!(matches!(oversized.verify(), Err(ReportError::Malformed(_))));
    }

    #[test]
    fn intake_future_skew_boundary_and_u64_max_saturation(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{1,20}",
        now_ms in prop_oneof![
            0u64..=1_000_000_000,
            (u64::MAX - MAX_FUTURE_SKEW_MS - 10)..=u64::MAX,
        ],
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut scope = HostedScope::new();
        scope
            .host(&world_id, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host failed: {err}")))?;

        let boundary = now_ms.saturating_add(MAX_FUTURE_SKEW_MS);
        let at_boundary = SignedReport::sign(
            ReportTarget::HostedWorld { world_id: world_id.clone() },
            ReportReason::Spam,
            "at boundary",
            boundary,
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        prop_assert!(intake(&at_boundary, &scope, now_ms).is_ok());

        if boundary < u64::MAX {
            let past_boundary = SignedReport::sign(
                ReportTarget::HostedWorld { world_id },
                ReportReason::Spam,
                "past boundary",
                boundary + 1,
                &key,
            )
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
            prop_assert_eq!(
                intake(&past_boundary, &scope, now_ms),
                Err(ReportError::FromTheFuture {
                    filed_at_ms: boundary + 1,
                    now_ms,
                })
            );
        }
    }

    #[test]
    fn hosted_scope_host_unhost_and_tuple_composition(
        seed in any::<[u8; 32]>(),
        world_a in "[a-z]{1,8}",
        world_b in "[a-z]{1,8}",
        world_c in "[a-z]{1,8}",
    ) {
        prop_assume!(world_a != world_b && world_b != world_c && world_a != world_c);
        let key = SigningKey::from_bytes(&seed);

        let mut scope_a = HostedScope::new();
        scope_a
            .host(&world_a, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host a failed: {err}")))?;
        let mut scope_b = HostedScope::new();
        scope_b
            .host(&world_b, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host b failed: {err}")))?;

        let combined = (&scope_a, &scope_b);
        prop_assert!(combined.hosts_world(&world_a));
        prop_assert!(combined.hosts_world(&world_b));
        prop_assert!(!combined.hosts_world(&world_c));
        prop_assert!(!combined.lists_program(&"0".repeat(64)));

        let report_c = SignedReport::sign(
            ReportTarget::HostedWorld { world_id: world_c },
            ReportReason::Other,
            "",
            100,
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign c failed: {err}")))?;
        prop_assert!(matches!(
            intake(&report_c, &combined, 100),
            Err(ReportError::OutOfScope(_))
        ));

        scope_a.unhost(&world_a);
        prop_assert!(!scope_a.hosts_world(&world_a));
        let report_a = SignedReport::sign(
            ReportTarget::HostedWorld { world_id: world_a },
            ReportReason::Abuse,
            "",
            100,
            &key,
        )
        .map_err(|err| TestCaseError::fail(format!("sign a failed: {err}")))?;
        prop_assert!(matches!(
            intake(&report_a, &scope_a, 100),
            Err(ReportError::OutOfScope(_))
        ));
    }

    #[test]
    fn report_log_is_idempotent_and_assigns_monotonic_sequences(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{1,16}",
        details in proptest::collection::vec("[a-z0-9]{1,12}", 1..=8),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut scope = HostedScope::new();
        scope
            .host(&world_id, &Records::new())
            .map_err(|err| TestCaseError::fail(format!("host failed: {err}")))?;

        let mut log = ReportLog::new();
        prop_assert!(log.is_empty());

        let mut seen_ids = std::collections::BTreeMap::new();
        let mut expected_seq = 0u64;

        for (idx, detail) in details.iter().enumerate() {
            let signed = SignedReport::sign(
                ReportTarget::HostedWorld { world_id: world_id.clone() },
                ReportReason::Impersonation,
                detail,
                1_000,
                &key,
            )
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
            let id = signed.id();
            let now_ms = 1_000u64.saturating_add(u64::try_from(idx).unwrap_or(0));

            let fact = log
                .file(signed.clone(), &scope, now_ms, None)
                .map_err(|err| TestCaseError::fail(format!("file failed: {err}")))?;

            if let Some(prev_fact) = seen_ids.get(&id) {
                prop_assert_eq!(&fact, prev_fact);
            } else {
                expected_seq += 1;
                prop_assert_eq!(fact.sequence, expected_seq);
                prop_assert_eq!(fact.received_at_ms, now_ms);
                prop_assert!(fact.report().is_ok());
                seen_ids.insert(id.clone(), fact.clone());
            }

            // Re-filing the exact same signed report immediately is a no-op.
            let dup = log
                .file(signed, &scope, now_ms.saturating_add(50), None)
                .map_err(|err| TestCaseError::fail(format!("dup file failed: {err}")))?;
            prop_assert_eq!(&dup, &fact);
            prop_assert_eq!(log.get(&id), Some(&fact));
        }

        prop_assert_eq!(log.len(), seen_ids.len());
        prop_assert_eq!(log.facts().len(), seen_ids.len());
    }
}
