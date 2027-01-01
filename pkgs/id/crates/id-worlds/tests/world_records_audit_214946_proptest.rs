//! Property-based and boundary audit tests for `id_worlds::world_records`.
//!
//! Exercises `program_publish_facts` round-tripping across `Draft` and
//! `Published` facts, multi-version determinism, non-prefixed distractor
//! isolation, and fail-loudly rejection of malformed or partially corrupted
//! `program-publish/` entries.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, record_fact,
};
use id_worlds::world::Records;
use id_worlds::world_records::program_publish_facts;
use proptest::prelude::*;
use serde_json::json;

fn make_spec(name: &str, version: u64) -> ProgramSpec<'_> {
    ProgramSpec {
        name,
        version,
        licence: None,
        description: None,
        categories: &[],
        http_fetch_sources: &[],
        level: None,
    }
}

fn build_fact(
    payload: Vec<u8>,
    key_seed: [u8; 32],
    name: &str,
    version: u64,
    publish: bool,
) -> Result<ProgramPublishFact, String> {
    let signing_key = SigningKey::from_bytes(&key_seed);
    let bundle = export(payload, make_spec(name, version), &signing_key)
        .map_err(|err| format!("export failed: {err}"))?;
    if publish {
        ProgramPublishFact::published(bundle.identity(), bundle.record())
            .map_err(|err| format!("ProgramPublishFact::published failed: {err}"))
    } else {
        Ok(ProgramPublishFact::draft(bundle.identity()))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn prop_program_publish_facts_roundtrips_draft_and_published_with_distractors(
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        key_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{0,14}",
        version in 1_u64..=10_000_u64,
        publish in any::<bool>(),
        distractor_key in "[a-z]{1,8}/[a-z0-9_-]{1,12}",
        distractor_val in any::<i64>(),
    ) {
        let fact = build_fact(payload, key_seed, &name, version, publish)
            .map_err(TestCaseError::fail)?;
        let mut records = Records::new();
        record_fact(&mut records, &fact)
            .map_err(|err| TestCaseError::fail(format!("record_fact failed: {err}")))?;

        if !distractor_key.starts_with(RECORD_KEY_PREFIX) {
            records.insert(distractor_key, json!(distractor_val));
        }

        let extracted = program_publish_facts(&records)
            .map_err(|err| TestCaseError::fail(format!("program_publish_facts failed: {err}")))?;
        prop_assert_eq!(extracted.len(), 1);
        prop_assert_eq!(&extracted[0], &fact);
        let expected_state = if publish {
            ProgramPublishState::Published
        } else {
            ProgramPublishState::Draft
        };
        prop_assert_eq!(extracted[0].state, expected_state);
    }

    #[test]
    fn prop_program_publish_facts_rejects_malformed_prefixed_values(
        suffix in "[a-z0-9_/-]{1,24}",
        bad_kind in 0_u8..5_u8,
    ) {
        let bad_key = format!("{RECORD_KEY_PREFIX}{suffix}");
        let bad_value = match bad_kind {
            0 => json!(null),
            1 => json!(true),
            2 => json!(42),
            3 => json!("not-a-fact"),
            _ => json!({"unexpected": []}),
        };

        let mut records = Records::new();
        records.insert(bad_key.clone(), bad_value);

        let err = program_publish_facts(&records)
            .err()
            .ok_or_else(|| TestCaseError::fail("malformed publish-state record must fail"))?;
        let msg = format!("{err:#}");
        prop_assert!(
            msg.contains(&bad_key),
            "error message should name offending key {bad_key:?}: {msg}"
        );
    }

    #[test]
    fn prop_program_publish_facts_multi_version_deterministic(
        payload in proptest::collection::vec(any::<u8>(), 1..=48),
        key_seed in any::<[u8; 32]>(),
        name in "[a-z][a-z0-9_-]{0,12}",
        base_version in 1_u64..=5_000_u64,
        flags in proptest::collection::vec(any::<bool>(), 1..=4),
    ) {
        let mut records = Records::new();
        let mut expected = Vec::with_capacity(flags.len());

        for (offset, publish) in flags.iter().copied().enumerate() {
            let offset_u64 = u64::try_from(offset)
                .map_err(|err| TestCaseError::fail(format!("offset conversion failed: {err}")))?;
            let version = base_version.saturating_add(offset_u64);
            let fact = build_fact(payload.clone(), key_seed, &name, version, publish)
                .map_err(TestCaseError::fail)?;
            record_fact(&mut records, &fact)
                .map_err(|err| TestCaseError::fail(format!("record_fact failed: {err}")))?;
            expected.push(fact);
        }

        let first = program_publish_facts(&records)
            .map_err(|err| TestCaseError::fail(format!("first extract failed: {err}")))?;
        let second = program_publish_facts(&records)
            .map_err(|err| TestCaseError::fail(format!("second extract failed: {err}")))?;

        prop_assert_eq!(&first, &second);
        prop_assert_eq!(first.len(), expected.len());
        for fact in &expected {
            prop_assert!(first.contains(fact));
        }
    }
}

#[test]
fn test_program_publish_facts_empty_and_prefix_boundary() -> Result<(), String> {
    let empty = Records::new();
    let facts = program_publish_facts(&empty)
        .map_err(|err| format!("empty records should succeed: {err:#}"))?;
    assert!(facts.is_empty());

    // Keys lacking the trailing '/' of RECORD_KEY_PREFIX are ignored even with arbitrary JSON.
    let mut non_prefixed = Records::new();
    non_prefixed.insert("program-publish".to_owned(), json!("not-prefixed"));
    non_prefixed.insert("count".to_owned(), json!(7));
    let facts = program_publish_facts(&non_prefixed)
        .map_err(|err| format!("non-prefixed records should succeed: {err:#}"))?;
    assert!(facts.is_empty());

    Ok(())
}

#[test]
fn test_program_publish_facts_fails_loudly_when_valid_and_corrupt_coexist() -> Result<(), String> {
    let valid_fact = build_fact(
        b"\0asm\x01\0\0\0 world-records-audit".to_vec(),
        [11_u8; 32],
        "valid-app",
        1,
        true,
    )?;
    let mut records = Records::new();
    record_fact(&mut records, &valid_fact)
        .map_err(|err| format!("record_fact failed: {err:#}"))?;

    let corrupt_key = format!("{RECORD_KEY_PREFIX}corrupt-entry");
    records.insert(corrupt_key.clone(), json!({"state": "published"}));

    let err = program_publish_facts(&records)
        .err()
        .ok_or_else(|| "corrupt entry alongside valid fact must fail loudly".to_owned())?;
    assert!(format!("{err:#}").contains(&corrupt_key));

    Ok(())
}
