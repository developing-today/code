//! Property-based tests for `id_worlds::program_gallery_admission`:
//! `ReasonClass` / `AdmissionPosture` parsing, `AdmissionConfig` trusted-key
//! validation, `TransparencyList` sequence & paging invariants, `Admission`
//! posture state machine + disk round-trip, and `SignedProgramTombstone` /
//! `TombstoneSet` authorization, equivocation, and merge commutativity
//! (`Refs #20785`).

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr as _;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_admission::{
    Admission, AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture,
    MAX_AUTHOR_TOMBSTONES, MAX_NOTE_BYTES, MAX_SIGNED_TOMBSTONE_FILE_BYTES, MAX_TOMBSTONE_BYTES,
    MAX_TOMBSTONES, MAX_TOMBSTONES_PAGE, MAX_TRANSPARENCY_PAGE, ProgramTombstone, ReasonClass,
    SignedProgramTombstone, TOMBSTONE_DOMAIN, TombstoneError, TombstoneRole, TombstoneSet,
    TransparencyEntry, TransparencyList, validate_trusted_tombstone_keys,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn signing_key_from_seed(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

fn author_hex(key: &SigningKey) -> String {
    encode_hex(&key.verifying_key().to_bytes())
}

fn hash_hex(payload: &[u8]) -> String {
    encode_hex(blake3::hash(payload).as_bytes())
}

fn reason_class_strategy() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::IllegalContent),
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
    ]
}

fn posture_strategy() -> impl Strategy<Value = AdmissionPosture> {
    prop_oneof![
        Just(AdmissionPosture::Open),
        Just(AdmissionPosture::Reviewed)
    ]
}

fn safe_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,24}"
}

fn safe_note_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,:;_-]{0,80}"
}

fn make_identity(
    author_key: &SigningKey,
    name: String,
    version: u64,
    payload: &[u8],
) -> ProgramIdentity {
    ProgramIdentity {
        author: author_hex(author_key),
        name,
        version,
        content_hash: hash_hex(payload),
    }
}

#[test]
fn admission_and_tombstone_constants_hold_expected_bounds() {
    assert_eq!(MAX_NOTE_BYTES, 500);
    assert_eq!(MAX_TRANSPARENCY_PAGE, 500);
    assert_eq!(MAX_TOMBSTONES, 4_096);
    assert_eq!(MAX_AUTHOR_TOMBSTONES, 3_584);
    assert!(MAX_TOMBSTONES > MAX_AUTHOR_TOMBSTONES);
    assert_eq!(MAX_TOMBSTONES_PAGE, 128);
    assert_eq!(MAX_TOMBSTONE_BYTES, 4_096);
    assert_eq!(MAX_SIGNED_TOMBSTONE_FILE_BYTES, 8 * 1024);
    assert_eq!(
        TOMBSTONE_DOMAIN,
        b"developing-today/id-program-tombstone/v1\0"
    );
    assert_eq!(AdmissionPosture::default(), AdmissionPosture::Open);
    assert_eq!(ReasonClass::ALL.len(), 4);
}

proptest! {
    #[test]
    fn reason_class_and_posture_parse_and_round_trip(
        reason in reason_class_strategy(),
        posture in posture_strategy(),
        bad_token in "[a-z]{12,20}",
    ) {
        let wire = reason.as_str();
        prop_assert_eq!(reason.to_string(), wire);
        prop_assert_eq!(ReasonClass::from_str(wire), Ok(reason));
        let hyphenated = wire.replace('_', "-");
        prop_assert_eq!(ReasonClass::from_str(&hyphenated), Ok(reason));

        let Ok(json) = serde_json::to_string(&reason) else {
            return Err(TestCaseError::fail("serialize ReasonClass"));
        };
        let Ok(parsed): Result<ReasonClass, _> = serde_json::from_str(&json) else {
            return Err(TestCaseError::fail("deserialize ReasonClass"));
        };
        prop_assert_eq!(parsed, reason);

        prop_assert_eq!(AdmissionPosture::from_str(posture.as_str()), Ok(posture));
        let Ok(p_json) = serde_json::to_string(&posture) else {
            return Err(TestCaseError::fail("serialize AdmissionPosture"));
        };
        let Ok(p_parsed): Result<AdmissionPosture, _> = serde_json::from_str(&p_json) else {
            return Err(TestCaseError::fail("deserialize AdmissionPosture"));
        };
        prop_assert_eq!(p_parsed, posture);

        if bad_token != "illegal_content" {
            prop_assert!(ReasonClass::from_str(&bad_token).is_err());
        }
        prop_assert!(AdmissionPosture::from_str(&bad_token).is_err());
    }

    #[test]
    fn trusted_tombstone_key_validation_accepts_valid_keys_and_rejects_malformed(
        seed in any::<[u8; 32]>(),
        bad_hex in "[g-zA-Z]{64}",
    ) {
        let key = signing_key_from_seed(seed);
        let pub_hex = author_hex(&key);
        let mut valid_set = BTreeSet::new();
        valid_set.insert(pub_hex.clone());
        prop_assert!(validate_trusted_tombstone_keys(&valid_set).is_ok());

        let cfg = AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            response_hours: BTreeMap::from([(ReasonClass::Malware, 24_u32)]),
            trusted_tombstone_keys: valid_set,
        };
        prop_assert!(cfg.validate().is_ok());

        // Uppercase or non-hex keys must be rejected.
        let mut upper_set = BTreeSet::new();
        upper_set.insert(pub_hex.to_ascii_uppercase());
        if pub_hex != pub_hex.to_ascii_uppercase() {
            prop_assert!(matches!(
                validate_trusted_tombstone_keys(&upper_set),
                Err(AdmissionError::Data(_))
            ));
        }

        let mut bad_set = BTreeSet::new();
        bad_set.insert(bad_hex);
        prop_assert!(matches!(
            validate_trusted_tombstone_keys(&bad_set),
            Err(AdmissionError::Data(_))
        ));

        // Weak identity point (all zeros except low byte = 1) must be rejected.
        let mut weak_bytes = [0_u8; 32];
        weak_bytes[0] = 1;
        let mut weak_set = BTreeSet::new();
        weak_set.insert(encode_hex(&weak_bytes));
        prop_assert!(matches!(
            validate_trusted_tombstone_keys(&weak_set),
            Err(AdmissionError::Data(_))
        ));
    }

    #[test]
    fn admission_state_machine_and_disk_round_trip(
        seed in any::<[u8; 32]>(),
        name in safe_name_strategy(),
        version in 1_u64..1_000_u64,
        payload in proptest::collection::vec(any::<u8>(), 1..64),
        reason in reason_class_strategy(),
        at1 in 1_000_u64..1_000_000_u64,
        at2 in 1_000_000_u64..2_000_000_u64,
        note in safe_note_strategy(),
    ) {
        let key = signing_key_from_seed(seed);
        let id = make_identity(&key, name, version, &payload);
        let hash = id.content_hash.clone();

        let Ok(tmp) = tempfile::tempdir() else {
            return Err(TestCaseError::fail("failed to create tempdir"));
        };
        let dir = tmp.path();

        // Start in Reviewed posture: record is pending, not listed.
        let mut admission = Admission::with_config(AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            ..AdmissionConfig::default()
        });
        prop_assert!(admission.set_config(admission.config().clone(), Some(dir)).is_ok());
        prop_assert!(admission.is_pending(&hash));
        prop_assert!(!admission.lists(&hash));
        prop_assert!(matches!(
            admission.remove(id.clone(), reason, at1, None, Some(dir)),
            Err(AdmissionError::NotListed(_))
        ));

        // Refuse pending record -> hidden, no longer pending.
        let Ok(refused_entry) = admission.refuse(
            id.clone(),
            reason,
            at1,
            Some(note.clone()),
            Some(dir),
        ) else {
            return Err(TestCaseError::fail("refuse failed"));
        };
        prop_assert_eq!(refused_entry.sequence, 1);
        prop_assert!(refused_entry.hides());
        prop_assert!(!admission.is_pending(&hash));
        prop_assert!(!admission.lists(&hash));
        prop_assert!(admission.list().hides(&hash));

        // Reinstate -> listed under either posture, reverses sequence 1.
        let Ok(reinstated) = admission.reinstate(&hash, at2, Some(note), Some(dir)) else {
            return Err(TestCaseError::fail("reinstate failed"));
        };
        prop_assert_eq!(reinstated.sequence, 2);
        prop_assert_eq!(reinstated.action, AdmissionAction::Reinstated);
        prop_assert_eq!(reinstated.reverses, Some(1));
        prop_assert_eq!(reinstated.reason, reason);
        prop_assert!(!reinstated.hides());
        prop_assert!(admission.lists(&hash));
        prop_assert!(!admission.is_pending(&hash));

        // Reinstating an already-listed record fails with NotHidden.
        prop_assert!(matches!(
            admission.reinstate(&hash, at2.saturating_add(1), None, Some(dir)),
            Err(AdmissionError::NotHidden(_))
        ));

        // Reload from disk and confirm full state parity.
        let Ok(reloaded) = Admission::load(dir) else {
            return Err(TestCaseError::fail("Admission::load failed"));
        };
        prop_assert_eq!(reloaded.config(), admission.config());
        prop_assert_eq!(reloaded.list(), admission.list());
        prop_assert!(reloaded.lists(&hash));

        // Oversized note is rejected with AdmissionError::Note.
        let oversized_note = "a".repeat(MAX_NOTE_BYTES.saturating_add(1));
        prop_assert!(matches!(
            admission.remove(
                id,
                reason,
                at2.saturating_add(2),
                Some(oversized_note),
                None,
            ),
            Err(AdmissionError::Note)
        ));
    }

    #[test]
    fn transparency_list_paging_and_sequence_validation(
        seed in any::<[u8; 32]>(),
        count in 1_usize..12_usize,
        after in 0_u64..20_u64,
        limit in 0_usize..600_usize,
    ) {
        let key = signing_key_from_seed(seed);
        let mut entries = Vec::with_capacity(count);
        for idx in 0..count {
            let seq = u64::try_from(idx).unwrap_or(u64::MAX).saturating_add(1);
            let id = make_identity(
                &key,
                format!("prog-{idx}"),
                seq,
                &seq.to_le_bytes(),
            );
            entries.push(TransparencyEntry {
                sequence: seq,
                at: seq.saturating_mul(10),
                action: AdmissionAction::Removed,
                record: id,
                reason: ReasonClass::Policy,
                reverses: None,
                note: None,
            });
        }
        let Ok(list) = TransparencyList::from_entries(entries.clone()) else {
            return Err(TestCaseError::fail("valid entries rejected"));
        };
        prop_assert_eq!(list.len(), count);
        prop_assert!(!list.is_empty());

        let page = list.page(after, limit);
        let expected_start = usize::try_from(after).unwrap_or(usize::MAX).min(count);
        let expected_len = count
            .saturating_sub(expected_start)
            .min(limit.min(MAX_TRANSPARENCY_PAGE));
        prop_assert_eq!(page.len(), expected_len);

        // Sequence gap must fail from_entries.
        if let Some(first) = entries.first_mut() {
            first.sequence = 2;
            prop_assert!(matches!(
                TransparencyList::from_entries(entries),
                Err(AdmissionError::Data(_))
            ));
        }
    }

    #[test]
    fn tombstone_signing_authorization_equivocation_and_merge_commutativity(
        author_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        payload_a in proptest::collection::vec(any::<u8>(), 1..32),
        payload_b in proptest::collection::vec(any::<u8>(), 1..32),
        name in safe_name_strategy(),
        seq_low in 1_u64..50_u64,
        seq_delta in 1_u64..50_u64,
        reason in reason_class_strategy(),
        note in safe_note_strategy(),
    ) {
        prop_assume!(author_seed != op_seed);
        let author_key = signing_key_from_seed(author_seed);
        let op_key = signing_key_from_seed(op_seed);
        let op_hex = author_hex(&op_key);
        let mut trusted = BTreeSet::new();
        trusted.insert(op_hex.clone());

        let id_a = make_identity(&author_key, name.clone(), 1, &payload_a);
        let id_b = make_identity(&author_key, format!("{name}-b"), 2, &payload_b);

        let author_tomb_low = ProgramTombstone {
            record: id_a.clone(),
            role: TombstoneRole::Author,
            issuer: author_hex(&author_key),
            seq: seq_low,
            issued_at: 100,
            reason,
            note: Some(note.clone()),
        };
        let author_tomb_high = ProgramTombstone {
            seq: seq_low.saturating_add(seq_delta),
            issued_at: 200,
            ..author_tomb_low.clone()
        };
        let author_tomb_equiv = ProgramTombstone {
            issued_at: 101,
            ..author_tomb_low.clone()
        };
        let op_tomb = ProgramTombstone {
            record: id_b.clone(),
            role: TombstoneRole::Operator,
            issuer: op_hex,
            seq: 1,
            issued_at: 150,
            reason: ReasonClass::Malware,
            note: Some(note),
        };

        let Ok(signed_low) = SignedProgramTombstone::sign(&author_tomb_low, &author_key) else {
            return Err(TestCaseError::fail("sign author_tomb_low"));
        };
        let Ok(signed_high) = SignedProgramTombstone::sign(&author_tomb_high, &author_key) else {
            return Err(TestCaseError::fail("sign author_tomb_high"));
        };
        let Ok(signed_equiv) = SignedProgramTombstone::sign(&author_tomb_equiv, &author_key) else {
            return Err(TestCaseError::fail("sign author_tomb_equiv"));
        };
        let Ok(signed_op) = SignedProgramTombstone::sign(&op_tomb, &op_key) else {
            return Err(TestCaseError::fail("sign op_tomb"));
        };

        // Operator tombstone fails closed when trusted set is empty.
        let empty_trusted = BTreeSet::new();
        prop_assert!(matches!(
            signed_op.verify_authorized(&empty_trusted),
            Err(TombstoneError::Unauthorized(_))
        ));
        prop_assert!(signed_op.verify_authorized(&trusted).is_ok());

        // Equivocation at same (content_hash, issuer, seq) with different payload fails.
        let mut eq_set = TombstoneSet::default();
        prop_assert_eq!(eq_set.apply(signed_low.clone(), &trusted), Ok(true));
        prop_assert_eq!(eq_set.apply(signed_low.clone(), &trusted), Ok(false));
        prop_assert!(matches!(
            eq_set.apply(signed_equiv, &trusted),
            Err(TombstoneError::Equivocation { .. })
        ), "expected the asserted condition to hold");

        // Author tombstone matches exact ProgramIdentity only, not a different version.
        prop_assert!(eq_set.is_identity_tombstoned(&id_a));
        let mut altered_id = id_a.clone();
        altered_id.version = altered_id.version.saturating_add(1);
        prop_assert!(!eq_set.is_identity_tombstoned(&altered_id));
        prop_assert!(eq_set.operator_tombstone_for(&id_a.content_hash).is_none());

        // Merge commutativity: (A merge B) == (B merge A) and higher seq wins.
        let mut set_left = TombstoneSet::default();
        prop_assert_eq!(set_left.apply(signed_low.clone(), &trusted), Ok(true));
        prop_assert_eq!(set_left.apply(signed_op.clone(), &trusted), Ok(true));

        let mut set_right = TombstoneSet::default();
        prop_assert_eq!(set_right.apply(signed_high.clone(), &trusted), Ok(true));

        let mut merged_lr = set_left.clone();
        prop_assert!(merged_lr.merge(&set_right, &trusted).is_ok());
        let mut merged_rl = set_right.clone();
        prop_assert!(merged_rl.merge(&set_left, &trusted).is_ok());

        prop_assert_eq!(&merged_lr, &merged_rl);
        prop_assert_eq!(merged_lr.entries_vec(), merged_rl.entries_vec());
        prop_assert!(merged_lr.operator_tombstone_for(&id_b.content_hash).is_some());
        prop_assert_eq!(merged_lr.page(0, MAX_TOMBSTONES_PAGE), merged_lr.entries_vec());
    }
}
