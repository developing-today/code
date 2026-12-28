//! Complementary property-based tests for `id_worlds::program_publish_state` (Refs #20785).
//!
//! Covers `record_key` 4-segment escaping under arbitrary `%` and `/` characters, `parse_fact`
//! rejection of unknown fields, invalid states, and tampered `BundleRecord` signatures,
//! multi-version `Records` isolation across `Draft` -> `Published` -> `Draft` transitions,
//! and `MAX_RECORD_VALUE_BYTES` refusal leaving `Records` unchanged.

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramIdentity, ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::world::{MAX_RECORD_VALUE_BYTES, Records};
use proptest::prelude::*;

fn bundle_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,14}"
}

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn slash_percent_name_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9/%._-]{1,24}"
}

proptest! {
    #[test]
    fn prop_record_key_escaping_always_yields_four_segments(
        author in hex64_strategy(),
        content_hash in hex64_strategy(),
        version in any::<u64>(),
        name in slash_percent_name_strategy(),
    ) {
        let id = ProgramIdentity {
            author: author.clone(),
            name: name.clone(),
            version,
            content_hash: content_hash.clone(),
        };
        let key = record_key(&id);
        let suffix = key
            .strip_prefix(RECORD_KEY_PREFIX)
            .ok_or_else(|| TestCaseError::fail("record_key missing prefix"))?;
        let segments: Vec<&str> = suffix.split('/').collect();
        prop_assert_eq!(segments.len(), 4);
        prop_assert_eq!(segments[0], author.as_str());
        let expected_name = name.replace('%', "%25").replace('/', "%2F");
        prop_assert_eq!(segments[1], expected_name.as_str());
        let expected_version = version.to_string();
        prop_assert_eq!(segments[2], expected_version.as_str());
        prop_assert_eq!(segments[3], content_hash.as_str());
    }

    #[test]
    fn prop_parse_fact_rejects_unknown_fields_bad_state_and_tampered_bundle_sig(
        seed_byte in 1u8..250u8,
        name in bundle_name_strategy(),
        version in 1u64..500u64,
        extra_key in "[a-z]{3,10}",
    ) {
        prop_assume!(extra_key != "program" && extra_key != "state" && extra_key != "publication");
        let signing_key = SigningKey::from_bytes(&[seed_byte; 32]);
        let bundle = export(
            b"\0asm\x01\0\0\0publish-state-test".to_vec(),
            ProgramSpec {
                name: &name,
                version,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &signing_key,
        )
        .map_err(|e| TestCaseError::fail(format!("export failed: {e}")))?;

        let fact = ProgramPublishFact::published(bundle.identity(), bundle.record())
            .map_err(|e| TestCaseError::fail(format!("published failed: {e}")))?;
        let base_val = serde_json::to_value(&fact)
            .map_err(|e| TestCaseError::fail(format!("to_value failed: {e}")))?;

        // 1. Unknown top-level field is rejected by #[serde(deny_unknown_fields)].
        let mut with_unknown = base_val.clone();
        if let Some(obj) = with_unknown.as_object_mut() {
            obj.insert(extra_key, serde_json::Value::Bool(true));
        }
        prop_assert!(parse_fact(&with_unknown).is_err());

        // 2. Invalid state string (e.g. a hypothetical third state "scheduled") is rejected.
        let mut bad_state = base_val.clone();
        if let Some(obj) = bad_state.as_object_mut() {
            obj.insert("state".to_owned(), serde_json::Value::String("scheduled".to_owned()));
        }
        prop_assert!(parse_fact(&bad_state).is_err());

        // 3. Tampering with the carried BundleRecord signature fails parse_fact verification.
        let mut tampered_record = bundle.record();
        let repl = if tampered_record.bundle_signature.starts_with('0') { "1" } else { "0" };
        tampered_record.bundle_signature.replace_range(0..1, repl);
        let tampered_fact = ProgramPublishFact {
            program: bundle.identity(),
            state: ProgramPublishState::Published,
            publication: Some(tampered_record),
        };
        let tampered_val = serde_json::to_value(&tampered_fact)
            .map_err(|e| TestCaseError::fail(format!("to_value tampered failed: {e}")))?;
        prop_assert!(parse_fact(&tampered_val).is_err());
    }

    #[test]
    fn prop_multi_version_transitions_preserve_sibling_isolation(
        seed_byte in 1u8..250u8,
        name in bundle_name_strategy(),
        v1 in 1u64..1000u64,
    ) {
        let v2 = v1.saturating_add(1);
        let signing_key = SigningKey::from_bytes(&[seed_byte; 32]);

        let b1 = export(
            b"\0asm\x01\0\0\0v1".to_vec(),
            ProgramSpec {
                name: &name,
                version: v1,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &signing_key,
        )
        .map_err(|e| TestCaseError::fail(format!("b1 export failed: {e}")))?;
        let b2 = export(
            b"\0asm\x01\0\0\0v2".to_vec(),
            ProgramSpec {
                name: &name,
                version: v2,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &signing_key,
        )
        .map_err(|e| TestCaseError::fail(format!("b2 export failed: {e}")))?;

        let id1 = b1.identity();
        let id2 = b2.identity();
        let mut records = Records::new();

        // Publish v1 while v2 remains absent (reads as Draft).
        let pub1 = ProgramPublishFact::published(id1.clone(), b1.record())
            .map_err(|e| TestCaseError::fail(format!("pub1 failed: {e}")))?;
        record_fact(&mut records, &pub1)
            .map_err(|e| TestCaseError::fail(format!("record pub1 failed: {e}")))?;
        prop_assert_eq!(
            state_in(&records, &id1).map_err(|e| TestCaseError::fail(format!("{e}")))?,
            ProgramPublishState::Published
        );
        prop_assert_eq!(
            state_in(&records, &id2).map_err(|e| TestCaseError::fail(format!("{e}")))?,
            ProgramPublishState::Draft
        );
        prop_assert!(
            fact_in(&records, &id2)
                .map_err(|e| TestCaseError::fail(format!("{e}")))?
                .is_none()
        , "expected TestCaseError::fail");

        // Publish v2, then revert v1 to Draft; v2 must remain Published.
        let pub2 = ProgramPublishFact::published(id2.clone(), b2.record())
            .map_err(|e| TestCaseError::fail(format!("pub2 failed: {e}")))?;
        record_fact(&mut records, &pub2)
            .map_err(|e| TestCaseError::fail(format!("record pub2 failed: {e}")))?;
        let draft1 = ProgramPublishFact::draft(id1.clone());
        record_fact(&mut records, &draft1)
            .map_err(|e| TestCaseError::fail(format!("record draft1 failed: {e}")))?;

        prop_assert_eq!(
            state_in(&records, &id1).map_err(|e| TestCaseError::fail(format!("{e}")))?,
            ProgramPublishState::Draft
        );
        prop_assert_eq!(
            fact_in(&records, &id1).map_err(|e| TestCaseError::fail(format!("{e}")))?,
            Some(draft1)
        );
        prop_assert_eq!(
            state_in(&records, &id2).map_err(|e| TestCaseError::fail(format!("{e}")))?,
            ProgramPublishState::Published
        );
        prop_assert_eq!(
            fact_in(&records, &id2).map_err(|e| TestCaseError::fail(format!("{e}")))?,
            Some(pub2)
        );
    }

    #[test]
    fn prop_record_fact_refuses_oversized_fact_without_mutating_records(
        author in hex64_strategy(),
        content_hash in hex64_strategy(),
        version in any::<u64>(),
        extra in 1usize..64usize,
    ) {
        let oversized_id = ProgramIdentity {
            author,
            name: "x".repeat(MAX_RECORD_VALUE_BYTES.saturating_add(extra)),
            version,
            content_hash,
        };
        let oversized_fact = ProgramPublishFact::draft(oversized_id.clone());
        let mut records = Records::new();
        prop_assert!(record_fact(&mut records, &oversized_fact).is_err());
        prop_assert!(records.get(&record_key(&oversized_id)).is_none());
    }
}
