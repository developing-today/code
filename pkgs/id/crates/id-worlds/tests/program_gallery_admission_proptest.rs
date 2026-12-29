//! Property-based tests for `id_worlds::program_gallery_admission` (`ReasonClass`, `AdmissionPosture`, `AdmissionConfig`, `SignedProgramTombstone`, `TombstoneSet`, `TransparencyList`).

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_gallery_admission::{
    AdmissionAction, AdmissionConfig, AdmissionPosture, MAX_TRANSPARENCY_PAGE, ProgramTombstone,
    ReasonClass, SignedProgramTombstone, TombstoneRole, TombstoneSet, TransparencyEntry,
    TransparencyList,
};
use proptest::prelude::*;

fn test_signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn key_hex(key: &SigningKey) -> String {
    let mut out = String::with_capacity(64);
    for b in key.verifying_key().to_bytes() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn arb_reason() -> impl Strategy<Value = ReasonClass> {
    prop::sample::select(ReasonClass::ALL.to_vec())
}

fn arb_posture() -> impl Strategy<Value = AdmissionPosture> {
    prop_oneof![
        Just(AdmissionPosture::Open),
        Just(AdmissionPosture::Reviewed)
    ]
}

proptest! {
    #[test]
    fn reason_class_and_posture_parse_and_serde_roundtrip(
        reason in arb_reason(),
        posture in arb_posture(),
    ) {
        let parsed_reason = ReasonClass::from_str(reason.as_str())
            .map_err(|err| TestCaseError::fail(format!("reason parse failed: {err}")))?;
        prop_assert_eq!(parsed_reason, reason);
        let hyphenated = reason.as_str().replace('_', "-");
        let parsed_hyphen = ReasonClass::from_str(&hyphenated)
            .map_err(|err| TestCaseError::fail(format!("hyphenated reason parse failed: {err}")))?;
        prop_assert_eq!(parsed_hyphen, reason);

        let r_json = serde_json::to_string(&reason)
            .map_err(|err| TestCaseError::fail(format!("reason serde failed: {err}")))?;
        let r_back: ReasonClass = serde_json::from_str(&r_json)
            .map_err(|err| TestCaseError::fail(format!("reason de failed: {err}")))?;
        prop_assert_eq!(r_back, reason);

        let parsed_posture = AdmissionPosture::from_str(posture.as_str())
            .map_err(|err| TestCaseError::fail(format!("posture parse failed: {err}")))?;
        prop_assert_eq!(parsed_posture, posture);
    }

    #[test]
    fn admission_config_json_roundtrip_and_validation(
        posture in arb_posture(),
        reason in arb_reason(),
        hours in 1u32..=720,
        op_seed in 1u8..=250,
    ) {
        let mut response_hours = BTreeMap::new();
        response_hours.insert(reason, hours);
        let mut trusted_tombstone_keys = BTreeSet::new();
        trusted_tombstone_keys.insert(key_hex(&test_signing_key(op_seed)));

        let cfg = AdmissionConfig {
            posture,
            response_hours,
            trusted_tombstone_keys,
        };
        prop_assert!(cfg.validate().is_ok());

        let json = serde_json::to_string(&cfg)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: AdmissionConfig = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(decoded, cfg);

        let with_extra = format!("{},\"bogus\":true}}", &json[..json.len() - 1]);
        prop_assert!(serde_json::from_str::<AdmissionConfig>(&with_extra).is_err());
    }

    #[test]
    fn signed_author_tombstone_verifies_and_rejects_tamper(
        author_seed in 1u8..=200,
        seq in 1u64..=100,
        issued_at in 1u64..=2_000_000_000,
        reason in arb_reason(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let author_key = test_signing_key(author_seed);
        let spec = ProgramSpec {
            name: "tomb-app",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let bundle = export(payload, spec, &author_key)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let tombstone = ProgramTombstone {
            record: bundle.identity(),
            role: TombstoneRole::Author,
            issuer: key_hex(&author_key),
            seq,
            issued_at,
            reason,
            note: Some("author retract".to_owned()),
        };

        let signed = SignedProgramTombstone::sign(&tombstone, &author_key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        let verified = signed
            .verify()
            .map_err(|err| TestCaseError::fail(format!("verify failed: {err}")))?;
        prop_assert_eq!(verified, tombstone);

        let mut tampered = signed;
        tampered.signature = "00".repeat(64);
        prop_assert!(tampered.verify().is_err());
    }

    #[test]
    fn operator_tombstone_fails_closed_without_trusted_key(
        author_seed in 1u8..=100,
        op_seed in 101u8..=200,
        reason in arb_reason(),
        payload in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let author_key = test_signing_key(author_seed);
        let op_key = test_signing_key(op_seed);
        let spec = ProgramSpec {
            name: "op-target",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let bundle = export(payload, spec, &author_key)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let tombstone = ProgramTombstone {
            record: bundle.identity(),
            role: TombstoneRole::Operator,
            issuer: key_hex(&op_key),
            seq: 1,
            issued_at: 1_700_000_000,
            reason,
            note: None,
        };
        let signed = SignedProgramTombstone::sign(&tombstone, &op_key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;

        let empty_trusted = BTreeSet::new();
        prop_assert!(signed.verify_authorized(&empty_trusted).is_err());

        let mut trusted = BTreeSet::new();
        trusted.insert(key_hex(&op_key));
        prop_assert!(signed.verify_authorized(&trusted).is_ok());
    }

    #[test]
    fn tombstone_set_merge_is_commutative_and_idempotent(
        seed_a in 1u8..=100,
        seed_b in 101u8..=200,
        payload_a in prop::collection::vec(any::<u8>(), 1..24),
        payload_b in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        prop_assume!(payload_a != payload_b);
        let key_a = test_signing_key(seed_a);
        let key_b = test_signing_key(seed_b);
        let spec_a = ProgramSpec {
            name: "merge-a",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let spec_b = ProgramSpec {
            name: "merge-b",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let bundle_a = export(payload_a, spec_a, &key_a)
            .map_err(|err| TestCaseError::fail(format!("export a failed: {err}")))?;
        let bundle_b = export(payload_b, spec_b, &key_b)
            .map_err(|err| TestCaseError::fail(format!("export b failed: {err}")))?;

        let tomb_a = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: bundle_a.identity(),
                role: TombstoneRole::Author,
                issuer: key_hex(&key_a),
                seq: 1,
                issued_at: 100,
                reason: ReasonClass::Policy,
                note: None,
            },
            &key_a,
        )
        .map_err(|err| TestCaseError::fail(format!("sign a failed: {err}")))?;
        let tomb_b = SignedProgramTombstone::sign(
            &ProgramTombstone {
                record: bundle_b.identity(),
                role: TombstoneRole::Author,
                issuer: key_hex(&key_b),
                seq: 1,
                issued_at: 200,
                reason: ReasonClass::Spam,
                note: None,
            },
            &key_b,
        )
        .map_err(|err| TestCaseError::fail(format!("sign b failed: {err}")))?;

        let trusted = BTreeSet::new();
        let mut set_a = TombstoneSet::default();
        prop_assert!(
            set_a
                .apply(tomb_a.clone(), &trusted)
                .map_err(|err| TestCaseError::fail(format!("apply a failed: {err}")))?,
            "expected apply a to report a change"
        );
        // Idempotent re-apply returns false.
        prop_assert!(
            !set_a
                .apply(tomb_a, &trusted)
                .map_err(|err| TestCaseError::fail(format!("re-apply a failed: {err}")))?,
            "expected idempotent re-apply to report no change"
        );

        let mut set_b = TombstoneSet::default();
        prop_assert!(
            set_b
                .apply(tomb_b, &trusted)
                .map_err(|err| TestCaseError::fail(format!("apply b failed: {err}")))?,
            "expected apply b to report a change"
        );

        let mut ab = set_a.clone();
        ab.merge(&set_b, &trusted)
            .map_err(|err| TestCaseError::fail(format!("merge ab failed: {err}")))?;
        let mut ba = set_b.clone();
        ba.merge(&set_a, &trusted)
            .map_err(|err| TestCaseError::fail(format!("merge ba failed: {err}")))?;

        prop_assert_eq!(ab.len(), 2);
        prop_assert_eq!(ab.entries_vec(), ba.entries_vec());
        prop_assert!(ab.is_identity_tombstoned(&bundle_a.identity()));
        prop_assert!(ab.is_identity_tombstoned(&bundle_b.identity()));
        prop_assert!(ab.check_install_allowed(&bundle_a).is_err());

        // Merging a set with itself is a no-op.
        let changed = ab
            .merge(&ab.clone(), &trusted)
            .map_err(|err| TestCaseError::fail(format!("self-merge failed: {err}")))?;
        prop_assert_eq!(changed, 0);
    }

    #[test]
    fn transparency_list_remove_reinstate_cycle_and_pagination(
        seed in 1u8..=200,
        reason in arb_reason(),
        after in 0u64..=4,
        limit in 0usize..=(MAX_TRANSPARENCY_PAGE + 10),
    ) {
        let key = test_signing_key(seed);
        let spec = ProgramSpec {
            name: "audit-app",
            version: 1,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        };
        let bundle = export(b"wasm-payload".to_vec(), spec, &key)
            .map_err(|err| TestCaseError::fail(format!("export failed: {err}")))?;
        let id = bundle.identity();

        let entries = vec![
            TransparencyEntry {
                sequence: 1,
                at: 1_000,
                action: AdmissionAction::Removed,
                record: id.clone(),
                reason,
                reverses: None,
                note: Some("initial removal".to_owned()),
            },
            TransparencyEntry {
                sequence: 2,
                at: 1_100,
                action: AdmissionAction::Reinstated,
                record: id.clone(),
                reason,
                reverses: Some(1),
                note: None,
            },
        ];

        let list = TransparencyList::from_entries(entries)
            .map_err(|err| TestCaseError::fail(format!("from_entries failed: {err}")))?;
        prop_assert_eq!(list.len(), 2);
        prop_assert!(!list.is_empty());
        prop_assert!(!list.hides(&id.content_hash));

        let page = list.page(after, limit);
        let expected_start = usize::try_from(after).unwrap_or(usize::MAX).min(2);
        let expected_len = (2 - expected_start).min(limit.min(MAX_TRANSPARENCY_PAGE));
        prop_assert_eq!(page.len(), expected_len);
    }
}
