//! Property-based tests for `program_publish_state` and `world_owner_report`.
//!
//! Producer Wave 55 (`20261226-060943`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramIdentity, ProgramSpec, export};
use id_worlds::program_publish_state::{
    ProgramPublishFact, ProgramPublishState, RECORD_KEY_PREFIX, fact_in, parse_fact, record_fact,
    record_key, state_in,
};
use id_worlds::world::Records;
use id_worlds::world_owner_report::{
    PreflightShortfallAccumulator, PreflightShortfallCell, PreflightShortfallError,
    PreflightShortfallKind, PreflightShortfallSample, aggregate_preflight_shortfalls,
};
use proptest::prelude::*;

fn shortfall_kind_strategy() -> impl Strategy<Value = PreflightShortfallKind> {
    prop_oneof![
        Just(PreflightShortfallKind::MissingCapability),
        Just(PreflightShortfallKind::IncompatibleProvider),
        Just(PreflightShortfallKind::InsufficientBudget),
    ]
}

fn sample_strategy() -> impl Strategy<Value = PreflightShortfallSample> {
    (0u8..12, shortfall_kind_strategy()).prop_map(|(pid, kind)| PreflightShortfallSample {
        participant: [pid; 16],
        kind,
    })
}

proptest! {
    #[test]
    fn publish_state_record_key_prefix_and_escaping_injective(
        author in "[0-9a-f]{16}",
        name_a in "[a-z0-9/%_-]{1,16}",
        name_b in "[a-z0-9/%_-]{1,16}",
        version in 1u64..100,
        hash in "[0-9a-f]{16}",
    ) {
        let id_a = ProgramIdentity {
            author: author.clone(),
            name: name_a.clone(),
            version,
            content_hash: hash.clone(),
        };
        let id_b = ProgramIdentity {
            author,
            name: name_b.clone(),
            version,
            content_hash: hash,
        };
        let key_a = record_key(&id_a);
        let key_b = record_key(&id_b);
        prop_assert!(key_a.starts_with(RECORD_KEY_PREFIX));
        prop_assert_eq!(key_a == key_b, name_a == name_b);
    }

    #[test]
    fn publish_state_draft_published_roundtrip_and_invariants(
        key_byte in 1u8..=250,
        name in "[a-z][a-z0-9_-]{1,14}",
        version in 1u64..100,
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
    ) {
        let signer = SigningKey::from_bytes(&[key_byte; 32]);
        let bundle = export(
            payload,
            ProgramSpec {
                name: &name,
                version,
                licence: None,
                description: None,
                categories: &[],
                http_fetch_sources: &[],
                level: None,
            },
            &signer,
        )
        .unwrap();
        let identity = bundle.identity();
        let mut records = Records::new();

        // Unrecorded program defaults to Draft without mutating records.
        prop_assert_eq!(state_in(&records, &identity).unwrap(), ProgramPublishState::Draft);
        prop_assert!(fact_in(&records, &identity).unwrap().is_none());
        prop_assert!(records.is_empty());

        // Draft fact validates and round-trips.
        let draft = ProgramPublishFact::draft(identity.clone());
        prop_assert!(draft.validate().is_ok());
        record_fact(&mut records, &draft).unwrap();
        prop_assert_eq!(fact_in(&records, &identity).unwrap(), Some(draft.clone()));
        prop_assert_eq!(state_in(&records, &identity).unwrap(), ProgramPublishState::Draft);

        // Published fact without record fails validation.
        let invalid_pub = ProgramPublishFact {
            program: identity.clone(),
            state: ProgramPublishState::Published,
            publication: None,
        };
        prop_assert!(invalid_pub.validate().is_err());

        // Draft fact carrying a publication record fails validation.
        let record = bundle.record().clone();
        let invalid_draft = ProgramPublishFact {
            program: identity.clone(),
            state: ProgramPublishState::Draft,
            publication: Some(record.clone()),
        };
        prop_assert!(invalid_draft.validate().is_err());

        // Valid published fact upgrades Draft -> Published and round-trips via parse_fact.
        let published = ProgramPublishFact::published(identity.clone(), record).unwrap();
        record_fact(&mut records, &published).unwrap();
        prop_assert_eq!(fact_in(&records, &identity).unwrap(), Some(published.clone()));
        prop_assert_eq!(state_in(&records, &identity).unwrap(), ProgramPublishState::Published);
        let raw = serde_json::to_value(&published).unwrap();
        prop_assert_eq!(parse_fact(&raw).unwrap(), published);
    }

    #[test]
    fn owner_report_shortfall_threshold_and_budget_suppression(
        samples in proptest::collection::vec(sample_strategy(), 0..40),
        min_participants in 0usize..=6,
        budget in 0usize..=45,
    ) {
        let res = aggregate_preflight_shortfalls(&samples, min_participants, budget);
        if min_participants < 2 {
            prop_assert_eq!(res, Err(PreflightShortfallError::InvalidThreshold));
            return Ok(());
        }
        if samples.len() > budget {
            prop_assert_eq!(res, Err(PreflightShortfallError::TooManySamples));
            // Also verify accumulator poisons finish() after overflow.
            let mut acc = PreflightShortfallAccumulator::new(min_participants, budget).unwrap();
            let mut saw_err = false;
            for &s in &samples {
                if acc.observe(s).is_err() {
                    saw_err = true;
                    break;
                }
            }
            prop_assert!(saw_err);
            prop_assert_eq!(acc.finish(), Err(PreflightShortfallError::TooManySamples));
            return Ok(());
        }

        let mut expected_map: BTreeMap<PreflightShortfallKind, BTreeSet<[u8; 16]>> = BTreeMap::new();
        for s in &samples {
            expected_map.entry(s.kind).or_default().insert(s.participant);
        }
        let expected: Vec<PreflightShortfallCell> = expected_map
            .into_iter()
            .filter_map(|(kind, set)| {
                let participants = set.len();
                (participants >= min_participants)
                    .then_some(PreflightShortfallCell { kind, participants })
            })
            .collect();

        let cells = res.unwrap();
        prop_assert_eq!(cells.clone(), expected);
        for cell in &cells {
            prop_assert!(cell.participants >= min_participants);
        }
        // JSON serialization contains only fixed category labels and participant counts.
        let json_val = serde_json::to_value(&cells).unwrap();
        prop_assert_eq!(json_val.as_array().unwrap().len(), cells.len());
    }
}
