//! Property-based tests for `id_worlds::safety_report` scope membership,
//! future-skew intake bounds, idempotent log deduplication, and fact tamper
//! detection (`src/safety_report.rs`, Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::safety_report::{
    HostedScope, MAX_DETAIL_BYTES, MAX_FUTURE_SKEW_MS, MAX_WORLD_ID_BYTES, OperatorScope,
    ReportError, ReportFact, ReportLog, ReportReason, ReportTarget, SignedReport, intake,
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

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._:/-]{0,31}".prop_map(String::from)
}

fn arb_detail() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:!?/_\t\n-]{0,120}".prop_map(String::from)
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let first = match chars.next() {
        Some('0') => '1',
        Some(_) => '0',
        None => '0',
    };
    let mut out = String::with_capacity(hex.len());
    out.push(first);
    out.extend(chars);
    out
}

proptest! {
    #[test]
    fn hosted_scope_host_unhost_and_tuple_union_invariants(
        world_a in arb_world_id(),
        world_b in arb_world_id(),
    ) {
        prop_assume!(world_a != world_b);
        let empty_records = Records::new();

        let mut scope_a = HostedScope::new();
        let mut scope_b = HostedScope::new();

        prop_assert!(!scope_a.hosts_world(&world_a));
        prop_assert_eq!(scope_a.host(&world_a, &empty_records), Ok(()));
        prop_assert_eq!(scope_b.host(&world_b, &empty_records), Ok(()));

        let target_a = ReportTarget::HostedWorld { world_id: world_a.clone() };
        let target_b = ReportTarget::HostedWorld { world_id: world_b.clone() };

        prop_assert!(scope_a.covers(&target_a));
        prop_assert!(!scope_a.covers(&target_b));

        // Tuple union covers both sides without mutating either operand.
        let combined = (&scope_a, &scope_b);
        prop_assert!(combined.covers(&target_a));
        prop_assert!(combined.covers(&target_b));

        // Unhosting removes coverage cleanly.
        scope_a.unhost(&world_a);
        prop_assert!(!scope_a.hosts_world(&world_a));
        prop_assert!(!scope_a.covers(&target_a));
        prop_assert_eq!(scope_a.worlds().count(), 0);
    }

    #[test]
    fn intake_future_skew_boundary_and_out_of_scope_rejection(
        seed in prop::array::uniform32(any::<u8>()),
        hosted_world in arb_world_id(),
        unhosted_world in arb_world_id(),
        reason in arb_reason(),
        detail in arb_detail(),
        now_ms in 0u64..(u64::MAX - MAX_FUTURE_SKEW_MS - 1_000),
        extra_skew in 1u64..1_000,
    ) {
        prop_assume!(hosted_world != unhosted_world);
        let key = SigningKey::from_bytes(&seed);
        let mut scope = HostedScope::new();
        prop_assert_eq!(scope.host(&hosted_world, &Records::new()), Ok(()));

        // Exactly at the maximum allowed future skew is accepted.
        let at_limit = now_ms.saturating_add(MAX_FUTURE_SKEW_MS);
        let signed_ok = match SignedReport::sign(
            ReportTarget::HostedWorld { world_id: hosted_world.clone() },
            reason,
            &detail,
            at_limit,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        let accepted = intake(&signed_ok, &scope, now_ms);
        prop_assert!(accepted.is_ok());

        // Strictly past the future skew ceiling is rejected with FromTheFuture.
        let too_far = at_limit.saturating_add(extra_skew);
        let signed_future = match SignedReport::sign(
            ReportTarget::HostedWorld { world_id: hosted_world },
            reason,
            &detail,
            too_far,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        prop_assert_eq!(
            intake(&signed_future, &scope, now_ms),
            Err(ReportError::FromTheFuture {
                filed_at_ms: too_far,
                now_ms,
            })
        );

        // Valid signature + valid timestamp for an unhosted world is OutOfScope.
        let signed_out = match SignedReport::sign(
            ReportTarget::HostedWorld { world_id: unhosted_world },
            reason,
            &detail,
            now_ms,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        prop_assert!(matches!(
            intake(&signed_out, &scope, now_ms),
            Err(ReportError::OutOfScope(_))
        ), "expected the asserted error variant");;
    }

    #[test]
    fn report_log_idempotent_dedupe_and_sequence_monotonicity(
        seed in prop::array::uniform32(any::<u8>()),
        world_id in arb_world_id(),
        details in prop::collection::vec(arb_detail(), 1..6),
        base_ms in 1_000u64..1_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let mut scope = HostedScope::new();
        prop_assert_eq!(scope.host(&world_id, &Records::new()), Ok(()));

        let mut log = ReportLog::new();
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        let mut filed_pairs = Vec::new();
        for (idx, detail) in details.iter().enumerate() {
            let offset = u64::try_from(idx).unwrap_or(0);
            let ts = base_ms.saturating_add(offset);
            let signed = match SignedReport::sign(
                ReportTarget::HostedWorld { world_id: world_id.clone() },
                ReportReason::Spam,
                detail,
                ts,
                &key,
            ) {
                Ok(s) => s,
                Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
            };
            let fact = match log.file(signed.clone(), &scope, ts, None) {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("file failed: {err}"))),
            };
            filed_pairs.push((signed, fact));
        }

        // Sequences are strictly 1..=len and lookup by id is exact.
        let count = log.len();
        prop_assert!(!log.is_empty());
        for (pos, fact) in log.facts().iter().enumerate() {
            let expected_seq = u64::try_from(pos).unwrap_or(0).saturating_add(1);
            prop_assert_eq!(fact.sequence, expected_seq);
            prop_assert_eq!(log.get(&fact.id), Some(fact));
            prop_assert!(fact.report().is_ok());
        }

        // Re-filing any previously accepted report at a later timestamp is idempotent.
        for (signed, original_fact) in &filed_pairs {
            let later_ms = original_fact.received_at_ms.saturating_add(5_000);
            let refact = match log.file(signed.clone(), &scope, later_ms, None) {
                Ok(f) => f,
                Err(err) => return Err(TestCaseError::fail(format!("re-file failed: {err}"))),
            };
            prop_assert_eq!(&refact, original_fact);
            prop_assert_eq!(log.len(), count);
        }
    }

    #[test]
    fn report_fact_tampered_id_and_signature_rejected(
        seed in prop::array::uniform32(any::<u8>()),
        world_id in arb_world_id(),
        reason in arb_reason(),
        detail in arb_detail(),
        now_ms in 1u64..1_000_000_000,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let signed = match SignedReport::sign(
            ReportTarget::HostedWorld { world_id },
            reason,
            &detail,
            now_ms,
            &key,
        ) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("sign failed: {err}"))),
        };
        let valid_id = signed.id();

        let bad_id_fact = ReportFact {
            sequence: 1,
            id: flip_first_hex_nibble(&valid_id),
            received_at_ms: now_ms,
            signed: signed.clone(),
        };
        prop_assert!(matches!(bad_id_fact.report(), Err(ReportError::Malformed(_))), "expected the asserted error variant");;

        let mut bad_sig = signed;
        bad_sig.signature = flip_first_hex_nibble(&bad_sig.signature);
        let bad_sig_fact = ReportFact {
            sequence: 1,
            id: bad_sig.id(),
            received_at_ms: now_ms,
            signed: bad_sig,
        };
        prop_assert_eq!(bad_sig_fact.report(), Err(ReportError::Signature));
    }

    #[test]
    fn signed_report_rejects_oversized_and_control_char_inputs(
        seed in prop::array::uniform32(any::<u8>()),
        world_id in arb_world_id(),
        ctrl_byte in prop_oneof![Just('\x00'), Just('\x07'), Just('\x1b'), Just('\x7f')],
    ) {
        let key = SigningKey::from_bytes(&seed);

        let oversized_detail = "a".repeat(MAX_DETAIL_BYTES.saturating_add(1));
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id: world_id.clone() },
                ReportReason::Other,
                &oversized_detail,
                100,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ), "expected the asserted error variant");;

        let ctrl_detail = format!("ok{ctrl_byte}bad");
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id },
                ReportReason::Other,
                &ctrl_detail,
                100,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ), "expected the asserted error variant");;

        let oversized_world = "w".repeat(MAX_WORLD_ID_BYTES.saturating_add(1));
        prop_assert!(matches!(
            SignedReport::sign(
                ReportTarget::HostedWorld { world_id: oversized_world },
                ReportReason::Abuse,
                "valid",
                100,
                &key,
            ),
            Err(ReportError::Malformed(_))
        ), "expected the asserted error variant");;
    }
}
