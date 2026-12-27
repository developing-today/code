//! Deep property-based invariants for `id_worlds::world_records`
//! (`program_publish_facts` receipt-side filtering, validation, and error handling).
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world_records.rs`
//! Run: `20261227-163416` (`Gemini`, `Refs #20785`).

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, record_fact,
};
use id_worlds::world::Records;
use id_worlds::world_records::program_publish_facts;
use proptest::prelude::*;

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}".prop_map(|s| s)
}

fn program_name_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,19}".prop_map(|s| s)
}

fn identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        hex64_strategy(),
        program_name_strategy(),
        0_u64..=10_000_u64,
        hex64_strategy(),
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

fn non_publish_key_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_.-]{1,24}"
        .prop_filter("must not start with publish prefix", |k| {
            !k.starts_with(RECORD_KEY_PREFIX)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_program_publish_facts_extracts_valid_drafts_and_ignores_unrelated_keys(
        identities in prop::collection::vec(identity_strategy(), 0..8),
        noise_keys in prop::collection::vec(non_publish_key_strategy(), 0..8),
        noise_val in any::<i64>(),
    ) {
        let mut records = Records::new();
        for k in &noise_keys {
            records.insert(k.clone(), serde_json::json!({ "noise": noise_val }));
        }

        let mut expected_count = 0_usize;
        let mut seen_keys = std::collections::BTreeSet::new();
        for id in &identities {
            let fact = ProgramPublishFact::draft(id.clone());
            let prev_len = records.len();
            if record_fact(&mut records, &fact).is_err() {
                return Err(TestCaseError::fail("record_fact for valid draft failed"));
            }
            if records.len() > prev_len && seen_keys.insert((
                id.author.clone(),
                id.name.clone(),
                id.version,
                id.content_hash.clone(),
            )) {
                expected_count += 1;
            }
        }

        let Ok(parsed) = program_publish_facts(&records) else {
            return Err(TestCaseError::fail("program_publish_facts failed on valid records"));
        };
        prop_assert_eq!(parsed.len(), expected_count);
        for fact in &parsed {
            prop_assert_eq!(fact.state, ProgramPublishState::Draft);
            prop_assert!(fact.publication.is_none());
            prop_assert!(fact.validate().is_ok());
        }
    }

    #[test]
    fn prop_program_publish_facts_rejects_malformed_or_inconsistent_publish_entries(
        suffix in "[a-z0-9/_-]{1,24}",
        id in identity_strategy(),
        bad_payload in prop_oneof![
            Just(serde_json::json!(null)),
            Just(serde_json::json!(42)),
            Just(serde_json::json!("not-a-fact")),
            Just(serde_json::json!({"unknown": true})),
        ],
    ) {
        let mut records = Records::new();
        let bad_key = format!("{RECORD_KEY_PREFIX}{suffix}");
        records.insert(bad_key.clone(), bad_payload);
        prop_assert!(program_publish_facts(&records).is_err());

        // A "published" fact missing its BundleRecord must also be rejected.
        let mut forged = Records::new();
        let forged_val = serde_json::json!({
            "program": id,
            "state": "published",
        });
        forged.insert(bad_key, forged_val);
        prop_assert!(program_publish_facts(&forged).is_err());
    }

    #[test]
    fn prop_program_publish_facts_is_deterministic_and_empty_when_no_prefix(
        noise_keys in prop::collection::vec(non_publish_key_strategy(), 0..12),
    ) {
        let mut records = Records::new();
        for (idx, k) in noise_keys.iter().enumerate() {
            records.insert(k.clone(), serde_json::json!(idx));
        }
        let Ok(first) = program_publish_facts(&records) else {
            return Err(TestCaseError::fail("unexpected error on non-prefixed records"));
        };
        let Ok(second) = program_publish_facts(&records) else {
            return Err(TestCaseError::fail("unexpected error on second scan"));
        };
        prop_assert!(first.is_empty());
        prop_assert_eq!(first, second);
    }
}
