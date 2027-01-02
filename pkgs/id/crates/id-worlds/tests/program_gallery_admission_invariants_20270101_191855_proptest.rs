#![forbid(unsafe_code)]
//! Property-based invariants for `id_worlds::program_gallery_admission` (Wave 208).
//!
//! Covers wire round-trips (`ReasonClass`, `AdmissionPosture`), `AdmissionConfig`
//! Ed25519 key validation, `Admission` & `TransparencyList` state transitions and
//! paging, and `SignedProgramTombstone` / `TombstoneSet` verification,
//! equivocation detection, commutativity, and operator-vs-author precedence.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_admission::{
    Admission, AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture,
    MAX_NOTE_BYTES, MAX_TRANSPARENCY_PAGE, ProgramTombstone, ReasonClass, SignedProgramTombstone,
    TombstoneError, TombstoneRole, TombstoneSet, TransparencyList,
};
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn identity_for(author_seed: [u8; 32], content_seed: [u8; 32], version: u64) -> (SigningKey, ProgramIdentity) {
    let signing_key = SigningKey::from_bytes(&author_seed);
    let author = hex_lower(&signing_key.verifying_key().to_bytes());
    let content_hash = hex_lower(&content_seed);
    let identity = ProgramIdentity {
        author,
        name: "demo-program".to_owned(),
        version,
        content_hash,
    };
    (signing_key, identity)
}

fn reason_strategy() -> impl Strategy<Value = ReasonClass> {
    prop_oneof![
        Just(ReasonClass::IllegalContent),
        Just(ReasonClass::Malware),
        Just(ReasonClass::Spam),
        Just(ReasonClass::Policy),
    ]
}

fn safe_note_strategy() -> impl Strategy<Value = Option<String>> {
    prop_oneof![
        Just(None),
        "[a-zA-Z0-9 .,_-]{1,80}".prop_map(Some),
    ]
}

proptest! {
    #[test]
    fn reason_class_and_posture_wire_roundtrip(
        reason in reason_strategy(),
        posture_open in any::<bool>(),
        bogus in "[A-Z0-9]{1,24}",
    ) {
        let wire = reason.as_str();
        prop_assert_eq!(reason.to_string(), wire);
        prop_assert_eq!(wire.parse::<ReasonClass>(), Ok(reason));

        let hyphenated = wire.replace('_', "-");
        prop_assert_eq!(hyphenated.parse::<ReasonClass>(), Ok(reason));

        let json = serde_json::to_string(&reason);
        prop_assert!(json.is_ok());
        if let Ok(encoded) = json {
            let decoded: Result<ReasonClass, _> = serde_json::from_str(&encoded);
            prop_assert_eq!(decoded.ok(), Some(reason));
        }
        prop_assert!(bogus.parse::<ReasonClass>().is_err());

        let posture = if posture_open {
            AdmissionPosture::Open
        } else {
            AdmissionPosture::Reviewed
        };
        prop_assert_eq!(posture.as_str().parse::<AdmissionPosture>(), Ok(posture));
        prop_assert!(bogus.parse::<AdmissionPosture>().is_err());
    }

    #[test]
    fn admission_config_validates_keys_and_rejects_malformed(
        key_seed in any::<[u8; 32]>(),
        hours in 0_u32..=168_u32,
        reason in reason_strategy(),
        posture_open in any::<bool>(),
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let valid_hex = hex_lower(&signing_key.verifying_key().to_bytes());

        let mut response_hours = BTreeMap::new();
        response_hours.insert(reason, hours);
        let mut trusted_tombstone_keys = BTreeSet::new();
        trusted_tombstone_keys.insert(valid_hex.clone());

        let config = AdmissionConfig {
            posture: if posture_open {
                AdmissionPosture::Open
            } else {
                AdmissionPosture::Reviewed
            },
            response_hours,
            trusted_tombstone_keys,
        };
        prop_assert_eq!(config.validate(), Ok(()));

        let encoded = serde_json::to_vec(&config);
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded: Result<AdmissionConfig, _> = serde_json::from_slice(&bytes);
            prop_assert_eq!(decoded.ok(), Some(config));
        }

        // Uppercase hex must fail validation.
        let mut bad_upper = BTreeSet::new();
        let mut upper_hex = valid_hex.to_ascii_uppercase();
        if upper_hex == valid_hex {
            // An all-digit key uppercases to itself; force a non-lowercase
            // hex letter so the malformed-key case is always exercised.
            upper_hex.replace_range(0..1, "A");
        }
        bad_upper.insert(upper_hex);
        let bad_cfg = AdmissionConfig {
            posture: AdmissionPosture::Open,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: bad_upper,
        };
        prop_assert!(matches!(bad_cfg.validate(), Err(AdmissionError::Data(_))));

        // Unknown JSON field must be rejected (deny_unknown_fields).
        let unknown: Result<AdmissionConfig, _> =
            serde_json::from_str(r#"{"posture":"open","extra_field":true}"#);
        prop_assert!(unknown.is_err());
    }

    #[test]
    fn admission_state_machine_and_transparency_paging(
        author_seed in any::<[u8; 32]>(),
        hash_a in any::<[u8; 32]>(),
        hash_b in any::<[u8; 32]>(),
        reason in reason_strategy(),
        at_base in 1_700_000_000_u64..1_800_000_000_u64,
        note in safe_note_strategy(),
        after in 0_u64..=5_u64,
        limit in 0_usize..=1000_usize,
    ) {
        prop_assume!(hash_a != hash_b);
        let (_, rec_a) = identity_for(author_seed, hash_a, 1);
        let (_, rec_b) = identity_for(author_seed, hash_b, 2);

        // Open posture lifecycle: listed -> removed -> reinstated.
        let mut open = Admission::with_config(AdmissionConfig {
            posture: AdmissionPosture::Open,
            ..AdmissionConfig::default()
        });
        prop_assert!(open.lists(&rec_a.content_hash));
        prop_assert!(!open.is_pending(&rec_a.content_hash));
        prop_assert!(matches!(
            open.refuse(rec_a.clone(), reason, at_base, None, None),
            Err(AdmissionError::NotPending(_))
        ));

        // Oversized note is rejected without mutating the list.
        let oversized = "x".repeat(MAX_NOTE_BYTES.saturating_add(1));
        prop_assert_eq!(
            open.remove(rec_a.clone(), reason, at_base, Some(oversized), None),
            Err(AdmissionError::Note)
        );
        prop_assert!(open.list().is_empty());

        let removed = open.remove(rec_a.clone(), reason, at_base, note.clone(), None);
        prop_assert!(removed.is_ok());
        if let Ok(entry) = removed {
            prop_assert_eq!(entry.sequence, 1);
            prop_assert_eq!(entry.action, AdmissionAction::Removed);
            prop_assert!(entry.hides());
            prop_assert_eq!(entry.reverses, None);
        }
        prop_assert!(!open.lists(&rec_a.content_hash));
        prop_assert!(open.list().hides(&rec_a.content_hash));
        prop_assert!(matches!(
            open.remove(rec_a.clone(), reason, at_base.saturating_add(1), None, None),
            Err(AdmissionError::NotListed(_))
        ));

        let reinstated = open.reinstate(&rec_a.content_hash, at_base.saturating_add(2), note, None);
        prop_assert!(reinstated.is_ok());
        if let Ok(entry) = reinstated {
            prop_assert_eq!(entry.sequence, 2);
            prop_assert_eq!(entry.action, AdmissionAction::Reinstated);
            prop_assert!(!entry.hides());
            prop_assert_eq!(entry.reverses, Some(1));
            prop_assert_eq!(entry.reason, reason);
        }
        prop_assert!(open.lists(&rec_a.content_hash));
        prop_assert!(matches!(
            open.reinstate(&rec_a.content_hash, at_base.saturating_add(3), None, None),
            Err(AdmissionError::NotHidden(_))
        ));

        // Round-trip reconstruction & paging invariants.
        let rebuilt = TransparencyList::from_entries(open.list().entries().iter().cloned());
        prop_assert_eq!(rebuilt.as_ref().ok(), Some(open.list()));
        let page = open.list().page(after, limit);
        prop_assert!(page.len() <= limit.min(MAX_TRANSPARENCY_PAGE));
        for item in page {
            prop_assert!(item.sequence > after);
        }

        // Reviewed posture lifecycle: pending -> refuse -> reinstate (auto-approves).
        let mut reviewed = Admission::with_config(AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            ..AdmissionConfig::default()
        });
        prop_assert!(reviewed.is_pending(&rec_b.content_hash));
        prop_assert!(!reviewed.lists(&rec_b.content_hash));
        prop_assert!(reviewed.refuse(rec_b.clone(), reason, at_base, None, None).is_ok());
        prop_assert!(!reviewed.is_pending(&rec_b.content_hash));
        prop_assert!(!reviewed.lists(&rec_b.content_hash));
        prop_assert!(reviewed.reinstate(&rec_b.content_hash, at_base.saturating_add(1), None, None).is_ok());
        prop_assert!(reviewed.lists(&rec_b.content_hash));
    }

    #[test]
    fn signed_tombstone_and_set_convergence_and_precedence(
        author_seed in any::<[u8; 32]>(),
        operator_seed in any::<[u8; 32]>(),
        content_seed in any::<[u8; 32]>(),
        reason in reason_strategy(),
        issued_at in 1_700_000_000_u64..1_800_000_000_u64,
        note in safe_note_strategy(),
    ) {
        prop_assume!(author_seed != operator_seed);
        let (author_key, id_v1) = identity_for(author_seed, content_seed, 1);
        let (_, id_v2) = identity_for(author_seed, content_seed, 2);
        let operator_key = SigningKey::from_bytes(&operator_seed);
        let operator_hex = hex_lower(&operator_key.verifying_key().to_bytes());

        let mut trusted = BTreeSet::new();
        trusted.insert(operator_hex.clone());
        let empty_trusted = BTreeSet::new();

        let author_t1 = ProgramTombstone {
            record: id_v1.clone(),
            role: TombstoneRole::Author,
            issuer: id_v1.author.clone(),
            seq: 1,
            issued_at,
            reason,
            note: note.clone(),
        };
        let signed_author_1 = SignedProgramTombstone::sign(&author_t1, &author_key);
        prop_assert!(signed_author_1.is_ok());
        let Ok(signed_author_1) = signed_author_1 else {
            return Ok(());
        };
        prop_assert_eq!(signed_author_1.verify(), Ok(author_t1.clone()));
        prop_assert_eq!(signed_author_1.verify_authorized(&empty_trusted), Ok(author_t1.clone()));

        // Conflicting payload at same (content_hash, issuer, seq=1) must trigger Equivocation.
        let mut author_t1_conflict = author_t1.clone();
        author_t1_conflict.issued_at = issued_at.saturating_add(1);
        let signed_author_1_conflict = SignedProgramTombstone::sign(&author_t1_conflict, &author_key);
        prop_assert!(signed_author_1_conflict.is_ok());
        let Ok(signed_author_1_conflict) = signed_author_1_conflict else {
            return Ok(());
        };

        // Higher seq=2 supersedes seq=1.
        let mut author_t2 = author_t1;
        author_t2.seq = 2;
        let signed_author_2 = SignedProgramTombstone::sign(&author_t2, &author_key);
        prop_assert!(signed_author_2.is_ok());
        let Ok(signed_author_2) = signed_author_2 else {
            return Ok(());
        };

        // Operator tombstone fails closed when trusted set is empty, succeeds when trusted.
        let op_t1 = ProgramTombstone {
            record: id_v1.clone(),
            role: TombstoneRole::Operator,
            issuer: operator_hex,
            seq: 1,
            issued_at,
            reason,
            note,
        };
        let signed_op_1 = SignedProgramTombstone::sign(&op_t1, &operator_key);
        prop_assert!(signed_op_1.is_ok());
        let Ok(signed_op_1) = signed_op_1 else {
            return Ok(());
        };
        prop_assert!(matches!(
            signed_op_1.verify_authorized(&empty_trusted),
            Err(TombstoneError::Unauthorized(_))
        ));
        prop_assert_eq!(signed_op_1.verify_authorized(&trusted), Ok(op_t1));

        // Author-only set: covers id_v1, NOT id_v2 (same content_hash, different version).
        let mut set_author = TombstoneSet::default();
        prop_assert_eq!(set_author.apply(signed_author_1.clone(), &trusted), Ok(true));
        prop_assert_eq!(set_author.apply(signed_author_1.clone(), &trusted), Ok(false));
        prop_assert!(matches!(
            set_author.apply(signed_author_1_conflict, &trusted),
            Err(TombstoneError::Equivocation { seq: 1, .. })
        ), "expected Equivocation at seq 1");
        prop_assert_eq!(set_author.apply(signed_author_2, &trusted), Ok(true));
        prop_assert_eq!(set_author.apply(signed_author_1, &trusted), Ok(false));
        prop_assert!(set_author.is_identity_tombstoned(&id_v1));
        prop_assert!(!set_author.is_identity_tombstoned(&id_v2));
        prop_assert!(set_author.operator_tombstone_for(&id_v1.content_hash).is_none());

        // Operator-only set: covers both id_v1 and id_v2 via shared content_hash.
        let mut set_op = TombstoneSet::default();
        prop_assert_eq!(set_op.apply(signed_op_1.clone(), &trusted), Ok(true));
        prop_assert!(set_op.is_identity_tombstoned(&id_v1));
        prop_assert!(set_op.is_identity_tombstoned(&id_v2));

        // Commutative merge & operator-over-author precedence.
        let mut merged_ab = set_author.clone();
        prop_assert_eq!(merged_ab.merge(&set_op, &trusted), Ok(1));
        let mut merged_ba = set_op;
        prop_assert_eq!(merged_ba.merge(&set_author, &trusted), Ok(1));
        prop_assert_eq!(&merged_ab, &merged_ba);
        prop_assert_eq!(merged_ab.tombstone_for_identity(&id_v1), Some(&signed_op_1));
        prop_assert_eq!(merged_ab.operator_tombstone_for(&id_v1.content_hash), Some(&signed_op_1));
    }
}
