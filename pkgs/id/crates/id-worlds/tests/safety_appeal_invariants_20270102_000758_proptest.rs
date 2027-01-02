//! Property-based invariants for `id_worlds::safety_appeal` (Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    AppealError, AppealLog, AppealStanding, MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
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

const WORLD_ID: &str = "appeal-audit-world";

fn key_from_byte(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn hex_of(key: &SigningKey) -> String {
    encode_hex(&key.verifying_key().to_bytes())
}

struct OwnerReader;

impl ReadAuthority for OwnerReader {
    fn may_read(&self, reader: &str) -> bool {
        reader == "owner"
    }
}

struct RevokeeStanding {
    allowed_key_hex: String,
}

impl AppealStanding for RevokeeStanding {
    fn may_appeal(&self, appellant: &str, entry: &TransparencyEntry) -> bool {
        matches!(entry.action, TransparencyAction::ParticipantRevoked { .. })
            && appellant == self.allowed_key_hex
    }
}

fn build_revocation_view(
    participant_id: u64,
    now_ms: u64,
    closures: &ClosureLog,
    appeals: &AppealLog,
) -> Result<TransparencyView, String> {
    let mut journal_bytes = Vec::new();
    for entry in [
        JournalEntry::Created {
            world_id: WORLD_ID.to_owned(),
            version: MAX_JOURNAL_VERSION,
        },
        JournalEntry::Revoked {
            participant_id,
            by: Some(1),
            revoked_at: Some(now_ms.saturating_sub(1_000)),
        },
    ] {
        let encoded = serde_json::to_vec(&entry).map_err(|e| e.to_string())?;
        journal_bytes.extend(encoded);
        journal_bytes.push(b'\n');
    }
    replay_with_appeals(
        journal_bytes.as_slice(),
        closures,
        appeals,
        &ViewRequest {
            world_id: WORLD_ID,
            reader: "owner",
            limits: ViewLimits::default(),
        },
        &OwnerReader,
    )
    .map_err(|e| e.to_string())
}

fn safe_detail() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:\n\t-]{0,120}".prop_map(String::from)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn signed_appeal_round_trips_and_id_matches_blake3(
        hash_bytes in any::<[u8; 32]>(),
        detail in safe_detail(),
        filed_at_ms in any::<u64>(),
        key_seed in 1u8..=250,
    ) {
        let action_hash = encode_hex(&hash_bytes);
        let appellant = key_from_byte(key_seed);

        let Ok(signed) = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &appellant) else {
            prop_assert!(false, "valid SignedAppeal::sign failed");
            return Ok(());
        };

        let expected_id = encode_hex(blake3::hash(signed.appeal.as_bytes()).as_bytes());
        prop_assert_eq!(signed.id(), expected_id);
        prop_assert_eq!(signed.id().len(), 64);

        let Ok(verified) = signed.verify() else {
            prop_assert!(false, "SignedAppeal::verify failed");
            return Ok(());
        };
        prop_assert_eq!(verified.appellant, hex_of(&appellant));
        prop_assert_eq!(verified.action_hash, action_hash);
        prop_assert_eq!(verified.detail, detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);
    }

    #[test]
    fn signed_appeal_rejects_oversized_detail_bad_hash_and_control_chars(
        hash_bytes in any::<[u8; 32]>(),
        extra in 1usize..=64,
        ctrl_code in prop_oneof![
            Just('\x00'),
            Just('\x07'),
            Just('\x08'),
            Just('\x0b'),
            Just('\x0c'),
            Just('\x1b'),
            Just('\x7f'),
        ],
        key_seed in 1u8..=250,
    ) {
        let valid_hash = encode_hex(&hash_bytes);
        let appellant = key_from_byte(key_seed);

        let oversized = "x".repeat(MAX_APPEAL_DETAIL_BYTES.saturating_add(extra));
        prop_assert!(matches!(
            SignedAppeal::sign(&valid_hash, &oversized, 1_000, &appellant),
            Err(AppealError::Malformed(_))
        ));

        let with_ctrl = format!("reason{ctrl_code}here");
        prop_assert!(matches!(
            SignedAppeal::sign(&valid_hash, &with_ctrl, 1_000, &appellant),
            Err(AppealError::Malformed(_))
        ));

        prop_assert!(matches!(
            SignedAppeal::sign("not-a-valid-hash", "valid detail", 1_000, &appellant),
            Err(AppealError::Malformed(_))
        ));
    }

    #[test]
    fn signed_appeal_verify_rejects_tampered_signature_and_document(
        hash_bytes in any::<[u8; 32]>(),
        detail in safe_detail(),
        filed_at_ms in any::<u64>(),
        key_seed in 1u8..=250,
    ) {
        let action_hash = encode_hex(&hash_bytes);
        let appellant = key_from_byte(key_seed);

        let Ok(signed) = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &appellant) else {
            prop_assert!(false, "sign failed");
            return Ok(());
        };

        let mut bad_sig = signed.clone();
        let replacement = if bad_sig.signature.starts_with('0') { "1" } else { "0" };
        bad_sig.signature.replace_range(0..1, replacement);
        prop_assert_eq!(bad_sig.verify(), Err(AppealError::Signature));

        let mut bad_doc = signed;
        bad_doc.appeal.push(' ');
        prop_assert_eq!(bad_doc.verify(), Err(AppealError::Signature));
    }

    #[test]
    fn appeal_log_enforces_skew_standing_idempotency_and_one_open_per_action(
        now_ms in 10_000u64..10_000_000_000,
        skew_over in 1u64..60_000,
        detail_a in safe_detail(),
        detail_b in safe_detail(),
        appellant_seed in 2u8..=100,
        bystander_seed in 101u8..=200,
    ) {
        let appellant = key_from_byte(appellant_seed);
        let bystander = key_from_byte(bystander_seed);
        let standing = RevokeeStanding {
            allowed_key_hex: hex_of(&appellant),
        };
        let closures = ClosureLog::new();
        let mut appeals = AppealLog::new();

        let Ok(view) = build_revocation_view(u64::from(appellant_seed), now_ms, &closures, &appeals) else {
            prop_assert!(false, "build_revocation_view failed");
            return Ok(());
        };
        let Some(first_entry) = view.world_actions.entries.first() else {
            prop_assert!(false, "expected revocation entry in view");
            return Ok(());
        };
        let contested = first_entry.action_hash().to_owned();

        // Future skew rejection leaves log unchanged.
        let future_ts = now_ms
            .saturating_add(MAX_FUTURE_SKEW_MS)
            .saturating_add(skew_over);
        let Ok(future_appeal) = SignedAppeal::sign(&contested, &detail_a, future_ts, &appellant) else {
            prop_assert!(false, "future_appeal sign failed");
            return Ok(());
        };
        prop_assert_eq!(
            appeals.file(future_appeal, &view, &standing, &closures, now_ms, None),
            Err(AppealError::FromTheFuture {
                filed_at_ms: future_ts,
                now_ms,
            })
        );
        prop_assert!(appeals.is_empty());

        // Bystander without standing is rejected.
        let Ok(bystander_appeal) = SignedAppeal::sign(&contested, &detail_a, now_ms, &bystander) else {
            prop_assert!(false, "bystander_appeal sign failed");
            return Ok(());
        };
        prop_assert_eq!(
            appeals.file(bystander_appeal, &view, &standing, &closures, now_ms, None),
            Err(AppealError::NoStanding(hex_of(&bystander)))
        );
        prop_assert!(appeals.is_empty());

        // Unknown action hash is rejected.
        let unknown_hash = encode_hex(&[0xaa; 32]);
        if unknown_hash != contested {
            let Ok(unknown_appeal) = SignedAppeal::sign(&unknown_hash, &detail_a, now_ms, &appellant) else {
                prop_assert!(false, "unknown_appeal sign failed");
                return Ok(());
            };
            prop_assert_eq!(
                appeals.file(unknown_appeal, &view, &standing, &closures, now_ms, None),
                Err(AppealError::UnknownAction(unknown_hash))
            );
            prop_assert!(appeals.is_empty());
        }

        // Valid filing succeeds and sets sequence = 1.
        let Ok(valid_appeal) = SignedAppeal::sign(&contested, &detail_a, now_ms, &appellant) else {
            prop_assert!(false, "valid_appeal sign failed");
            return Ok(());
        };
        let Ok(fact) = appeals.file(valid_appeal.clone(), &view, &standing, &closures, now_ms, None) else {
            prop_assert!(false, "valid appeal filing failed");
            return Ok(());
        };
        prop_assert_eq!(fact.sequence, 1);
        prop_assert_eq!(appeals.len(), 1);
        prop_assert_eq!(appeals.get(&fact.id), Some(&fact));
        prop_assert!(appeals.holds(&fact.id));
        prop_assert!(fact.appeal().is_ok());

        // Idempotent re-filing returns the identical fact.
        let Ok(again) = appeals.file(valid_appeal, &view, &standing, &closures, now_ms, None) else {
            prop_assert!(false, "idempotent re-filing failed");
            return Ok(());
        };
        prop_assert_eq!(again, fact);
        prop_assert_eq!(appeals.len(), 1);

        // Second distinct appeal on the same undecided action is rejected as AlreadyOpen.
        let distinct_detail = format!("{detail_b}-second");
        if distinct_detail != detail_a {
            let Ok(second_appeal) =
                SignedAppeal::sign(&contested, &distinct_detail, now_ms, &appellant)
            else {
                prop_assert!(false, "second_appeal sign failed");
                return Ok(());
            };
            prop_assert_eq!(
                appeals.file(second_appeal, &view, &standing, &closures, now_ms, None),
                Err(AppealError::AlreadyOpen(contested))
            );
            prop_assert_eq!(appeals.len(), 1);
        }
    }
}
