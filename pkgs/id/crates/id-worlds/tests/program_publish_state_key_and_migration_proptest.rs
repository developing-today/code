//! Property-based tests for `id_worlds::program_publish_state` keys, migration defaults, and validation.

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::world::{MAX_RECORD_VALUE_BYTES, Records};
use proptest::prelude::*;

fn make_identity(name: String, version: u64) -> ProgramIdentity {
    ProgramIdentity {
        author: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
        name,
        version,
        content_hash: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
            .to_string(),
    }
}

fn arb_tricky_name() -> impl Strategy<Value = String> {
    prop::string::string_regex("[ab%/25F]{1,16}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("a".to_string()).boxed())
}

proptest! {
    #[test]
    fn record_key_escaping_is_injective_for_names_with_percent_and_slash(
        name_a in "[ab%/25F]{1,12}",
        name_b in "[ab%/25F]{1,12}",
        version in 1_u64..10_000,
    ) {
        let id_a = make_identity(name_a.clone(), version);
        let id_b = make_identity(name_b.clone(), version);

        let key_a = record_key(&id_a);
        let key_b = record_key(&id_b);

        prop_assert!(key_a.starts_with(RECORD_KEY_PREFIX));
        prop_assert!(key_b.starts_with(RECORD_KEY_PREFIX));
        prop_assert_eq!(key_a == key_b, name_a == name_b);
    }

    #[test]
    fn draft_fact_round_trips_through_records_and_omits_publication_field(
        name in "[a-z0-9_%/-]{1,24}",
        version in 1_u64..10_000,
    ) {
        let program = make_identity(name, version);
        let fact = ProgramPublishFact::draft(program.clone());
        prop_assert!(fact.validate().is_ok());

        let json_val = serde_json::to_value(&fact);
        prop_assert!(json_val.is_ok());
        if let Ok(val) = json_val {
            prop_assert!(val.get("publication").is_none());
            let parsed = parse_fact(&val);
            prop_assert!(parsed.is_ok());
            if let Ok(parsed_fact) = parsed {
                prop_assert_eq!(parsed_fact, fact.clone());
            }
        }

        let mut records = Records::new();
        prop_assert!(record_fact(&mut records, &fact).is_ok());
        prop_assert_eq!(records.len(), 1);

        let loaded = fact_in(&records, &program);
        prop_assert!(loaded.is_ok());
        if let Ok(opt_fact) = loaded {
            prop_assert_eq!(opt_fact, Some(fact));
        }

        let state = state_in(&records, &program);
        prop_assert!(state.is_ok());
        if let Ok(st) = state {
            prop_assert_eq!(st, ProgramPublishState::Draft);
        }
    }

    #[test]
    fn missing_record_defaults_to_draft_without_mutating_records(
        name_a in "[a-z0-9_-]{1,16}",
        name_b in "[a-z0-9_-]{1,16}",
        version_a in 1_u64..500,
        version_b in 501_u64..1000,
    ) {
        let mut records = Records::new();
        let other = make_identity(name_b, version_b);
        let other_fact = ProgramPublishFact::draft(other);
        prop_assert!(record_fact(&mut records, &other_fact).is_ok());

        let query = make_identity(name_a, version_a);
        let before_len = records.len();
        let loaded = fact_in(&records, &query);
        prop_assert!(loaded.is_ok());
        if let Ok(opt_fact) = loaded {
            prop_assert!(opt_fact.is_none());
        }
        let state = state_in(&records, &query);
        prop_assert!(state.is_ok());
        if let Ok(st) = state {
            prop_assert_eq!(st, ProgramPublishState::Draft);
        }
        prop_assert_eq!(records.len(), before_len);
    }

    #[test]
    fn invalid_facts_unknown_fields_and_key_spoofing_are_rejected(
        name_a in "[a-z]{1,12}",
        name_b in "[a-z]{1,12}",
        version in 1_u64..500,
    ) {
        let id_a = make_identity(name_a, version);
        let id_b = make_identity(name_b, version + 1);

        // Published fact without a BundleRecord must fail validation and parse_fact.
        let missing_record_fact = ProgramPublishFact {
            program: id_a.clone(),
            state: ProgramPublishState::Published,
            publication: None,
        };
        prop_assert!(missing_record_fact.validate().is_err());
        if let Ok(val) = serde_json::to_value(&missing_record_fact) {
            prop_assert!(parse_fact(&val).is_err());
        }

        // Unknown JSON field must fail deny_unknown_fields deserialization.
        let mut draft_val = serde_json::json!({
            "program": id_a,
            "state": "draft",
            "extra_unexpected_field": true
        });
        prop_assert!(parse_fact(&draft_val).is_err());
        let _ = draft_val.take();

        // Key spoofing: storing id_b's valid draft fact under id_a's key must error on read.
        let mut records = Records::new();
        let fact_b = ProgramPublishFact::draft(id_b);
        if let Ok(val_b) = serde_json::to_value(&fact_b) {
            records.insert(record_key(&id_a), val_b);
            prop_assert!(fact_in(&records, &id_a).is_err());
            prop_assert!(state_in(&records, &id_a).is_err());
        }

        // Oversized draft fact exceeding MAX_RECORD_VALUE_BYTES must be rejected by record_fact.
        let oversized_name = "x".repeat(MAX_RECORD_VALUE_BYTES.saturating_add(64));
        let oversized_fact = ProgramPublishFact::draft(make_identity(oversized_name, version));
        let mut cap_records = Records::new();
        prop_assert!(record_fact(&mut cap_records, &oversized_fact).is_err());
        prop_assert!(cap_records.is_empty());
    }
}
