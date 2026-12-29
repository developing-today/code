//! Deep property-based invariants for `id_worlds::program_publish_state`:
//! `record_key` escaping injectivity (`%` and `/`), draft/published validation
//! invariants, migration default (`Draft` on absence), round-trip `record_fact`
//! -> `fact_in` -> `state_in`, and `#[serde(deny_unknown_fields)]` rejection.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/program_publish_state.rs`.
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::world::Records;
use proptest::prelude::*;

fn hex64_strategy() -> impl Strategy<Value = String> {
    "[0-9a-f]{64}"
}

fn program_name_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_%/-]{1,24}"
}

fn version_strategy() -> impl Strategy<Value = u64> {
    // ProgramIdentity.version is a numeric version counter.
    0u64..=1_000_000
}

fn program_identity_strategy() -> impl Strategy<Value = ProgramIdentity> {
    (
        hex64_strategy(),
        program_name_strategy(),
        version_strategy(),
        hex64_strategy(),
    )
        .prop_map(|(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn record_key_prefix_and_percent_slash_escaping_are_injective(
        author in hex64_strategy(),
        name_a in program_name_strategy(),
        name_b in program_name_strategy(),
        version in version_strategy(),
        content_hash in hex64_strategy(),
    ) {
        let prog_a = ProgramIdentity {
            author: author.clone(),
            name: name_a.clone(),
            version,
            content_hash: content_hash.clone(),
        };
        let prog_b = ProgramIdentity {
            author,
            name: name_b.clone(),
            version,
            content_hash,
        };
        let key_a = record_key(&prog_a);
        let key_b = record_key(&prog_b);

        prop_assert!(key_a.starts_with(RECORD_KEY_PREFIX));
        prop_assert!(key_b.starts_with(RECORD_KEY_PREFIX));
        // Exactly 4 slash-separated segments after RECORD_KEY_PREFIX.
        let tail_a = key_a.strip_prefix(RECORD_KEY_PREFIX).unwrap_or("");
        prop_assert_eq!(tail_a.split('/').count(), 4);
        prop_assert_eq!(key_a == key_b, name_a == name_b);
    }

    #[test]
    fn draft_fact_roundtrips_and_absence_defaults_to_draft(
        program in program_identity_strategy(),
        other in program_identity_strategy(),
    ) {
        let mut records = Records::new();
        // Absence reads as Draft without mutating records.
        prop_assert_eq!(fact_in(&records, &program).ok(), Some(None));
        prop_assert_eq!(state_in(&records, &program).ok(), Some(ProgramPublishState::Draft));
        prop_assert!(records.is_empty());

        let draft = ProgramPublishFact::draft(program.clone());
        prop_assert!(draft.validate().is_ok());
        prop_assert!(record_fact(&mut records, &draft).is_ok());
        prop_assert_eq!(fact_in(&records, &program).ok(), Some(Some(draft.clone())));
        prop_assert_eq!(state_in(&records, &program).ok(), Some(ProgramPublishState::Draft));

        // Published fact without a BundleRecord must always fail validation.
        let invalid_published = ProgramPublishFact {
            program: program.clone(),
            state: ProgramPublishState::Published,
            publication: None,
        };
        prop_assert!(invalid_published.validate().is_err());
        prop_assert!(record_fact(&mut records, &invalid_published).is_err());

        // Unknown JSON field must be rejected by parse_fact (deny_unknown_fields).
        let mut encoded = serde_json::to_value(&draft).unwrap_or_default();
        if let Some(obj) = encoded.as_object_mut() {
            obj.insert("unexpected_extra".to_owned(), serde_json::json!(true));
        }
        prop_assert!(parse_fact(&encoded).is_err());

        // Placing another program's fact under `program`'s key must surface an error.
        if other != program {
            let other_val = serde_json::to_value(ProgramPublishFact::draft(other)).unwrap_or_default();
            records.insert(record_key(&program), other_val);
            prop_assert!(fact_in(&records, &program).is_err());
            prop_assert!(state_in(&records, &program).is_err());
        }
    }
}
