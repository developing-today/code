//! Property-based tests for `world_records::program_publish_facts` and `program_publish_state` keys.

use id_worlds::program_bundle::ProgramIdentity;
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, record_fact, record_key,
    state_in,
};
use id_worlds::world::Records;
use id_worlds::world_records::program_publish_facts;
use proptest::prelude::*;

fn hex_64() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|bytes| bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn program_name() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9._/%-]{1,24}"
}

fn arb_identity() -> impl Strategy<Value = ProgramIdentity> {
    (hex_64(), program_name(), any::<u64>(), hex_64()).prop_map(
        |(author, name, version, content_hash)| ProgramIdentity {
            author,
            name,
            version,
            content_hash,
        },
    )
}

fn non_publish_key() -> impl Strategy<Value = String> {
    "[a-z]{1,8}/[a-z0-9_-]{1,16}".prop_filter("must not collide with publish prefix", |k| {
        !k.starts_with(RECORD_KEY_PREFIX)
    })
}

proptest! {
    #[test]
    fn program_publish_facts_extracts_all_recorded_drafts_and_ignores_unrelated_records(
        identities in prop::collection::vec(arb_identity(), 1..8),
        absent in arb_identity(),
        unrelated in prop::collection::vec((non_publish_key(), any::<i64>()), 0..8),
    ) {
        let mut records = Records::new();
        for (k, v) in unrelated {
            records.insert(k, serde_json::json!({ "value": v }));
        }

        let mut expected_keys = std::collections::BTreeSet::new();
        for id in &identities {
            let fact = ProgramPublishFact::draft(id.clone());
            let rec_res = record_fact(&mut records, &fact);
            prop_assert!(rec_res.is_ok());
            expected_keys.insert(record_key(id));
        }

        let extracted_res = program_publish_facts(&records);
        prop_assert!(extracted_res.is_ok());
        if let Ok(extracted) = extracted_res {
            prop_assert_eq!(extracted.len(), expected_keys.len());
            for fact in &extracted {
                prop_assert_eq!(fact.state, ProgramPublishState::Draft);
                prop_assert!(fact.publication.is_none());
                prop_assert!(expected_keys.contains(&record_key(&fact.program)));
            }
        }

        for id in &identities {
            let found = fact_in(&records, id);
            prop_assert!(found.is_ok());
            if let Ok(opt) = found {
                prop_assert_eq!(opt, Some(ProgramPublishFact::draft(id.clone())));
            }
            let st = state_in(&records, id);
            prop_assert!(st.is_ok());
            if let Ok(state) = st {
                prop_assert_eq!(state, ProgramPublishState::Draft);
            }
        }

        // Absent program versions default safely to Draft without mutating records.
        if !expected_keys.contains(&record_key(&absent)) {
            let absent_fact = fact_in(&records, &absent);
            prop_assert!(absent_fact.is_ok());
            if let Ok(opt) = absent_fact {
                prop_assert!(opt.is_none());
            }
            let absent_state = state_in(&records, &absent);
            prop_assert!(absent_state.is_ok());
            if let Ok(state) = absent_state {
                prop_assert_eq!(state, ProgramPublishState::Draft);
            }
        }
    }

    #[test]
    fn record_key_escaping_is_injective_and_prefixed(
        author in hex_64(),
        name_a in program_name(),
        name_b in program_name(),
        version in any::<u64>(),
        content_hash in hex_64(),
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
    fn program_publish_facts_rejects_malformed_and_inconsistent_prefixed_records(
        id in arb_identity(),
        suffix in "[a-z0-9_-]{1,16}",
        kind in 0_u8..3,
    ) {
        let mut records = Records::new();
        let key = format!("{RECORD_KEY_PREFIX}{suffix}");
        let bad_value = match kind {
            0 => serde_json::json!("not-an-object"),
            1 => serde_json::json!({
                "program": id,
                "state": "published",
            }),
            _ => serde_json::json!({
                "program": id,
                "state": "draft",
                "unexpected_extra_field": true,
            }),
        };
        records.insert(key, bad_value);

        let res = program_publish_facts(&records);
        prop_assert!(res.is_err());
    }
}
