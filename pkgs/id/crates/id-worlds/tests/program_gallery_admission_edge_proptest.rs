//! Property-based edge tests for `id_worlds::program_gallery_admission` (Refs #20785).

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use proptest::prelude::*;
use tempfile::TempDir;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_gallery_admission::{
    Admission, AdmissionAction, AdmissionConfig, AdmissionError, AdmissionPosture, MAX_NOTE_BYTES,
    MAX_TRANSPARENCY_PAGE, ReasonClass, TransparencyEntry, TransparencyList,
    validate_trusted_tombstone_keys,
};
use id_worlds::world_session::encode_hex;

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

fn canonical_identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        any::<[u8; 32]>(),
        "[a-z][a-z0-9_-]{0,18}",
        1u64..10_000,
        any::<[u8; 32]>(),
    )
        .prop_map(|(seed, name, version, hash_bytes)| {
            let signing = SigningKey::from_bytes(&seed);
            let author = encode_hex(signing.verifying_key().as_bytes());
            let content_hash = encode_hex(&hash_bytes);
            ProgramIdentity {
                author,
                name,
                version,
                content_hash,
            }
        })
}

fn safe_note_strategy() -> impl Strategy<Value = Option<String>> {
    prop::option::of("[a-zA-Z0-9 .,:;_-]{0,64}")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn reason_class_and_posture_parse_display_roundtrip(
        reason in reason_class_strategy(),
        posture in posture_strategy(),
        bad_token in "[0-9]{1,8}|unknown_[a-z]{1,8}"
    ) {
        let wire = reason.as_str();
        prop_assert_eq!(reason.to_string(), wire);
        let parsed = ReasonClass::from_str(wire)
            .map_err(|err| TestCaseError::fail(format!("ReasonClass::from_str failed: {err}")))?;
        prop_assert_eq!(parsed, reason);

        let hyphenated = wire.replace('_', "-");
        let parsed_hyphen = ReasonClass::from_str(&hyphenated)
            .map_err(|err| TestCaseError::fail(format!("hyphenated ReasonClass failed: {err}")))?;
        prop_assert_eq!(parsed_hyphen, reason);
        prop_assert!(ReasonClass::from_str(&bad_token).is_err());

        let posture_wire = posture.as_str();
        let parsed_posture = AdmissionPosture::from_str(posture_wire)
            .map_err(|err| TestCaseError::fail(format!("AdmissionPosture::from_str failed: {err}")))?;
        prop_assert_eq!(parsed_posture, posture);
        prop_assert!(AdmissionPosture::from_str(&bad_token).is_err());
    }

    #[test]
    fn admission_config_validates_trusted_tombstone_keys_and_denies_unknown_fields(
        posture in posture_strategy(),
        seeds in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        hours in prop::collection::btree_map(reason_class_strategy(), 1u32..720, 0..4)
    ) {
        let mut keys = BTreeSet::new();
        for seed in seeds {
            let signing = SigningKey::from_bytes(&seed);
            keys.insert(encode_hex(signing.verifying_key().as_bytes()));
        }
        let config = AdmissionConfig {
            posture,
            response_hours: hours,
            trusted_tombstone_keys: keys,
        };
        config
            .validate()
            .map_err(|err| TestCaseError::fail(format!("valid AdmissionConfig rejected: {err}")))?;

        let json = serde_json::to_string(&config)
            .map_err(|err| TestCaseError::fail(format!("serialize config failed: {err}")))?;
        let decoded: AdmissionConfig = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize config failed: {err}")))?;
        prop_assert_eq!(&decoded, &config);

        let mut value = serde_json::to_value(&decoded)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert(String::from("unexpected_extra"), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<AdmissionConfig>(value).is_err());

        let mut bad_keys = BTreeSet::new();
        bad_keys.insert("0".repeat(64));
        prop_assert!(matches!(
            validate_trusted_tombstone_keys(&bad_keys),
            Err(AdmissionError::Data(_))
        ));

        let mut upper_keys = BTreeSet::new();
        upper_keys.insert("A".repeat(64));
        prop_assert!(matches!(
            validate_trusted_tombstone_keys(&upper_keys),
            Err(AdmissionError::Data(_))
        ));
    }

    #[test]
    fn transparency_list_paging_and_from_entries_sequence_invariants(
        identity in canonical_identity_strategy(),
        reason in reason_class_strategy(),
        at_base in 1u64..1_000_000,
        after in prop_oneof![0u64..10, Just(u64::MAX)],
        limit in prop_oneof![0usize..10, Just(MAX_TRANSPARENCY_PAGE + 50), Just(usize::MAX)]
    ) {
        let e1 = TransparencyEntry {
            sequence: 1,
            at: at_base,
            action: AdmissionAction::Removed,
            record: identity.clone(),
            reason,
            reverses: None,
            note: None,
        };
        let e2 = TransparencyEntry {
            sequence: 2,
            at: at_base.saturating_add(1),
            action: AdmissionAction::Reinstated,
            record: identity.clone(),
            reason,
            reverses: Some(1),
            note: None,
        };
        let list = TransparencyList::from_entries([e1.clone(), e2.clone()])
            .map_err(|err| TestCaseError::fail(format!("valid list rejected: {err}")))?;
        prop_assert_eq!(list.len(), 2);
        prop_assert!(!list.is_empty());
        prop_assert!(!list.hides(&identity.content_hash));

        let page = list.page(after, limit);
        prop_assert!(page.len() <= limit.min(MAX_TRANSPARENCY_PAGE));
        prop_assert!(page.len() <= list.len());

        // Gap in sequence number must be rejected.
        let mut gapped = e2.clone();
        gapped.sequence = 3;
        prop_assert!(TransparencyList::from_entries([e1.clone(), gapped]).is_err());

        // Reinstatement reversing wrong sequence must be rejected.
        let mut wrong_rev = e2;
        wrong_rev.reverses = Some(99);
        prop_assert!(TransparencyList::from_entries([e1, wrong_rev]).is_err());
    }

    #[test]
    fn admission_open_and_reviewed_state_machine_invariants(
        identity in canonical_identity_strategy(),
        reason in reason_class_strategy(),
        at in 1u64..1_000_000,
        note in safe_note_strategy()
    ) {
        let hash = identity.content_hash.clone();

        // Open posture: starts listed, cannot approve/refuse, remove -> reinstate round-trips.
        let mut open = Admission::with_config(AdmissionConfig {
            posture: AdmissionPosture::Open,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: BTreeSet::new(),
        });
        prop_assert!(open.lists(&hash));
        prop_assert!(!open.is_pending(&hash));
        prop_assert_eq!(open.approve(&hash, None), Err(AdmissionError::NotPending(hash.clone())));
        prop_assert!(matches!(
            open.refuse(identity.clone(), reason, at, note.clone(), None),
            Err(AdmissionError::NotPending(_))
        ));

        let removed = open
            .remove(identity.clone(), reason, at, note.clone(), None)
            .map_err(|err| TestCaseError::fail(format!("open remove failed: {err}")))?;
        prop_assert!(!open.lists(&hash));
        prop_assert!(matches!(
            open.remove(identity.clone(), reason, at.saturating_add(1), None, None),
            Err(AdmissionError::NotListed(_))
        ));

        let reinstated = open
            .reinstate(&hash, at.saturating_add(2), note.clone(), None)
            .map_err(|err| TestCaseError::fail(format!("open reinstate failed: {err}")))?;
        prop_assert_eq!(reinstated.reverses, Some(removed.sequence));
        prop_assert_eq!(reinstated.reason, reason);
        prop_assert!(open.lists(&hash));

        // Reviewed posture: starts pending, refuse -> reinstate approves and lists it.
        let mut reviewed = Admission::with_config(AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            response_hours: BTreeMap::new(),
            trusted_tombstone_keys: BTreeSet::new(),
        });
        prop_assert!(!reviewed.lists(&hash));
        prop_assert!(reviewed.is_pending(&hash));
        prop_assert!(matches!(
            reviewed.remove(identity.clone(), reason, at, None, None),
            Err(AdmissionError::NotListed(_))
        ));
        let refused = reviewed
            .refuse(identity, reason, at, note, None)
            .map_err(|err| TestCaseError::fail(format!("reviewed refuse failed: {err}")))?;
        prop_assert!(!reviewed.is_pending(&hash));
        prop_assert!(!reviewed.lists(&hash));

        let restored = reviewed
            .reinstate(&hash, at.saturating_add(1), None, None)
            .map_err(|err| TestCaseError::fail(format!("reviewed reinstate failed: {err}")))?;
        prop_assert_eq!(restored.reverses, Some(refused.sequence));
        prop_assert!(reviewed.lists(&hash));
        prop_assert!(!reviewed.is_pending(&hash));
    }

    #[test]
    fn admission_disk_persistence_roundtrip_and_note_limit_enforcement(
        identity in canonical_identity_strategy(),
        reason in reason_class_strategy(),
        at in 1u64..1_000_000,
        note in safe_note_strategy(),
        oversize_extra in 1usize..32
    ) {
        let dir = TempDir::new()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let mut admission = Admission::default();
        let config = AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            response_hours: BTreeMap::from([(reason, 24)]),
            trusted_tombstone_keys: BTreeSet::new(),
        };
        admission
            .set_config(config.clone(), Some(dir.path()))
            .map_err(|err| TestCaseError::fail(format!("set_config failed: {err}")))?;

        let too_long_note = "a".repeat(MAX_NOTE_BYTES.saturating_add(oversize_extra));
        prop_assert_eq!(
            admission.refuse(identity.clone(), reason, at, Some(too_long_note), Some(dir.path())),
            Err(AdmissionError::Note)
        );
        prop_assert!(admission.list().is_empty());

        admission
            .refuse(identity.clone(), reason, at, note, Some(dir.path()))
            .map_err(|err| TestCaseError::fail(format!("disk refuse failed: {err}")))?;
        admission
            .reinstate(&identity.content_hash, at.saturating_add(1), None, Some(dir.path()))
            .map_err(|err| TestCaseError::fail(format!("disk reinstate failed: {err}")))?;

        let reloaded = Admission::load(dir.path())
            .map_err(|err| TestCaseError::fail(format!("Admission::load failed: {err}")))?;
        prop_assert_eq!(reloaded.config(), &config);
        prop_assert_eq!(reloaded.list(), admission.list());
        prop_assert!(reloaded.lists(&identity.content_hash));
        prop_assert!(!reloaded.is_pending(&identity.content_hash));
    }
}
