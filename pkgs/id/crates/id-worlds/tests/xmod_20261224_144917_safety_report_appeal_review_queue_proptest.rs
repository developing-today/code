//! Cross-module property-based tests for `safety_report`, `safety_appeal`, and
//! `safety_review_queue` (`id-worlds` audit run `20261224-144917`, pick #2 `[33c7153acc20]`).
//!
//! Covers signed safety reports and scope/skew enforcement (`safety_report`),
//! signed appeals and tamper rejection (`safety_appeal`), and moderator-gated
//! closures and deterministic queue rebuilding (`safety_review_queue`).

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{AppealError, MAX_APPEAL_DETAIL_BYTES, SignedAppeal};
use id_worlds::safety_report::{
    HostedScope, MAX_FUTURE_SKEW_MS, ReportError, ReportLog, ReportReason, ReportTarget,
    SignedReport,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, Moderators, QueueError, QueuePolicy, ReviewQueue, SignedClosure,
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

fn arb_decision() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

fn to_hex_32(bytes: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 0x0f)]));
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `SignedReport::sign` + `verify` round-trips cleanly, `ReportReason`
    /// string parsing round-trips, `SignedReport::id()` is deterministic, and
    /// signature tampering fails closed with `ReportError::Signature`.
    #[test]
    fn prop_signed_report_roundtrip_tamper_and_id_determinism(
        key_seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{3,24}",
        reason in arb_reason(),
        detail in "[A-Za-z0-9 ,._-]{0,120}",
        filed_at_ms in 1_000_000u64..10_000_000_000,
    ) {
        let parsed_reason: ReportReason = reason
            .as_str()
            .parse()
            .map_err(|err| TestCaseError::fail(format!("ReportReason parse failed: {err}")))?;
        prop_assert_eq!(parsed_reason, reason);

        let reporter = SigningKey::from_bytes(&key_seed);
        let signed = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: world_id.clone(),
            },
            reason,
            &detail,
            filed_at_ms,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("SignedReport::sign failed: {err}")))?;

        let id_a = signed.id();
        let id_b = signed.id();
        prop_assert_eq!(&id_a, &id_b);
        prop_assert_eq!(id_a.len(), 64);

        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("SignedReport::verify failed: {err}")))?;
        prop_assert_eq!(verified.reason, reason);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        // Tamper signature -> must fail with ReportError::Signature.
        let mut tampered = signed;
        let first_char = if tampered.signature.starts_with('0') { '1' } else { '0' };
        tampered.signature.replace_range(0..1, &first_char.to_string());
        prop_assert_eq!(tampered.verify(), Err(ReportError::Signature));
    }

    /// `SignedAppeal::sign` + `verify` round-trips for valid 64-hex action
    /// hashes, enforces `MAX_APPEAL_DETAIL_BYTES`, and rejects tampered signatures.
    #[test]
    fn prop_signed_appeal_roundtrip_and_tamper_rejection(
        key_seed in any::<[u8; 32]>(),
        action_bytes in any::<[u8; 32]>(),
        detail in "[A-Za-z0-9 ,._-]{1,120}",
        filed_at_ms in 1_000_000u64..10_000_000_000,
    ) {
        let appellant = SigningKey::from_bytes(&key_seed);
        let action_hash = to_hex_32(&action_bytes);

        let signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &appellant)
            .map_err(|err| TestCaseError::fail(format!("SignedAppeal::sign failed: {err}")))?;
        prop_assert_eq!(signed.id(), signed.id());

        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("SignedAppeal::verify failed: {err}")))?;
        prop_assert_eq!(verified.action_hash, action_hash);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let mut tampered = signed;
        let first_char = if tampered.signature.starts_with('a') { 'b' } else { 'a' };
        tampered.signature.replace_range(0..1, &first_char.to_string());
        prop_assert_eq!(tampered.verify(), Err(AppealError::Signature));

        let too_long = "x".repeat(MAX_APPEAL_DETAIL_BYTES + 1);
        prop_assert!(matches!(
            SignedAppeal::sign(&to_hex_32(&action_bytes), &too_long, filed_at_ms, &appellant),
            Err(AppealError::Malformed(_))
        ));
    }

    /// `ReportLog`, `ClosureLog`, and `ReviewQueue` enforce operator scope,
    /// future clock-skew bounds, moderator-only closure authority, single
    /// closure per report, and open-to-closed transition on `ReviewQueue::rebuild`.
    #[test]
    fn prop_report_closure_and_review_queue_lifecycle(
        reporter_seed in any::<[u8; 32]>(),
        mod_seed in any::<[u8; 32]>(),
        non_mod_seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{3,20}",
        reason in arb_reason(),
        decision in arb_decision(),
        now_ms in 10_000_000u64..10_000_000_000,
    ) {
        let reporter = SigningKey::from_bytes(&reporter_seed);
        let moderator = SigningKey::from_bytes(&mod_seed);
        let non_mod = SigningKey::from_bytes(&non_mod_seed);
        prop_assume!(moderator.verifying_key() != non_mod.verifying_key());

        let mut scope = HostedScope::new();
        let empty_records = Records::new();
        scope
            .host(&world_id, &empty_records)
            .map_err(|err| TestCaseError::fail(format!("HostedScope::host failed: {err}")))?;

        let mut reports = ReportLog::new();
        // Out-of-scope world is refused.
        let oos_report = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: format!("other-{world_id}"),
            },
            reason,
            "out of scope",
            now_ms,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("oos sign failed: {err}")))?;
        prop_assert!(matches!(
            reports.file(oos_report, &scope, now_ms, None),
            Err(ReportError::OutOfScope(_))
        ));

        // Future-skewed report beyond MAX_FUTURE_SKEW_MS is refused.
        let future_report = SignedReport::sign(
            ReportTarget::HostedWorld {
                world_id: world_id.clone(),
            },
            reason,
            "future",
            now_ms.saturating_add(MAX_FUTURE_SKEW_MS).saturating_add(1),
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("future sign failed: {err}")))?;
        let future_refused = matches!(
            reports.file(future_report, &scope, now_ms, None),
            Err(ReportError::FromTheFuture { .. })
        );
        prop_assert!(future_refused);

        // Valid in-scope report files cleanly and enters open queue.
        let valid_report = SignedReport::sign(
            ReportTarget::HostedWorld { world_id },
            reason,
            "valid",
            now_ms,
            &reporter,
        )
        .map_err(|err| TestCaseError::fail(format!("valid sign failed: {err}")))?;
        let fact = reports
            .file(valid_report, &scope, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("report file failed: {err}")))?;
        prop_assert_eq!(reports.len(), 1);

        let mut closures = ClosureLog::new();
        let mods = Moderators::new([moderator.verifying_key()]);
        let policy = QueuePolicy::default();

        let q_open = ReviewQueue::rebuild(&reports, &closures, &policy)
            .map_err(|err| TestCaseError::fail(format!("rebuild open failed: {err}")))?;
        prop_assert_eq!(q_open.open().len(), 1);
        prop_assert_eq!(q_open.closed().len(), 0);

        // Non-moderator closure is refused.
        let bad_closure = SignedClosure::sign(&fact.id, decision, "nope", now_ms, &non_mod)
            .map_err(|err| TestCaseError::fail(format!("bad closure sign failed: {err}")))?;
        prop_assert!(matches!(
            closures.close(bad_closure, &mods, &reports, now_ms, None),
            Err(QueueError::NotModerator(_))
        ));

        // Moderator closure succeeds once and refuses duplicate closure.
        let good_closure = SignedClosure::sign(&fact.id, decision, "handled", now_ms, &moderator)
            .map_err(|err| TestCaseError::fail(format!("good closure sign failed: {err}")))?;
        let _ = closures
            .close(good_closure.clone(), &mods, &reports, now_ms, None)
            .map_err(|err| TestCaseError::fail(format!("closure close failed: {err}")))?;
        prop_assert!(matches!(
            closures.close(good_closure, &mods, &reports, now_ms, None),
            Err(QueueError::AlreadyClosed(_))
        ));

        let q_closed = ReviewQueue::rebuild(&reports, &closures, &policy)
            .map_err(|err| TestCaseError::fail(format!("rebuild closed failed: {err}")))?;
        prop_assert_eq!(q_closed.open().len(), 0);
        prop_assert_eq!(q_closed.closed().len(), 1);
    }
}
