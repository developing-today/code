//! Property-based tests for [`id_worlds::program_publish_state`]
//! (audited in Wave 95, Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramIdentity, ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::world::Records;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn hex_token_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{8,16}"
}

fn escapable_name_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_%/-]{1,24}"
}

fn valid_bundle_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        hex_token_strategy(),
        escapable_name_strategy(),
        any::<u64>(),
        hex_token_strategy(),
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

fn export_bundle(
    name: &str,
    version: u64,
    payload: Vec<u8>,
    key_byte: u8,
) -> Result<id_worlds::program_bundle::ProgramBundle, TestCaseError> {
    let key = SigningKey::from_bytes(&[key_byte; 32]);
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: None,
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        &key,
    )
    .map_err(|err| TestCaseError::fail(format!("bundle export failed: {err:#}")))
}

proptest! {
    #[test]
    fn record_key_has_fixed_prefix_and_four_segments_even_with_escapes(
        program in identity_strategy(),
    ) {
        let key = record_key(&program);
        prop_assert!(key.starts_with(RECORD_KEY_PREFIX));
        let Some(rest) = key.strip_prefix(RECORD_KEY_PREFIX) else {
            return Err(TestCaseError::fail("record_key missing expected prefix"));
        };
        let parts: Vec<&str> = rest.split('/').collect();
        prop_assert_eq!(parts.len(), 4);
        prop_assert_eq!(parts[0], program.author.as_str());
        let version_str = program.version.to_string();
        prop_assert_eq!(parts[2], version_str.as_str());
        prop_assert_eq!(parts[3], program.content_hash.as_str());
        prop_assert!(!parts[1].contains('/'));
    }

    #[test]
    fn record_key_escaping_is_injective_for_percent_and_slash(
        author in hex_token_strategy(),
        name_a in escapable_name_strategy(),
        name_b in escapable_name_strategy(),
        version in any::<u64>(),
        content_hash in hex_token_strategy(),
    ) {
        prop_assume!(name_a != name_b);
        let id_a = ProgramIdentity {
            author: author.clone(),
            name: name_a,
            version,
            content_hash: content_hash.clone(),
        };
        let id_b = ProgramIdentity {
            author,
            name: name_b,
            version,
            content_hash,
        };
        prop_assert_ne!(record_key(&id_a), record_key(&id_b));
    }

    #[test]
    fn draft_fact_round_trips_and_absent_versions_default_to_draft(
        program in identity_strategy(),
        version_bump in 1_u64..=100_u64,
    ) {
        let mut records = Records::new();
        prop_assert_eq!(
            fact_in(&records, &program)
                .map_err(|err| TestCaseError::fail(format!("empty fact_in failed: {err:#}")))?,
            None
        );
        prop_assert_eq!(
            state_in(&records, &program)
                .map_err(|err| TestCaseError::fail(format!("empty state_in failed: {err:#}")))?,
            ProgramPublishState::Draft
        );

        let draft = ProgramPublishFact::draft(program.clone());
        record_fact(&mut records, &draft)
            .map_err(|err| TestCaseError::fail(format!("record_fact draft failed: {err:#}")))?;
        let read_back = fact_in(&records, &program)
            .map_err(|err| TestCaseError::fail(format!("fact_in draft failed: {err:#}")))?;
        prop_assert_eq!(read_back, Some(draft));
        prop_assert_eq!(
            state_in(&records, &program)
                .map_err(|err| TestCaseError::fail(format!("state_in draft failed: {err:#}")))?,
            ProgramPublishState::Draft
        );

        let next_version = ProgramIdentity {
            version: program.version.wrapping_add(version_bump),
            ..program
        };
        prop_assert_eq!(
            fact_in(&records, &next_version)
                .map_err(|err| TestCaseError::fail(format!("fact_in next failed: {err:#}")))?,
            None
        );
        prop_assert_eq!(
            state_in(&records, &next_version)
                .map_err(|err| TestCaseError::fail(format!("state_in next failed: {err:#}")))?,
            ProgramPublishState::Draft
        );
    }

    #[test]
    fn published_fact_validates_round_trips_and_rejects_mismatched_or_forged_records(
        name in valid_bundle_name_strategy(),
        version in 1_u64..10_000_u64,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        key_byte in 1_u8..=250_u8,
    ) {
        let bundle = export_bundle(&name, version, payload.clone(), key_byte)?;
        let program = bundle.identity();
        let record = bundle.record();

        let fact = ProgramPublishFact::published(program.clone(), record.clone())
            .map_err(|err| TestCaseError::fail(format!("published fact failed: {err:#}")))?;
        let mut records = Records::new();
        record_fact(&mut records, &fact)
            .map_err(|err| TestCaseError::fail(format!("record_fact published failed: {err:#}")))?;

        let read_back = fact_in(&records, &program)
            .map_err(|err| TestCaseError::fail(format!("fact_in published failed: {err:#}")))?;
        prop_assert_eq!(read_back, Some(fact));
        prop_assert_eq!(
            state_in(&records, &program)
                .map_err(|err| TestCaseError::fail(format!("state_in published failed: {err:#}")))?,
            ProgramPublishState::Published
        );

        let other_bundle = export_bundle(&name, version.saturating_add(1), payload, key_byte)?;
        prop_assert!(
            ProgramPublishFact::published(program.clone(), other_bundle.record()).is_err()
        );

        let mut forged = record;
        forged.bundle_signature = "00".repeat(64);
        prop_assert!(ProgramPublishFact::published(program, forged).is_err());
    }

    #[test]
    fn validate_and_parse_fact_reject_inconsistent_state_and_unknown_fields(
        program in identity_strategy(),
        extra_key in "[a-z]{3,12}",
    ) {
        let missing_record = ProgramPublishFact {
            program: program.clone(),
            state: ProgramPublishState::Published,
            publication: None,
        };
        prop_assert!(missing_record.validate().is_err());

        let draft = ProgramPublishFact::draft(program.clone());
        let Ok(mut val) = serde_json::to_value(&draft) else {
            return Err(TestCaseError::fail("to_value on draft failed"));
        };
        if let Some(obj) = val.as_object_mut() {
            obj.insert(extra_key, serde_json::Value::Bool(true));
        }
        prop_assert!(parse_fact(&val).is_err());

        let mut records = Records::new();
        let other = ProgramIdentity {
            version: program.version.wrapping_add(1),
            ..program.clone()
        };
        let Ok(other_val) = serde_json::to_value(ProgramPublishFact::draft(other)) else {
            return Err(TestCaseError::fail("to_value on other draft failed"));
        };
        records.insert(record_key(&program), other_val);
        prop_assert!(fact_in(&records, &program).is_err());
    }
}
