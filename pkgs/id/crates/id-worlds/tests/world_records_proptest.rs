//! Property-based integration tests for `id_worlds::world_records::program_publish_facts`.

use std::collections::BTreeSet;
use std::time::Instant;

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, record_fact, record_key,
};
use id_worlds::world::Records;
use id_worlds::world_records::program_publish_facts;
use proptest::prelude::*;

fn arb_hex64() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn arb_program_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._-]{0,18}"
}

fn arb_program_identity() -> impl Strategy<Value = ProgramIdentity> {
    (arb_hex64(), arb_program_name(), any::<u64>(), arb_hex64()).prop_map(
        |(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        },
    )
}

fn arb_unrelated_key() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,16}".prop_filter("must not use publish-state prefix", |key| {
        !key.starts_with(RECORD_KEY_PREFIX)
    })
}

proptest! {
    #[test]
    fn program_publish_facts_ignores_all_non_prefixed_records(
        unrelated in prop::collection::btree_map(arb_unrelated_key(), any::<i64>(), 0..20),
    ) {
        let mut records = Records::new();
        for (key, value) in unrelated {
            records.insert(key, serde_json::json!(value));
        }
        let facts = program_publish_facts(&records)
            .map_err(|err| TestCaseError::fail(format!("unexpected error: {err:#}")))?;
        prop_assert!(facts.is_empty());
    }

    #[test]
    fn program_publish_facts_round_trips_recorded_draft_facts_despite_noise(
        identities in prop::collection::vec(arb_program_identity(), 0..12),
        noise in prop::collection::btree_map(arb_unrelated_key(), any::<bool>(), 0..12),
    ) {
        let mut records = Records::new();
        for (key, flag) in noise {
            records.insert(key, serde_json::json!({ "flag": flag }));
        }

        let mut expected_keys = BTreeSet::new();
        for identity in &identities {
            let fact = ProgramPublishFact::draft(identity.clone());
            record_fact(&mut records, &fact)
                .map_err(|err| TestCaseError::fail(format!("record_fact failed: {err:#}")))?;
            expected_keys.insert(record_key(identity));
        }

        let facts = program_publish_facts(&records)
            .map_err(|err| TestCaseError::fail(format!("program_publish_facts failed: {err:#}")))?;
        prop_assert_eq!(facts.len(), expected_keys.len());

        let mut parsed_keys = BTreeSet::new();
        for fact in &facts {
            prop_assert_eq!(fact.state, ProgramPublishState::Draft);
            prop_assert!(fact.publication.is_none());
            parsed_keys.insert(record_key(&fact.program));
        }
        prop_assert_eq!(parsed_keys, expected_keys);
    }

    #[test]
    fn program_publish_facts_rejects_malformed_or_unknown_field_prefixed_entries(
        suffix in "[a-z0-9/_-]{1,24}",
        extra_val in any::<u64>(),
    ) {
        let mut records = Records::new();
        let bad_key = format!("{RECORD_KEY_PREFIX}{suffix}");
        records.insert(bad_key, serde_json::json!({ "unexpected": extra_val }));
        let result = program_publish_facts(&records);
        prop_assert!(result.is_err());
    }

    #[test]
    fn program_publish_facts_rejects_published_state_missing_publication_record(
        identity in arb_program_identity(),
    ) {
        let mut records = Records::new();
        let key = record_key(&identity);
        let forged = serde_json::json!({
            "program": identity,
            "state": "published",
        });
        records.insert(key, forged);
        let result = program_publish_facts(&records);
        prop_assert!(result.is_err());
    }
}

#[test]
fn program_publish_facts_scans_hundreds_of_records_within_budget() {
    let mut records = Records::new();
    for idx in 0..250u64 {
        let identity = ProgramIdentity {
            author: format!("{idx:064x}"),
            name: format!("prog-{idx}"),
            version: idx,
            content_hash: format!("{idx:064x}"),
        };
        let fact = ProgramPublishFact::draft(identity);
        assert!(record_fact(&mut records, &fact).is_ok());
        records.insert(format!("other-{idx}"), serde_json::json!(idx));
    }
    let start = Instant::now();
    let parsed = program_publish_facts(&records);
    assert!(parsed.is_ok());
    if let Ok(facts) = parsed {
        assert_eq!(facts.len(), 250);
    }
    assert!(
        start.elapsed().as_secs() < 5,
        "scanning 500 mixed records should stay well within 5s"
    );
}
