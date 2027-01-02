//! Property-based tests for `id_worlds::safety_appeal`.
//!
//! Union-merged (fix12b47-divergent-id-worlds-1): main's sign/verify/load
//! tests plus the divergent patch's `AppealLog::file` clock-skew/standing/
//! idempotence/single-open invariants, durable reload, and contract
//! constants (`id-worlds-safety-appeal-proptest-v1`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    APPEAL_DOMAIN, APPEALS_FILE, AppealError, AppealFact, AppealLog, AppealStanding,
    MAX_APPEAL_BYTES, MAX_APPEAL_DETAIL_BYTES, QueueDecided, SignedAppeal,
};
use id_worlds::safety_report::MAX_FUTURE_SKEW_MS;
use id_worlds::safety_review_queue::{ClosureLog, QueueItems};
use id_worlds::safety_transparency::{
    ReadAuthority, TransparencyAction, TransparencyEntry, TransparencyView, ViewLimits,
    ViewRequest, replay_with_appeals,
};
use id_worlds::world::{JournalEntry, MAX_JOURNAL_VERSION};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;
use tempfile::TempDir;

fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn arb_safe_detail() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:!?_\\-\\n\\t]{0,120}"
}

const APPEAL_NOW: u64 = 1_795_000_000_000;
const APPEAL_WORLD: &str = "appeal-proptest-world";

fn appeal_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_of(sk: &SigningKey) -> String {
    encode_hex(&sk.verifying_key().to_bytes())
}

#[derive(Debug)]
struct AllowOwner;

impl ReadAuthority for AllowOwner {
    fn may_read(&self, reader: &str) -> bool {
        reader == "owner"
    }
}

#[derive(Debug)]
struct RevokeeStanding;

impl AppealStanding for RevokeeStanding {
    fn may_appeal(&self, appellant: &str, entry: &TransparencyEntry) -> bool {
        match &entry.action {
            TransparencyAction::ParticipantRevoked { participant_id, .. } => {
                u8::try_from(*participant_id).is_ok_and(|id| hex_of(&appeal_key(id)) == appellant)
            }
            _ => false,
        }
    }
}

#[derive(Debug)]
struct DecidedSet(BTreeSet<String>);

impl QueueDecided for DecidedSet {
    fn decided(&self, id: &str) -> bool {
        self.0.contains(id)
    }
}

fn build_view(participant_id: u8) -> (TransparencyView, String) {
    let mut journal = Vec::new();
    for entry in [
        JournalEntry::Created {
            world_id: APPEAL_WORLD.to_owned(),
            version: MAX_JOURNAL_VERSION,
        },
        JournalEntry::Revoked {
            participant_id: u64::from(participant_id),
            by: Some(1),
            revoked_at: Some(APPEAL_NOW - 5_000),
        },
    ] {
        journal.extend(serde_json::to_vec(&entry).unwrap());
        journal.push(b'\n');
    }
    let closures = ClosureLog::new();
    let appeals = AppealLog::new();
    let view = replay_with_appeals(
        journal.as_slice(),
        &closures,
        &appeals,
        &ViewRequest {
            world_id: APPEAL_WORLD,
            reader: "owner",
            limits: ViewLimits::default(),
        },
        &AllowOwner,
    )
    .unwrap();
    let action_hash = view.world_actions.entries[0].action_hash().to_owned();
    (view, action_hash)
}

proptest! {
    #[test]
    fn sign_verify_id_and_fact_roundtrip(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        action_bytes in any::<[u8; 32]>(),
        detail in arb_safe_detail(),
        filed_at_ms in any::<u64>(),
        received_at_ms in any::<u64>(),
    ) {
        prop_assume!(key_seed != other_seed);
        prop_assert!(!APPEAL_DOMAIN.is_empty());
        prop_assert_eq!(APPEALS_FILE, "appeals.jsonl");
        prop_assert!(MAX_APPEAL_BYTES >= MAX_APPEAL_DETAIL_BYTES);

        let key = SigningKey::from_bytes(&key_seed);
        let action_hash = encode_hex_lower(&action_bytes);

        let signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key)
            .map_err(|e| TestCaseError::fail(format!("sign failed: {e}")))?;

        let verified = signed
            .verify()
            .map_err(|e| TestCaseError::fail(format!("verify failed: {e}")))?;
        prop_assert_eq!(verified.action_hash.as_str(), action_hash.as_str());
        prop_assert_eq!(verified.detail.as_str(), detail.as_str());
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let expected_id = encode_hex_lower(blake3::hash(signed.appeal.as_bytes()).as_bytes());
        prop_assert_eq!(signed.id(), expected_id);

        // Tampering with signature must fail verification.
        let mut tampered_sig = signed.clone();
        let flipped_first = if tampered_sig.signature.starts_with('0') { '1' } else { '0' };
        tampered_sig.signature.replace_range(0..1, &flipped_first.to_string());
        prop_assert_eq!(tampered_sig.verify(), Err(AppealError::Signature));

        // Substituting a different signer's signature must fail verification.
        let other_key = SigningKey::from_bytes(&other_seed);
        let other_signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &other_key)
            .map_err(|e| TestCaseError::fail(format!("other sign failed: {e}")))?;
        let swapped = SignedAppeal {
            appeal: signed.appeal.clone(),
            signature: other_signed.signature,
        };
        prop_assert_eq!(swapped.verify(), Err(AppealError::Signature));

        // AppealFact verifies when id matches and rejects mismatched id.
        let fact = AppealFact {
            sequence: 1,
            id: signed.id(),
            received_at_ms,
            signed: signed.clone(),
        };
        let fact_appeal = fact
            .appeal()
            .map_err(|e| TestCaseError::fail(format!("fact.appeal() failed: {e}")))?;
        prop_assert_eq!(fact_appeal, verified);

        let mut bad_fact = fact;
        bad_fact.id = "0".repeat(64);
        if bad_fact.id == signed.id() {
            bad_fact.id = "1".repeat(64);
        }
        prop_assert!(matches!(bad_fact.appeal(), Err(AppealError::Malformed(_))));
    }

    #[test]
    fn sign_rejects_invalid_hash_oversized_detail_and_control_chars(
        key_seed in any::<[u8; 32]>(),
        bad_hash in "[A-F0-9]{1,63}|[A-F]{64}|[^0-9a-f]{1,12}",
        action_bytes in any::<[u8; 32]>(),
        extra_len in 1usize..=64,
        ctrl_byte in prop_oneof![Just('\0'), Just('\x07'), Just('\x1b')],
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        prop_assert!(matches!(
            SignedAppeal::sign(&bad_hash, "valid detail", filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));

        let good_hash = encode_hex_lower(&action_bytes);
        let oversized = "a".repeat(MAX_APPEAL_DETAIL_BYTES.saturating_add(extra_len));
        prop_assert!(matches!(
            SignedAppeal::sign(&good_hash, &oversized, filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));

        let with_ctrl = format!("reason {ctrl_byte} end");
        prop_assert!(matches!(
            SignedAppeal::sign(&good_hash, &with_ctrl, filed_at_ms, &key),
            Err(AppealError::Malformed(_))
        ));
    }

    #[test]
    fn appeal_log_load_handles_empty_dir_and_rejects_corrupt_file(
        garbage in "[a-zA-Z0-9]{1,32}",
    ) {
        let dir = TempDir::new()
            .map_err(|e| TestCaseError::fail(format!("tempdir failed: {e}")))?;
        let log = AppealLog::load(dir.path())
            .map_err(|e| TestCaseError::fail(format!("empty load failed: {e}")))?;
        prop_assert!(log.is_empty());
        prop_assert_eq!(log.len(), 0);

        std::fs::write(dir.path().join(APPEALS_FILE), format!("{garbage}\n"))
            .map_err(|e| TestCaseError::fail(format!("write corrupt log failed: {e}")))?;
        prop_assert!(matches!(
            AppealLog::load(dir.path()),
            Err(AppealError::Malformed(_))
        ));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn appeal_log_enforces_clock_skew_standing_idempotence_and_single_open_limit(
        participant_id in 2u8..=100u8,
        bystander_id in 101u8..=200u8,
        detail_a in "[a-zA-Z0-9 .,-]{1,64}",
        detail_b in "[a-zA-Z0-9 .,-]{1,64}",
        extra_skew in 1u64..=10_000u64,
    ) {
        prop_assume!(detail_a != detail_b);
        let (view, action_hash) = build_view(participant_id);
        let sk_revokee = appeal_key(participant_id);
        let sk_bystander = appeal_key(bystander_id);
        let mut decided = DecidedSet(BTreeSet::new());
        let dir = tempfile::tempdir().unwrap();
        let mut log = AppealLog::new();

        // Future skew > MAX_FUTURE_SKEW_MS is refused and leaves log unchanged
        let future_appeal = SignedAppeal::sign(
            &action_hash,
            &detail_a,
            APPEAL_NOW + MAX_FUTURE_SKEW_MS + extra_skew,
            &sk_revokee,
        )
        .unwrap();
        let future_result = log.file(
            future_appeal,
            &view,
            &RevokeeStanding,
            &decided,
            APPEAL_NOW,
            Some(dir.path()),
        );
        let refused_from_future = matches!(future_result, Err(AppealError::FromTheFuture { .. }));
        prop_assert!(refused_from_future);
        prop_assert!(log.is_empty());

        // Unknown action hash is refused
        let unknown_hash = encode_hex(&[0xaa; 32]);
        if unknown_hash != action_hash {
            let unknown_appeal =
                SignedAppeal::sign(&unknown_hash, &detail_a, APPEAL_NOW, &sk_revokee).unwrap();
            prop_assert!(matches!(
                log.file(unknown_appeal, &view, &RevokeeStanding, &decided, APPEAL_NOW, Some(dir.path())),
                Err(AppealError::UnknownAction(_))
            ));
        }

        // Bystander without standing is refused
        let bystander_appeal =
            SignedAppeal::sign(&action_hash, &detail_a, APPEAL_NOW, &sk_bystander).unwrap();
        prop_assert!(matches!(
            log.file(bystander_appeal, &view, &RevokeeStanding, &decided, APPEAL_NOW, Some(dir.path())),
            Err(AppealError::NoStanding(_))
        ));
        prop_assert!(log.is_empty());

        // Valid appeal succeeds, persists, and is idempotent on exact replay
        let first = SignedAppeal::sign(&action_hash, &detail_a, APPEAL_NOW, &sk_revokee).unwrap();
        let fact1 = log
            .file(first.clone(), &view, &RevokeeStanding, &decided, APPEAL_NOW, Some(dir.path()))
            .unwrap();
        prop_assert_eq!(fact1.sequence, 1);
        prop_assert!(log.holds(&fact1.id));
        let replay = log
            .file(first, &view, &RevokeeStanding, &decided, APPEAL_NOW + 1, Some(dir.path()))
            .unwrap();
        prop_assert_eq!(replay, fact1.clone());
        prop_assert_eq!(log.len(), 1);

        // Second distinct appeal by same appellant while first is undecided is refused
        let second = SignedAppeal::sign(&action_hash, &detail_b, APPEAL_NOW + 2, &sk_revokee).unwrap();
        prop_assert_eq!(
            log.file(second.clone(), &view, &RevokeeStanding, &decided, APPEAL_NOW + 2, Some(dir.path())),
            Err(AppealError::AlreadyOpen(action_hash.clone()))
        );

        // Once first appeal is decided, a second appeal is accepted at sequence 2
        decided.0.insert(fact1.id.clone());
        let fact2 = log
            .file(second, &view, &RevokeeStanding, &decided, APPEAL_NOW + 3, Some(dir.path()))
            .unwrap();
        prop_assert_eq!(fact2.sequence, 2);
        prop_assert_eq!(log.len(), 2);

        // Durable reload from disk matches in-memory log exactly
        let reloaded = AppealLog::load(dir.path()).unwrap();
        prop_assert_eq!(reloaded, log);
    }
}

#[test]
fn safety_appeal_constants_match_contract() {
    assert_eq!(APPEAL_DOMAIN, b"developing-today/id-safety-appeal/v1\0");
    assert_eq!(APPEALS_FILE, "appeals.jsonl");
    assert_eq!(MAX_APPEAL_DETAIL_BYTES, 2000);
    assert_eq!(MAX_APPEAL_BYTES, 8 * 1024);
}
