//! Property-based audit tests for `id_worlds::safety_appeal`.
//!
//! Exercises `SignedAppeal::sign`/`verify`/`id` cryptographic binding and
//! BLAKE3 content addressing, malformed action-hash/detail/control-char and
//! oversize-document rejection, signature/payload tampering refusal,
//! `AppealFact::appeal` id-mismatch detection, `AppealLog::load` sequence and
//! duplicate-id verification, and `deny_unknown_fields` JSON invariants.

use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_worlds::safety_appeal::{
    APPEAL_DOMAIN, APPEALS_FILE, Appeal, AppealError, AppealFact, AppealLog, MAX_APPEAL_BYTES,
    MAX_APPEAL_DETAIL_BYTES, SignedAppeal,
};
use id_worlds::safety_review_queue::QueueItems;
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn flip_first_hex_nibble(hex: &str) -> String {
    let mut chars = hex.chars();
    let replacement = match chars.next() {
        Some('0') => '1',
        Some(_) => '0',
        None => return String::new(),
    };
    let mut out = String::with_capacity(hex.len());
    out.push(replacement);
    out.push_str(chars.as_str());
    out
}

proptest! {
    #[test]
    fn signed_appeal_roundtrips_and_content_id_matches_blake3(
        key_seed in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        detail in "[a-zA-Z0-9 .,;:!?_\n\t-]{0,160}",
        filed_at_ms in any::<u64>(),
        received_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let action_hash = hex_lower(&hash_bytes);
        let expected_appellant = hex_lower(&key.verifying_key().to_bytes());

        let signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;

        prop_assert_eq!(&verified.appellant, &expected_appellant);
        prop_assert_eq!(&verified.action_hash, &action_hash);
        prop_assert_eq!(&verified.detail, &detail);
        prop_assert_eq!(verified.filed_at_ms, filed_at_ms);

        let expected_id = hex_lower(blake3::hash(signed.appeal.as_bytes()).as_bytes());
        prop_assert_eq!(signed.id(), expected_id);

        let fact = AppealFact {
            sequence: 1,
            id: signed.id(),
            received_at_ms,
            signed: signed.clone(),
        };
        let from_fact = fact
            .appeal()
            .map_err(|err| TestCaseError::fail(format!("fact.appeal failed: {err}")))?;
        prop_assert_eq!(from_fact, verified);

        let bad_fact = AppealFact {
            sequence: 1,
            id: flip_first_hex_nibble(&signed.id()),
            received_at_ms,
            signed,
        };
        prop_assert!(matches!(bad_fact.appeal(), Err(AppealError::Malformed(_))));
    }

    #[test]
    fn invalid_action_hash_oversize_detail_or_control_char_refuses(
        key_seed in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        ctrl in prop::sample::select(vec!['\0', '\x07', '\x08', '\r', '\x1b', '\x7f']),
        short_hash in "[0-9a-f]{0,62}",
        filed_at_ms in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let valid_hash = hex_lower(&hash_bytes);

        // Short / non-32-byte action hash must fail.
        let bad_hash = SignedAppeal::sign(&short_hash, "valid detail", filed_at_ms, &key);
        prop_assert!(matches!(bad_hash, Err(AppealError::Malformed(_))));

        // Uppercase hex action hash must fail (strict lower-case hex).
        let upper_hash = valid_hash.to_uppercase();
        if upper_hash != valid_hash {
            let res = SignedAppeal::sign(&upper_hash, "valid detail", filed_at_ms, &key);
            prop_assert!(matches!(res, Err(AppealError::Malformed(_))));
        }

        // Control character other than '\n' and '\t' must fail.
        let bad_detail = format!("before{ctrl}after");
        let res_ctrl = SignedAppeal::sign(&valid_hash, &bad_detail, filed_at_ms, &key);
        prop_assert!(matches!(res_ctrl, Err(AppealError::Malformed(_))));

        // Detail exceeding MAX_APPEAL_DETAIL_BYTES must fail.
        let oversize = "x".repeat(MAX_APPEAL_DETAIL_BYTES + 1);
        let res_len = SignedAppeal::sign(&valid_hash, &oversize, filed_at_ms, &key);
        prop_assert!(matches!(res_len, Err(AppealError::Malformed(_))));
    }

    #[test]
    fn tampered_signature_payload_or_oversize_doc_fails_verify(
        key_seed in any::<[u8; 32]>(),
        hash_bytes in any::<[u8; 32]>(),
        detail in "[a-zA-Z0-9 ]{1,40}",
        filed_at_ms in 1u64..=10_000_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let action_hash = hex_lower(&hash_bytes);
        let signed = SignedAppeal::sign(&action_hash, &detail, filed_at_ms, &key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        // Tampered signature must return AppealError::Signature.
        let mut bad_sig = signed.clone();
        bad_sig.signature = flip_first_hex_nibble(&signed.signature);
        prop_assert_eq!(bad_sig.verify(), Err(AppealError::Signature));

        // Tampered payload JSON must return AppealError::Signature.
        let mut tampered_payload = signed.clone();
        let mutated_appeal = Appeal {
            appellant: hex_lower(&key.verifying_key().to_bytes()),
            action_hash,
            detail: format!("{detail}!"),
            filed_at_ms,
        };
        tampered_payload.appeal = serde_json::to_string(&mutated_appeal)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        prop_assert_eq!(tampered_payload.verify(), Err(AppealError::Signature));

        // Document larger than MAX_APPEAL_BYTES must return AppealError::Malformed.
        let mut oversize = signed;
        oversize.appeal = " ".repeat(MAX_APPEAL_BYTES + 1);
        prop_assert!(matches!(oversize.verify(), Err(AppealError::Malformed(_))));
    }

    #[test]
    fn appeal_log_load_enforces_sequence_and_uniqueness_on_disk(
        key_seed in any::<[u8; 32]>(),
        hashes in prop::collection::vec(any::<[u8; 32]>(), 1..=5),
        base_ms in 1_000_000u64..=2_000_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;

        // Missing appeals.jsonl loads as an empty log.
        let empty = AppealLog::load(dir.path())
            .map_err(|err| TestCaseError::fail(format!("empty load failed: {err}")))?;
        prop_assert!(empty.is_empty());
        prop_assert_eq!(empty.len(), 0);

        // Build unique sequential facts and write them to appeals.jsonl.
        let mut facts = Vec::new();
        let mut jsonl = String::new();
        for (idx, h) in hashes.iter().enumerate() {
            let seq = u64::try_from(idx + 1)
                .map_err(|err| TestCaseError::fail(format!("seq conversion failed: {err}")))?;
            let action_hash = hex_lower(h);
            let detail = format!("appeal number {seq}");
            let signed = SignedAppeal::sign(&action_hash, &detail, base_ms + seq, &key)
                .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
            let fact = AppealFact {
                sequence: seq,
                id: signed.id(),
                received_at_ms: base_ms + seq,
                signed,
            };
            let line = serde_json::to_string(&fact)
                .map_err(|err| TestCaseError::fail(format!("serialize fact failed: {err}")))?;
            jsonl.push_str(&line);
            jsonl.push('\n');
            facts.push(fact);
        }

        let log_path = dir.path().join(APPEALS_FILE);
        std::fs::write(&log_path, &jsonl)
            .map_err(|err| TestCaseError::fail(format!("write log failed: {err}")))?;

        let loaded = AppealLog::load(dir.path())
            .map_err(|err| TestCaseError::fail(format!("valid load failed: {err}")))?;
        prop_assert_eq!(loaded.len(), facts.len());
        prop_assert_eq!(loaded.facts(), facts.as_slice());
        for fact in &facts {
            prop_assert!(loaded.holds(&fact.id));
            prop_assert_eq!(loaded.get(&fact.id), Some(fact));
        }

        // Duplicate id on next sequence must fail load with Malformed.
        let mut dup_fact = facts[0].clone();
        dup_fact.sequence = u64::try_from(facts.len() + 1)
            .map_err(|err| TestCaseError::fail(format!("dup seq failed: {err}")))?;
        let dup_line = serde_json::to_string(&dup_fact)
            .map_err(|err| TestCaseError::fail(format!("serialize dup failed: {err}")))?;
        let mut with_dup = jsonl;
        with_dup.push_str(&dup_line);
        with_dup.push('\n');
        std::fs::write(&log_path, &with_dup)
            .map_err(|err| TestCaseError::fail(format!("write dup failed: {err}")))?;
        prop_assert!(matches!(AppealLog::load(dir.path()), Err(AppealError::Malformed(_))));

        // Bad initial sequence (starting at 2) must fail load with Malformed.
        let mut bad_seq = facts[0].clone();
        bad_seq.sequence = 2;
        let bad_seq_line = serde_json::to_string(&bad_seq)
            .map_err(|err| TestCaseError::fail(format!("serialize bad_seq failed: {err}")))?;
        std::fs::write(&log_path, format!("{bad_seq_line}\n"))
            .map_err(|err| TestCaseError::fail(format!("write bad_seq failed: {err}")))?;
        prop_assert!(matches!(AppealLog::load(dir.path()), Err(AppealError::Malformed(_))));
    }
}

#[test]
fn constants_and_deny_unknown_fields_invariants() -> Result<(), Box<dyn std::error::Error>> {
    assert!(!APPEAL_DOMAIN.is_empty());
    assert_eq!(APPEAL_DOMAIN.last(), Some(&0u8));
    assert_eq!(APPEALS_FILE, "appeals.jsonl");
    assert!(MAX_APPEAL_DETAIL_BYTES < MAX_APPEAL_BYTES);

    let empty = AppealLog::new();
    assert!(empty.is_empty());
    assert!(!empty.holds("nonexistent"));

    let key = SigningKey::from_bytes(&[9u8; 32]);
    let hash = hex_lower(&[0xab; 32]);
    let signed = SignedAppeal::sign(&hash, "ok", 1_795_000_000_000, &key)?;

    let mut signed_val = serde_json::to_value(&signed)?;
    if let Some(obj) = signed_val.as_object_mut() {
        obj.insert("extra".to_owned(), serde_json::Value::Bool(true));
    }
    assert!(serde_json::from_value::<SignedAppeal>(signed_val).is_err());

    let mut appeal_val: serde_json::Value = serde_json::from_str(&signed.appeal)?;
    if let Some(obj) = appeal_val.as_object_mut() {
        obj.insert("extra".to_owned(), serde_json::Value::Bool(true));
    }
    assert!(serde_json::from_value::<Appeal>(appeal_val).is_err());
    Ok(())
}
