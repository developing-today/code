//! Property-based tests for [`id_worlds::program_publish_state`] key escaping,
//! draft/published validation invariants, migration defaults, and collision checks.
//!
//! Refs #20785.

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact,
    record_fact, record_key, state_in,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn arb_program_identity() -> impl Strategy<Value = ProgramIdentity> {
    (
        "[a-f0-9]{8,16}",
        "[a-zA-Z0-9._/%-]{1,24}",
        any::<u64>(),
        "[a-f0-9]{8,16}",
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

proptest! {
    #[test]
    fn record_key_prefix_and_name_escaping_are_injective(
        author in "[a-f0-9]{8,16}",
        name_a in "[a-zA-Z0-9._/%-]{1,24}",
        name_b in "[a-zA-Z0-9._/%-]{1,24}",
        version in any::<u64>(),
        content_hash in "[a-f0-9]{8,16}",
    ) {
        let id_a = ProgramIdentity {
            author: author.clone(),
            name: name_a.clone(),
            version,
            content_hash: content_hash.clone(),
        };
        let id_b = ProgramIdentity {
            author,
            name: name_b.clone(),
            version,
            content_hash,
        };
        let key_a = record_key(&id_a);
        let key_b = record_key(&id_b);

        prop_assert!(key_a.starts_with(RECORD_KEY_PREFIX));
        prop_assert!(key_b.starts_with(RECORD_KEY_PREFIX));
        prop_assert_eq!(key_a == key_b, name_a == name_b);
    }

    #[test]
    fn draft_fact_round_trips_and_absent_records_default_to_draft(
        program in arb_program_identity(),
    ) {
        let mut records = Records::new();

        // Migration default: absent record reads as None / Draft.
        match fact_in(&records, &program) {
            Ok(found) => prop_assert_eq!(found, None),
            Err(err) => prop_assert!(false, "absent fact_in should succeed, got {err}"),
        }
        match state_in(&records, &program) {
            Ok(state) => prop_assert_eq!(state, ProgramPublishState::Draft),
            Err(err) => prop_assert!(false, "absent state_in should succeed, got {err}"),
        }

        let draft = ProgramPublishFact::draft(program.clone());
        prop_assert!(draft.validate().is_ok());
        prop_assert!(record_fact(&mut records, &draft).is_ok());

        match fact_in(&records, &program) {
            Ok(found) => prop_assert_eq!(found, Some(draft.clone())),
            Err(err) => prop_assert!(false, "recorded draft fact_in failed: {err}"),
        }
        match state_in(&records, &program) {
            Ok(state) => prop_assert_eq!(state, ProgramPublishState::Draft),
            Err(err) => prop_assert!(false, "recorded draft state_in failed: {err}"),
        }

        if let Some(raw_val) = records.get(&record_key(&program)) {
            match parse_fact(raw_val) {
                Ok(parsed) => prop_assert_eq!(parsed, draft),
                Err(err) => prop_assert!(false, "parse_fact on recorded draft failed: {err}"),
            }
        } else {
            prop_assert!(false, "record_fact did not insert under record_key");
        }
    }

    #[test]
    fn published_fact_without_record_is_rejected(program in arb_program_identity()) {
        let invalid = ProgramPublishFact {
            program,
            state: ProgramPublishState::Published,
            publication: None,
        };
        prop_assert!(invalid.validate().is_err());

        let mut records = Records::new();
        prop_assert!(record_fact(&mut records, &invalid).is_err());
        prop_assert!(records.is_empty());

        if let Ok(raw_val) = serde_json::to_value(&invalid) {
            prop_assert!(parse_fact(&raw_val).is_err());
        }
    }

    #[test]
    fn fact_in_detects_mismatched_program_under_key(
        program_a in arb_program_identity(),
        program_b in arb_program_identity(),
    ) {
        prop_assume!(program_a != program_b);
        let draft_b = ProgramPublishFact::draft(program_b);
        let value_b = match serde_json::to_value(&draft_b) {
            Ok(v) => v,
            Err(err) => {
                prop_assert!(false, "serialize draft failed: {err}");
                return Ok(());
            }
        };

        let mut records = Records::new();
        records.insert(record_key(&program_a), value_b);

        prop_assert!(fact_in(&records, &program_a).is_err());
        prop_assert!(state_in(&records, &program_a).is_err());
    }
}
