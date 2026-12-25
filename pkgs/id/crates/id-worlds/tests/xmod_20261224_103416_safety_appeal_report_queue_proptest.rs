//! Cross-module property-based tests for `safety_appeal`, `safety_report`,
//! and `safety_review_queue` (`id-worlds` audit batch `20261224-103416`).

use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    APPEAL_DOMAIN, AppealError, AppealLog, MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
};
use id_worlds::safety_report::{
    MAX_DETAIL_BYTES, ReportError, ReportLog, ReportReason, ReportTarget, SignedReport,
};
use id_worlds::safety_review_queue::{
    ClosureDecision, ClosureLog, MAX_CLOSURE_NOTE_BYTES, ModeratorAuthority, Moderators,
    QueueError, QueuePolicy, ReviewQueue, SignedClosure,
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

fn arb_decision() -> impl Strategy<Value = ClosureDecision> {
    prop_oneof![
        Just(ClosureDecision::Actioned),
        Just(ClosureDecision::NoAction),
        Just(ClosureDecision::Duplicate),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `ReportReason` wire strings round-trip bijectively through `Display`/`FromStr`,
    /// and `SignedReport` verifies cleanly, computes deterministic IDs, rejects
    /// tampered signatures, and enforces `MAX_DETAIL_BYTES`.
    #[test]
    fn prop_safety_report_signing_verification_and_bounds(
        secret in prop::array::uniform32(any::<u8>()),
        reason in arb_reason(),
        world_id in "[a-z0-9_-]{1,24}",
        detail in "[a-zA-Z0-9 .,_-]{0,128}",
        filed_at_ms in 1_000u64..=10_000_000_000u64,
    ) {
        let wire = reason.as_str();
        prop_assert_eq!(format!("{reason}"), wire);
        let parsed = ReportReason::from_str(wire)
            .map_err(|err| TestCaseError::fail(format!("ReportReason parse failed: {err}")))?;
        prop_assert_eq!(parsed, reason);
        prop_assert!(ReportReason::from_str("unknown-reason-xyz").is_err());

        let signer = SigningKey::from_bytes(&secret);
        let target = ReportTarget::HostedWorld {
            world_id: world_id.clone(),
        };
        let signed = SignedReport::sign(target.clone(), reason, &detail, filed_at_ms, &signer)
            .map_err(|err| TestCaseError::fail(format!("SignedReport::sign failed: {err}")))?;
        let id1 = signed.id();
        let id2 = signed.id();
        prop_assert_eq!(id1, id2);

        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("SignedReport::verify failed: {err}")))?;
        prop_assert_eq!(verified.target, target.clone());
        prop_assert_eq!(verified.reason, reason);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        // Tampering with signature bytes must fail verification.
        let mut tampered = signed;
        let flipped = if tampered.signature.starts_with('0') { '1' } else { '0' };
        tampered.signature.replace_range(0..1, &flipped.to_string());
        prop_assert!(matches!(tampered.verify(), Err(ReportError::Signature)));

        // Overlong detail must fail at sign time.
        let too_long = "x".repeat(MAX_DETAIL_BYTES.saturating_add(1));
        prop_assert!(matches!(
            SignedReport::sign(target, reason, &too_long, filed_at_ms, &signer),
            Err(ReportError::Malformed(_))
        ));
    }

    /// `SignedAppeal` verifies cleanly, computes deterministic IDs, rejects tampered
    /// signatures, and enforces `MAX_APPEAL_DETAIL_BYTES`.
    #[test]
    fn prop_safety_appeal_signing_verification_and_bounds(
        secret in prop::array::uniform32(any::<u8>()),
        action_hash in "[0-9a-f]{64}",
        detail in "[a-zA-Z0-9 .,_-]{1,128}",
        filed_at_ms in 1_000u64..=10_000_000_000u64,
    ) {
        prop_assert!(!APPEAL_DOMAIN.is_empty());
        let signer = SigningKey::from_bytes(&secret);
        let signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &signer)
            .map_err(|err| TestCaseError::fail(format!("SignedAppeal::sign failed: {err}")))?;
        prop_assert_eq!(signed.id(), signed.id());

        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("SignedAppeal::verify failed: {err}")))?;
        prop_assert_eq!(verified.action_hash, action_hash.clone());
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let mut tampered = signed;
        let flipped = if tampered.signature.starts_with('0') { '1' } else { '0' };
        tampered.signature.replace_range(0..1, &flipped.to_string());
        prop_assert!(matches!(tampered.verify(), Err(AppealError::Signature)));

        let too_long = "a".repeat(MAX_APPEAL_DETAIL_BYTES.saturating_add(1));
        prop_assert!(matches!(
            SignedAppeal::sign(&action_hash, &too_long, filed_at_ms, &signer),
            Err(AppealError::Malformed(_))
        ));
    }

    /// `SignedClosure`, `Moderators`, `QueuePolicy`, and `ReviewQueue` enforce
    /// signature integrity, note length bounds, moderator membership, and empty-log
    /// rebuild consistency across reports and appeals.
    #[test]
    fn prop_safety_review_queue_closure_and_policy_invariants(
        mod_secret in prop::array::uniform32(any::<u8>()),
        other_secret in prop::array::uniform32(any::<u8>()),
        report_id in "[0-9a-f]{64}",
        decision in arb_decision(),
        note in "[a-zA-Z0-9 .,_-]{0,128}",
        decided_at_ms in 1_000u64..=10_000_000_000u64,
    ) {
        let mod_key = SigningKey::from_bytes(&mod_secret);
        let other_key = SigningKey::from_bytes(&other_secret);
        let mod_vk = mod_key.verifying_key();
        let other_vk = other_key.verifying_key();

        let moderators = Moderators::new([mod_vk]);
        let mod_hex: String = mod_vk.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
        prop_assert!(moderators.is_moderator(&mod_hex));
        if other_vk != mod_vk {
            let other_hex: String = other_vk.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
            prop_assert!(!moderators.is_moderator(&other_hex));
        }

        let signed = SignedClosure::sign(&report_id, decision, &note, decided_at_ms, &mod_key)
            .map_err(|err| TestCaseError::fail(format!("SignedClosure::sign failed: {err}")))?;
        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("SignedClosure::verify failed: {err}")))?;
        prop_assert_eq!(verified.report_id, report_id.clone());
        prop_assert_eq!(verified.decision, decision);
        prop_assert_eq!(verified.note, note);
        prop_assert_eq!(verified.decided_at_ms, decided_at_ms);

        let mut tampered = signed;
        let flipped = if tampered.signature.starts_with('0') { '1' } else { '0' };
        tampered.signature.replace_range(0..1, &flipped.to_string());
        prop_assert!(matches!(tampered.verify(), Err(QueueError::Signature)));

        let too_long = "n".repeat(MAX_CLOSURE_NOTE_BYTES.saturating_add(1));
        prop_assert!(matches!(
            SignedClosure::sign(&report_id, decision, &too_long, decided_at_ms, &mod_key),
            Err(QueueError::Malformed(_))
        ));

        let policy = QueuePolicy::default();
        let json = serde_json::to_string(&policy)
            .map_err(|err| TestCaseError::fail(format!("QueuePolicy serialize failed: {err}")))?;
        let decoded: QueuePolicy = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("QueuePolicy deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, policy.clone());

        let reports = ReportLog::new();
        let appeals = AppealLog::new();
        let closures = ClosureLog::new();
        let queue = ReviewQueue::rebuild_with_appeals(&reports, &appeals, &closures, &policy)
            .map_err(|err| TestCaseError::fail(format!("ReviewQueue rebuild failed: {err}")))?;
        prop_assert!(queue.open().is_empty());
        prop_assert!(queue.closed().is_empty());
        prop_assert!(queue.open_appeals().is_empty());
        prop_assert!(queue.closed_appeals().is_empty());
    }
}
