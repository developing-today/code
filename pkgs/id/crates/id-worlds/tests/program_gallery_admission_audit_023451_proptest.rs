//! Property-based audit tests for `id_worlds::program_gallery_admission`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/program_gallery_admission.rs`.
//! Run: `gemini-id-worlds-audit-20261230-023451` (Refs #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_admission::{
    Admission, AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture, MAX_NOTE_BYTES,
    MAX_TOMBSTONES_PAGE, MAX_TRANSPARENCY_PAGE, ProgramTombstone, ReasonClass,
    SignedProgramTombstone, TombstoneError, TombstoneRole, TombstoneSet,
};
use id_worlds::world_session::encode_hex;
use proptest::prelude::*;

fn author_hex(key: &SigningKey) -> String {
    encode_hex(&key.verifying_key().to_bytes())
}

fn content_hash_hex(seed: &[u8]) -> String {
    encode_hex(blake3::hash(seed).as_bytes())
}

fn reason_strategy() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::IllegalContent),
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
    ]
}

fn safe_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn safe_note_strategy() -> impl Strategy<Value = Option<String>> {
    proptest::option::of("[a-zA-Z0-9 .,:;_-]{1,48}")
}

fn make_identity(
    key: &SigningKey,
    name: String,
    version: u64,
    payload_seed: &[u8],
) -> ProgramIdentity {
    ProgramIdentity {
        author: author_hex(key),
        name,
        version,
        content_hash: content_hash_hex(payload_seed),
    }
}

fn make_signed_tombstone(
    record: ProgramIdentity,
    role: TombstoneRole,
    signer: &SigningKey,
    seq: u64,
    issued_at: u64,
    reason: ReasonClass,
    note: Option<String>,
) -> Result<SignedProgramTombstone, TombstoneError> {
    let tombstone = ProgramTombstone {
        record,
        role,
        issuer: author_hex(signer),
        seq,
        issued_at,
        reason,
        note,
    };
    SignedProgramTombstone::sign(&tombstone, signer)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_admission_reviewed_posture_state_machine_approve_remove_reinstate(
        key_seed in any::<[u8; 32]>(),
        name in safe_name_strategy(),
        version in 1u64..=100u64,
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        reason in reason_strategy(),
        remove_at in 1_000u64..=1_000_000u64,
        reinstate_delta in 1u64..=10_000u64,
        remove_note in safe_note_strategy(),
        reinstate_note in safe_note_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let record = make_identity(&key, name, version, &payload);
        let hash = record.content_hash.clone();

        let cfg = AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            ..AdmissionConfig::default()
        };
        let mut admission = Admission::with_config(cfg);

        // Fresh record is pending, not listed, and cannot be removed or reinstated yet.
        prop_assert!(admission.is_pending(&hash));
        prop_assert!(!admission.lists(&hash));
        prop_assert!(matches!(
            admission.remove(record.clone(), reason, remove_at, remove_note.clone(), None),
            Err(AdmissionError::NotListed(_))
        ));
        prop_assert!(matches!(
            admission.reinstate(&hash, remove_at, reinstate_note.clone(), None),
            Err(AdmissionError::NotHidden(_))
        ));

        // Approve moves it to listed; double-approve fails as NotPending.
        prop_assert!(admission.approve(&hash, None).is_ok());
        prop_assert!(admission.lists(&hash));
        prop_assert!(!admission.is_pending(&hash));
        prop_assert!(matches!(
            admission.approve(&hash, None),
            Err(AdmissionError::NotPending(_))
        ));

        // Remove hides it and records a TransparencyEntry.
        let Ok(removed) = admission.remove(record, reason, remove_at, remove_note, None) else {
            return Err(TestCaseError::fail("remove failed on listed record"));
        };
        prop_assert_eq!(removed.action, AdmissionAction::Removed);
        prop_assert_eq!(removed.reverses, None);
        prop_assert!(!admission.lists(&hash));
        prop_assert!(admission.list().hides(&hash));

        // Reinstate reverses the removal and restores listing.
        let reinstate_at = remove_at.saturating_add(reinstate_delta);
        let Ok(reinstated) = admission.reinstate(&hash, reinstate_at, reinstate_note, None) else {
            return Err(TestCaseError::fail("reinstate failed on removed record"));
        };
        prop_assert_eq!(reinstated.action, AdmissionAction::Reinstated);
        prop_assert_eq!(reinstated.reverses, Some(removed.sequence));
        prop_assert!(admission.lists(&hash));
        prop_assert!(!admission.list().hides(&hash));
        prop_assert_eq!(admission.list().len(), 2);
    }

    #[test]
    fn prop_tombstone_set_merge_is_commutative_associative_and_idempotent(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        seed_op in any::<[u8; 32]>(),
        reason_a in reason_strategy(),
        reason_b in reason_strategy(),
        reason_op in reason_strategy(),
        issued_at in 1_000u64..=1_000_000u64,
    ) {
        prop_assume!(seed_a != seed_b && seed_a != seed_op && seed_b != seed_op);

        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let key_op = SigningKey::from_bytes(&seed_op);

        let id_a = make_identity(&key_a, "prog-a".to_owned(), 1, b"payload-a");
        let id_b = make_identity(&key_b, "prog-b".to_owned(), 2, b"payload-b");
        let id_c = make_identity(&key_a, "prog-c".to_owned(), 3, b"payload-c");
        let id_uncovered = make_identity(&key_b, "prog-open".to_owned(), 4, b"payload-open");

        let mut trusted = BTreeSet::new();
        trusted.insert(author_hex(&key_op));

        let Ok(ts_a) = make_signed_tombstone(
            id_a.clone(),
            TombstoneRole::Author,
            &key_a,
            1,
            issued_at,
            reason_a,
            None,
        ) else {
            return Err(TestCaseError::fail("sign author tombstone A failed"));
        };
        let Ok(ts_b) = make_signed_tombstone(
            id_b.clone(),
            TombstoneRole::Author,
            &key_b,
            1,
            issued_at,
            reason_b,
            None,
        ) else {
            return Err(TestCaseError::fail("sign author tombstone B failed"));
        };
        let Ok(ts_op) = make_signed_tombstone(
            id_c.clone(),
            TombstoneRole::Operator,
            &key_op,
            1,
            issued_at,
            reason_op,
            Some("operator moderation".to_owned()),
        ) else {
            return Err(TestCaseError::fail("sign operator tombstone failed"));
        };

        let mut set_a = TombstoneSet::default();
        let mut set_b = TombstoneSet::default();
        let mut set_c = TombstoneSet::default();
        prop_assert_eq!(set_a.apply(ts_a, &trusted), Ok(true));
        prop_assert_eq!(set_b.apply(ts_b, &trusted), Ok(true));
        prop_assert_eq!(set_c.apply(ts_op, &trusted), Ok(true));

        // Commutativity: A U B == B U A.
        let mut ab = set_a.clone();
        prop_assert_eq!(ab.merge(&set_b, &trusted), Ok(1));
        let mut ba = set_b.clone();
        prop_assert_eq!(ba.merge(&set_a, &trusted), Ok(1));
        prop_assert_eq!(ab.entries_vec(), ba.entries_vec());

        // Idempotency: (A U B) U (A U B) adds 0 entries.
        let ab_snapshot = ab.clone();
        prop_assert_eq!(ab.merge(&ab_snapshot, &trusted), Ok(0));
        prop_assert_eq!(ab.entries_vec(), ab_snapshot.entries_vec());

        // Associativity: (A U B) U C == A U (B U C).
        let mut ab_c = ab.clone();
        prop_assert_eq!(ab_c.merge(&set_c, &trusted), Ok(1));

        let mut bc = set_b;
        prop_assert_eq!(bc.merge(&set_c, &trusted), Ok(1));
        let mut a_bc = set_a;
        prop_assert_eq!(a_bc.merge(&bc, &trusted), Ok(2));

        prop_assert_eq!(ab_c.entries_vec(), a_bc.entries_vec());
        prop_assert_eq!(ab_c.len(), 3);
        prop_assert!(ab_c.is_identity_tombstoned(&id_a));
        prop_assert!(ab_c.is_identity_tombstoned(&id_b));
        prop_assert!(ab_c.is_identity_tombstoned(&id_c));
        prop_assert!(!ab_c.is_identity_tombstoned(&id_uncovered));
    }

    #[test]
    fn prop_tombstone_monotonic_seq_upgrade_and_stale_seq_noop(
        key_seed in any::<[u8; 32]>(),
        seq_low in 1u64..=1_000u64,
        seq_delta in 1u64..=1_000u64,
        issued_at in 1_000u64..=1_000_000u64,
        reason_first in reason_strategy(),
        reason_second in reason_strategy(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let id = make_identity(&key, "monotonic-prog".to_owned(), 1, b"mono-payload");
        let seq_high = seq_low.saturating_add(seq_delta);

        let Ok(ts_low) = make_signed_tombstone(
            id.clone(),
            TombstoneRole::Author,
            &key,
            seq_low,
            issued_at,
            reason_first,
            Some("v1".to_owned()),
        ) else {
            return Err(TestCaseError::fail("sign low seq tombstone failed"));
        };
        let Ok(ts_high) = make_signed_tombstone(
            id.clone(),
            TombstoneRole::Author,
            &key,
            seq_high,
            issued_at.saturating_add(10),
            reason_second,
            Some("v2".to_owned()),
        ) else {
            return Err(TestCaseError::fail("sign high seq tombstone failed"));
        };

        let trusted = BTreeSet::new();
        let mut set = TombstoneSet::default();
        prop_assert_eq!(set.apply(ts_low.clone(), &trusted), Ok(true));
        prop_assert_eq!(set.apply(ts_low.clone(), &trusted), Ok(false));
        prop_assert_eq!(set.apply(ts_high.clone(), &trusted), Ok(true));
        // Applying lower seq after higher seq is a stale no-op.
        prop_assert_eq!(set.apply(ts_low, &trusted), Ok(false));
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.tombstone_for_identity(&id), Some(&ts_high));
    }

    #[test]
    fn prop_tombstone_set_page_and_transparency_list_page_never_panic_and_respect_caps(
        offset in any::<usize>(),
        after in any::<u64>(),
        limit in prop_oneof![
            Just(0usize),
            1usize..=5usize,
            Just(MAX_TOMBSTONES_PAGE.saturating_add(50)),
            Just(MAX_TRANSPARENCY_PAGE.saturating_add(50)),
            Just(usize::MAX),
        ],
    ) {
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let id = make_identity(&key, "paged-prog".to_owned(), 1, b"paged-bytes");
        let trusted = BTreeSet::new();

        let mut set = TombstoneSet::default();
        if let Ok(ts) = make_signed_tombstone(
            id.clone(),
            TombstoneRole::Author,
            &key,
            1,
            5_000,
            ReasonClass::Policy,
            None,
        ) {
            let _ = set.apply(ts, &trusted);
        }

        let ts_page = set.page(offset, limit);
        prop_assert!(ts_page.len() <= limit.min(MAX_TOMBSTONES_PAGE));
        prop_assert!(ts_page.len() <= set.len());

        let mut admission = Admission::with_config(AdmissionConfig::default());
        let _ = admission.remove(id, ReasonClass::Spam, 5_000, None, None);
        let list_page = admission.list().page(after, limit);
        prop_assert!(list_page.len() <= limit.min(MAX_TRANSPARENCY_PAGE));
        prop_assert!(list_page.len() <= admission.list().len());
    }
}

#[test]
fn oversized_note_rejected_by_admission_and_tombstone_sign() {
    let key = SigningKey::from_bytes(&[11u8; 32]);
    let record = make_identity(&key, "oversize-note".to_owned(), 1, b"oversize-bytes");
    let too_long_note = "x".repeat(MAX_NOTE_BYTES.saturating_add(1));

    let mut admission = Admission::with_config(AdmissionConfig::default());
    let remove_res = admission.remove(
        record.clone(),
        ReasonClass::Policy,
        10_000,
        Some(too_long_note.clone()),
        None,
    );
    assert!(remove_res.is_err());
    assert!(admission.list().is_empty());

    let sign_res = make_signed_tombstone(
        record,
        TombstoneRole::Author,
        &key,
        1,
        10_000,
        ReasonClass::Policy,
        Some(too_long_note),
    );
    // An oversize note is its own error variant on current production:
    // check_tombstone_fields returns TombstoneError::Note for
    // note.len() > MAX_NOTE_BYTES (program_gallery_admission.rs:948-949),
    // not Invalid.
    assert!(matches!(sign_res, Err(TombstoneError::Note)));
}

#[test]
fn untrusted_operator_tombstone_rejected_by_tombstone_set() {
    let author_key = SigningKey::from_bytes(&[21u8; 32]);
    let rogue_operator = SigningKey::from_bytes(&[22u8; 32]);
    let trusted_operator = SigningKey::from_bytes(&[23u8; 32]);

    let record = make_identity(&author_key, "target-prog".to_owned(), 1, b"target-bytes");
    let mut trusted = BTreeSet::new();
    trusted.insert(author_hex(&trusted_operator));

    let signed = make_signed_tombstone(
        record.clone(),
        TombstoneRole::Operator,
        &rogue_operator,
        1,
        20_000,
        ReasonClass::Malware,
        Some("unauthorized".to_owned()),
    );
    assert!(signed.is_ok());

    if let Ok(ts) = signed {
        let mut set = TombstoneSet::default();
        assert!(matches!(
            set.apply(ts, &trusted),
            Err(TombstoneError::Unauthorized(_))
        ));
        assert!(set.is_empty());
        assert!(!set.is_identity_tombstoned(&record));
    }
}
