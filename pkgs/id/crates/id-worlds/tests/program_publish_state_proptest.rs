//! Property-based tests for `id_worlds::program_publish_state` (#20785).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramIdentity, ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn program_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9._/%-]{1,20}"
}

fn bundle_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

proptest! {
    #[test]
    fn record_key_always_has_prefix_and_is_injective_with_escaping(
        author in hex64_strategy(),
        content_hash in hex64_strategy(),
        version in any::<u32>(),
        name_a in program_name_strategy(),
        name_b in program_name_strategy(),
    ) {
        let id_a = ProgramIdentity {
            author: author.clone(),
            name: name_a.clone(),
            version: version.into(),
            content_hash: content_hash.clone(),
        };
        let id_b = ProgramIdentity {
            author,
            name: name_b.clone(),
            version: version.into(),
            content_hash,
        };
        let key_a = record_key(&id_a);
        let key_b = record_key(&id_b);

        prop_assert!(key_a.starts_with(RECORD_KEY_PREFIX));
        prop_assert!(key_b.starts_with(RECORD_KEY_PREFIX));
        if name_a != name_b {
            prop_assert_ne!(key_a, key_b);
        } else {
            prop_assert_eq!(key_a, key_b);
        }
    }

    #[test]
    fn migration_default_and_draft_fact_round_trip(
        author in hex64_strategy(),
        content_hash in hex64_strategy(),
        name in program_name_strategy(),
        version in any::<u32>(),
    ) {
        let id = ProgramIdentity {
            author,
            name,
            version: version.into(),
            content_hash,
        };
        let mut records = Records::new();

        // Absence reads as Draft without mutating records
        let default_state = state_in(&records, &id)
            .map_err(|err| TestCaseError::fail(format!("state_in empty failed: {err}")))?;
        prop_assert_eq!(default_state, ProgramPublishState::Draft);
        let absent = fact_in(&records, &id)
            .map_err(|err| TestCaseError::fail(format!("fact_in empty failed: {err}")))?;
        prop_assert!(absent.is_none());

        // Recording a draft fact round-trips cleanly
        let draft = ProgramPublishFact::draft(id.clone());
        record_fact(&mut records, &draft)
            .map_err(|err| TestCaseError::fail(format!("record_fact draft failed: {err}")))?;
        let stored = fact_in(&records, &id)
            .map_err(|err| TestCaseError::fail(format!("fact_in draft failed: {err}")))?;
        prop_assert_eq!(stored, Some(draft));
        let stored_state = state_in(&records, &id)
            .map_err(|err| TestCaseError::fail(format!("state_in draft failed: {err}")))?;
        prop_assert_eq!(stored_state, ProgramPublishState::Draft);

        // Published fact without publication record must be rejected
        let invalid_pub = ProgramPublishFact {
            program: id,
            state: ProgramPublishState::Published,
            publication: None,
        };
        prop_assert!(invalid_pub.validate().is_err());
        prop_assert!(record_fact(&mut records, &invalid_pub).is_err());
    }

    #[test]
    fn signed_published_fact_round_trips_and_rejects_mismatched_identity(
        seed_byte in any::<u8>(),
        name in bundle_name_strategy(),
        other_name in bundle_name_strategy(),
        version in 1_u32..1000,
    ) {
        prop_assume!(name != other_name);

        let signing_key = SigningKey::from_bytes(&[seed_byte; 32]);
        let bundle = export(
            b"\0asm\x01\0\0\0proptest-module".to_vec(),
            ProgramSpec {
                name: &name,
                version: version.into(),
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &signing_key,
        )
        .map_err(|err| TestCaseError::fail(format!("bundle export failed: {err}")))?;

        let id = bundle.identity();
        let record = bundle.record();

        // Draft carrying a publication record is invalid
        let bad_draft = ProgramPublishFact {
            program: id.clone(),
            state: ProgramPublishState::Draft,
            publication: Some(record.clone()),
        };
        prop_assert!(bad_draft.validate().is_err());

        // Published fact for mismatched identity is rejected
        let mismatched_id = ProgramIdentity {
            name: other_name,
            ..id.clone()
        };
        prop_assert!(ProgramPublishFact::published(mismatched_id.clone(), record.clone()).is_err());

        // Valid published fact round-trips through Records and parse_fact
        let published = ProgramPublishFact::published(id.clone(), record)
            .map_err(|err| TestCaseError::fail(format!("published fact failed: {err}")))?;
        let mut records = Records::new();
        record_fact(&mut records, &published)
            .map_err(|err| TestCaseError::fail(format!("record_fact published failed: {err}")))?;

        let state = state_in(&records, &id)
            .map_err(|err| TestCaseError::fail(format!("state_in published failed: {err}")))?;
        prop_assert_eq!(state, ProgramPublishState::Published);

        let loaded = fact_in(&records, &id)
            .map_err(|err| TestCaseError::fail(format!("fact_in published failed: {err}")))?;
        prop_assert_eq!(loaded, Some(published.clone()));

        let json_val = serde_json::to_value(&published)
            .map_err(|err| TestCaseError::fail(format!("to_value failed: {err}")))?;
        let parsed = parse_fact(&json_val)
            .map_err(|err| TestCaseError::fail(format!("parse_fact failed: {err}")))?;
        prop_assert_eq!(parsed, published);

        // Key-collision detection: storing id's fact under mismatched_id's key fails fact_in
        records.insert(record_key(&mismatched_id), json_val);
        prop_assert!(fact_in(&records, &mismatched_id).is_err());
        prop_assert!(state_in(&records, &mismatched_id).is_err());
    }
}
