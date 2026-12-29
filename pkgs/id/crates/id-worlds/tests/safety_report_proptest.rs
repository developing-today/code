//! Property-based tests for `id_worlds::safety_report` signing, verification,
//! reason parsing, and bounds enforcement (`src/safety_report.rs`, Refs #20785).

use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{
    MAX_DETAIL_BYTES, MAX_WORLD_ID_BYTES, ReportError, ReportReason, ReportTarget, SignedReport,
};
use proptest::prelude::*;

fn arb_reason() -> impl Strategy<Value = ReportReason> {
    prop_oneof![
        Just(ReportReason::Spam),
        Just(ReportReason::Abuse),
        Just(ReportReason::Impersonation),
        Just(ReportReason::Other),
    ]
}

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._:/-]{1,48}".prop_map(String::from)
}

fn arb_hex32() -> impl Strategy<Value = String> {
    prop::array::uniform32(any::<u8>()).prop_map(|bytes| {
        let mut out = String::with_capacity(64);
        for b in bytes {
            use std::fmt::Write as _;
            let _ = write!(out, "{b:02x}");
        }
        out
    })
}

fn arb_detail() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:!?/_\t\n-]{0,160}".prop_map(String::from)
}

fn arb_target() -> impl Strategy<Value = ReportTarget> {
    prop_oneof![
        arb_hex32().prop_map(|content_hash| ReportTarget::ListedProgram { content_hash }),
        arb_world_id().prop_map(|world_id| ReportTarget::HostedWorld { world_id }),
    ]
}

proptest! {
    #[test]
    fn report_reason_display_from_str_and_serde_roundtrip(reason in arb_reason()) {
        let s = reason.as_str();
        prop_assert_eq!(reason.to_string(), s);
        prop_assert_eq!(ReportReason::from_str(s), Ok(reason));

        let json = match serde_json::to_string(&reason) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: ReportReason = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, reason);
    }

    #[test]
    fn report_reason_from_str_rejects_unknown_tokens(bad in "[0-9][a-z0-9_]{1,16}") {
        prop_assert!(matches!(ReportReason::from_str(&bad), Err(ReportError::Malformed(_))));
    }

    #[test]
    fn signed_report_roundtrip_id_determinism_and_tamper_detection(
        secret in prop::array::uniform32(any::<u8>()),
        target in arb_target(),
        reason in arb_reason(),
        detail in arb_detail(),
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let signed = match SignedReport::sign(target.clone(), reason, &detail, filed_at_ms, &key) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };

        let id1 = signed.id();
        let id2 = signed.id();
        prop_assert_eq!(id1.clone(), id2);
        prop_assert_eq!(id1.len(), 64);
        prop_assert!(id1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));

        let verified = match signed.verify() {
            Ok(r) => r,
            Err(err) => return Err(TestCaseError::fail(format!("verify failed: {err}"))),
        };
        prop_assert_eq!(verified.target, target);
        prop_assert_eq!(verified.reason, reason);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        // Tampering with the signature must fail with ReportError::Signature.
        let mut bad_sig = signed.clone();
        let mut sig_bytes = bad_sig.signature.into_bytes();
        if let Some(first) = sig_bytes.first_mut() {
            *first = if *first == b'0' { b'1' } else { b'0' };
        }
        bad_sig.signature = match String::from_utf8(sig_bytes) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("utf8 failed: {err}"))),
        };
        prop_assert_eq!(bad_sig.verify(), Err(ReportError::Signature));

        // Tampering with the signed JSON payload must fail verification.
        let mut bad_body = signed;
        bad_body.report.push(' ');
        prop_assert_eq!(bad_body.verify(), Err(ReportError::Signature));
    }

    #[test]
    fn signed_report_enforces_world_id_hash_and_detail_bounds(
        secret in prop::array::uniform32(any::<u8>()),
        reason in arb_reason(),
        filed_at_ms in any::<u64>(),
        bad_ctrl in prop_oneof![Just('\x00'), Just('\x07'), Just('\x1b'), Just('\x7f')],
    ) {
        let key = SigningKey::from_bytes(&secret);

        // Empty world_id rejected.
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: String::new(),
                },
                reason,
                "",
                filed_at_ms,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ), "expected the asserted condition to hold");

        // Oversized world_id rejected.
        let long_world = "a".repeat(MAX_WORLD_ID_BYTES + 1);
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: long_world,
                },
                reason,
                "",
                filed_at_ms,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ), "expected the asserted condition to hold");

        // Control char in detail rejected.
        let ctrl_detail = format!("ok{bad_ctrl}bad");
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-1".to_owned(),
                },
                reason,
                &ctrl_detail,
                filed_at_ms,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ), "expected the asserted condition to hold");

        // Oversized detail rejected.
        let long_detail = "x".repeat(MAX_DETAIL_BYTES + 1);
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: "world-1".to_owned(),
                },
                reason,
                &long_detail,
                filed_at_ms,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ), "expected the asserted condition to hold");

        // Non-hex ListedProgram content_hash rejected.
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::ListedProgram {
                    content_hash: "not-hex".to_owned(),
                },
                reason,
                "",
                filed_at_ms,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ), "expected the asserted condition to hold");
    }

    #[test]
    fn report_target_display_and_serde_roundtrip(target in arb_target()) {
        prop_assert!(!target.to_string().is_empty());

        let json = match serde_json::to_string(&target) {
            Ok(j) => j,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: ReportTarget = match serde_json::from_str(&json) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, target);
    }
}
