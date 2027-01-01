//! Property-based tests for [`id_worlds::safety_report`] reason parsing,
//! signed report bounds/verification, tamper detection, and intake skew/scope checks.
//!
//! Refs #20785.

use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{
    HostedScope, MAX_DETAIL_BYTES, MAX_FUTURE_SKEW_MS, MAX_WORLD_ID_BYTES, ReportError,
    ReportReason, ReportTarget, SignedReport, intake,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

proptest! {
    #[test]
    fn report_reason_display_from_str_and_json_round_trip(
        reason in arb_reason(),
        unknown in "[a-z_]{1,24}",
    ) {
        let wire = reason.as_str();
        prop_assert_eq!(reason.to_string(), wire);
        prop_assert_eq!(ReportReason::from_str(wire), Ok(reason));

        match serde_json::to_string(&reason) {
            Ok(json) => {
                let expected_json = format!("\"{wire}\"");
                prop_assert_eq!(json.as_str(), expected_json.as_str());
                match serde_json::from_str::<ReportReason>(&json) {
                    Ok(parsed) => prop_assert_eq!(parsed, reason),
                    Err(err) => prop_assert!(false, "ReportReason JSON round-trip failed: {err}"),
                }
            }
            Err(err) => prop_assert!(false, "ReportReason serialize failed: {err}"),
        }

        if !matches!(unknown.as_str(), "spam" | "abuse" | "impersonation" | "other") {
            prop_assert!(matches!(
                ReportReason::from_str(&unknown),
                Err(ReportError::Malformed(_))
            ));
        }
    }

    #[test]
    fn signed_report_verifies_round_trip_and_rejects_bounds_and_tampering(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{1,32}",
        reason in arb_reason(),
        detail in "[a-zA-Z0-9 .,-]{0,128}",
        filed_at_ms in 0u64..=1_000_000_000_000u64,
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

        let id1 = signed.id();
        let id2 = signed.id();
        prop_assert_eq!(id1, id2);

        match signed.verify() {
            Ok(verified) => {
                prop_assert_eq!(verified.target, target);
                prop_assert_eq!(verified.reason, reason);
                prop_assert_eq!(verified.detail, detail);
                prop_assert_eq!(verified.filed_at_ms, filed_at_ms);
            }
            Err(err) => prop_assert!(false, "freshly signed report failed verify: {err}"),
        }

        // Tampering with signed JSON body invalidates signature.
        let mut tampered = signed.clone();
        tampered.report.push(' ');
        prop_assert_eq!(tampered.verify(), Err(ReportError::Signature));

        // Oversized detail is rejected before signing.
        let oversized_detail = "x".repeat(MAX_DETAIL_BYTES + 1);
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id },
                reason,
                &oversized_detail,
                filed_at_ms,
                &key
            ),
            Err(ReportError::Malformed(_))
        ), "expected Malformed for oversized detail");

        // Empty or oversized world_id is rejected before signing.
        let oversized_world = "w".repeat(MAX_WORLD_ID_BYTES + 1);
        for bad_world in ["", oversized_world.as_str()] {
            prop_assert!(matches!(
                SignedReport::sign(
                    ReportTarget::HostedWorld {
                        world_id: bad_world.to_owned(),
                    },
                    reason,
                    "",
                    filed_at_ms,
                    &key
                ),
                Err(ReportError::Malformed(_))
            ), "expected Malformed for invalid world_id");
        }
    }

    #[test]
    fn intake_enforces_hosted_scope_and_future_skew_window(
        seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{1,24}",
        other_world in "[a-z0-9_-]{1,24}",
        reason in arb_reason(),
        now_ms in 10_000_000u64..=1_000_000_000_000u64,
        extra_skew in 1u64..=10_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut scope = HostedScope::new();
        let records = Records::new();
        prop_assert!(scope.host(&world_id, &records).is_ok());

        // Within skew window and hosted -> Ok.
        let in_window = match SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: world_id.clone(),
            },
            reason,
            "within window",
            now_ms + MAX_FUTURE_SKEW_MS,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(intake(&in_window, &scope, now_ms).is_ok());

        // Beyond MAX_FUTURE_SKEW_MS -> Err(FromTheFuture).
        let future_ms = now_ms + MAX_FUTURE_SKEW_MS + extra_skew;
        let from_future = match SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: world_id.clone(),
            },
            reason,
            "too far ahead",
            future_ms,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            intake(&from_future, &scope, now_ms),
            Err(ReportError::FromTheFuture {
                filed_at_ms: future_ms,
                now_ms,
            })
        );

        // Unhosted world -> Err(OutOfScope).
        if other_world != world_id {
            let unhosted = match SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: other_world,
                },
                reason,
                "out of scope",
                now_ms,
                &key,
            ) {
                Ok(s) => s,
                Err(err) => {
                    prop_assert!(false, "sign failed: {err}");
                    return Ok(());
                }
            };
            prop_assert!(matches!(
                intake(&unhosted, &scope, now_ms),
                Err(ReportError::OutOfScope(_))
            ));
        }
    }
}
