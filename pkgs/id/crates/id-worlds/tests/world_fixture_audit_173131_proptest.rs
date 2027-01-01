//! Property-based and boundary integration tests for `id_worlds::world_fixture`.
//!
//! Covers canonical JSONL `encode`/`decode` round-trips across complete and
//! partial windows with interleaved `System` events, `first_divergence`
//! reflexivity/symmetry/ordering, `check_module` hash verification, window
//! validation failures, and `Verification`/`Divergence` boundaries.

use std::collections::BTreeMap;

use id_worlds::world::Records;
use id_worlds::world_fixture::{
    Divergence, FIXTURE_VERSION, FixtureEvent, FixtureHeader, INSTALL_NAME, MAX_FIXTURE_BYTES,
    NOTIFICATION_NAME, RecordSnapshot, Replayed, Verdict, Verification, check_module, decode,
    encode, first_divergence,
};
use id_worlds::world_session::module_hash;
use proptest::prelude::*;
use serde_json::Value;

fn ascii_text_strategy(max_len: usize) -> impl Strategy<Value = String> {
    prop::collection::vec(0x20u8..=0x7eu8, 0..=max_len)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn non_empty_id_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn record_key_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::from("alpha")),
        Just(String::from("beta")),
        Just(String::from("gamma")),
        Just(String::from("score")),
    ]
}

fn record_value_strategy() -> impl Strategy<Value = Value> {
    prop_oneof![
        (0i64..100i64).prop_map(Value::from),
        any::<bool>().prop_map(Value::from),
        ascii_text_strategy(12).prop_map(Value::from),
    ]
}

fn records_strategy() -> impl Strategy<Value = Records> {
    prop::collection::btree_map(record_key_strategy(), record_value_strategy(), 0..=4)
}

fn snapshot_strategy() -> impl Strategy<Value = RecordSnapshot> {
    (1u64..1_000u64, records_strategy())
        .prop_map(|(sequence, records)| RecordSnapshot { sequence, records })
}

#[derive(Clone, Debug)]
enum EventSpec {
    Chat { participant_id: u64, text: String },
    Input { participant_id: u64, bytes: Vec<u8> },
    Other { name: String },
    System { event: String },
}

fn event_spec_strategy() -> impl Strategy<Value = EventSpec> {
    prop_oneof![
        (any::<u64>(), ascii_text_strategy(24)).prop_map(|(participant_id, text)| {
            EventSpec::Chat {
                participant_id,
                text,
            }
        }),
        (any::<u64>(), prop::collection::vec(any::<u8>(), 0..=24)).prop_map(
            |(participant_id, bytes)| EventSpec::Input {
                participant_id,
                bytes
            }
        ),
        prop_oneof![
            Just(String::from(INSTALL_NAME)),
            Just(String::from(NOTIFICATION_NAME)),
            non_empty_id_strategy(),
        ]
        .prop_map(|name| EventSpec::Other { name }),
        ascii_text_strategy(24).prop_map(|event| EventSpec::System { event }),
    ]
}

fn build_events_and_last_seq(
    start_seq: u64,
    specs: Vec<EventSpec>,
) -> (Vec<FixtureEvent>, Option<u64>) {
    let mut next_seq = start_seq;
    let mut last_seq = None;
    let mut events = Vec::with_capacity(specs.len());
    for spec in specs {
        match spec {
            EventSpec::Chat {
                participant_id,
                text,
            } => {
                events.push(FixtureEvent::Chat {
                    sequence: next_seq,
                    participant_id,
                    text,
                });
                last_seq = Some(next_seq);
                next_seq = next_seq.saturating_add(1);
            }
            EventSpec::Input {
                participant_id,
                bytes,
            } => {
                events.push(FixtureEvent::Input {
                    sequence: next_seq,
                    participant_id,
                    bytes,
                });
                last_seq = Some(next_seq);
                next_seq = next_seq.saturating_add(1);
            }
            EventSpec::Other { name } => {
                events.push(FixtureEvent::Other {
                    sequence: next_seq,
                    name,
                });
                last_seq = Some(next_seq);
                next_seq = next_seq.saturating_add(1);
            }
            EventSpec::System { event } => {
                events.push(FixtureEvent::System { event });
            }
        }
    }
    (events, last_seq)
}

proptest! {
    #[test]
    fn prop_encode_decode_roundtrip_and_determinism_for_complete_and_partial_windows(
        world_id in non_empty_id_strategy(),
        module_hash_opt in prop::option::of(non_empty_id_strategy()),
        records_opt in prop::option::of(records_strategy()),
        complete in any::<bool>(),
        partial_start in 1u64..1_000u64,
        partial_head_extra in 0u64..100u64,
        specs in prop::collection::vec(event_spec_strategy(), 0..=16),
    ) {
        let start_seq = if complete { 1 } else { partial_start };
        let (events, last_seq) = build_events_and_last_seq(start_seq, specs);
        let current_sequence = match last_seq {
            Some(last) => {
                if complete {
                    last
                } else {
                    last.saturating_add(partial_head_extra)
                }
            }
            None => {
                if complete {
                    0
                } else {
                    partial_head_extra
                }
            }
        };

        let header = FixtureHeader {
            world_id,
            module_hash: module_hash_opt,
            current_sequence,
            complete,
            records: records_opt,
        };

        let encoded_a = encode(&header, &events);
        let encoded_b = encode(&header, &events);
        prop_assert_eq!(&encoded_a, &encoded_b);

        let Ok(decoded) = decode(&encoded_a) else {
            return Err(TestCaseError::fail("decode failed on canonically encoded fixture"));
        };
        prop_assert_eq!(&decoded.header, &header);
        prop_assert_eq!(&decoded.events, &events);

        let reencoded = encode(&decoded.header, &decoded.events);
        prop_assert_eq!(&reencoded, &encoded_a);
    }

    #[test]
    fn prop_first_divergence_reflexivity_symmetry_and_display(
        first in prop::collection::vec(snapshot_strategy(), 0..=8),
        second in prop::collection::vec(snapshot_strategy(), 0..=8),
    ) {
        prop_assert_eq!(first_divergence(&first, &first), None);
        prop_assert_eq!(first_divergence(&second, &second), None);

        let div_ab = first_divergence(&first, &second);
        let div_ba = first_divergence(&second, &first);

        prop_assert_eq!(div_ab.is_some(), div_ba.is_some());
        if let (Some(ab), Some(ba)) = (div_ab, div_ba) {
            prop_assert_eq!(ab.sequence, ba.sequence);
            prop_assert_eq!(&ab.key, &ba.key);
            prop_assert_eq!(&ab.first, &ba.second);
            prop_assert_eq!(&ab.second, &ba.first);

            let rendered = format!("{ab}");
            let expected_seq = format!("sequence {}", ab.sequence);
            prop_assert!(rendered.contains(&expected_seq));
            prop_assert!(rendered.contains(&ab.key));
        }
    }

    #[test]
    fn prop_check_module_accepts_exact_hash_and_rejects_mismatched_or_missing(
        wasm_a in prop::collection::vec(any::<u8>(), 0..=64),
        wasm_b in prop::collection::vec(any::<u8>(), 0..=64),
    ) {
        let hash_a = module_hash(&wasm_a);
        let hash_b = module_hash(&wasm_b);
        let header = FixtureHeader {
            world_id: String::from("world-a"),
            module_hash: Some(hash_a.clone()),
            current_sequence: 0,
            complete: true,
            records: None,
        };

        prop_assert!(check_module(&header, &wasm_a).is_ok());
        prop_assert_eq!(check_module(&header, &wasm_b).is_ok(), hash_a == hash_b);

        let no_module_header = FixtureHeader {
            module_hash: None,
            ..header
        };
        prop_assert!(check_module(&no_module_header, &wasm_a).is_err());
    }

    #[test]
    fn prop_decode_rejects_sequence_gaps_and_undersized_header_sequence(
        gap_size in 1u64..10u64,
        participant_id in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let gap_events = vec![
            FixtureEvent::Input {
                sequence: 1,
                participant_id,
                bytes: payload.clone(),
            },
            FixtureEvent::Input {
                sequence: 2u64.saturating_add(gap_size),
                participant_id,
                bytes: payload,
            },
        ];
        let gap_header = FixtureHeader {
            world_id: String::from("gap-world"),
            module_hash: None,
            current_sequence: 2u64.saturating_add(gap_size),
            complete: true,
            records: None,
        };
        let gap_encoded = encode(&gap_header, &gap_events);
        prop_assert!(decode(&gap_encoded).is_err());

        let contiguous_events = vec![
            FixtureEvent::Chat {
                sequence: 1,
                participant_id,
                text: String::from("one"),
            },
            FixtureEvent::Chat {
                sequence: 2,
                participant_id,
                text: String::from("two"),
            },
        ];
        let undersized_header = FixtureHeader {
            world_id: String::from("short-head"),
            module_hash: None,
            current_sequence: 1,
            complete: false,
            records: None,
        };
        let undersized_encoded = encode(&undersized_header, &contiguous_events);
        prop_assert!(decode(&undersized_encoded).is_err());
    }
}

#[test]
fn decode_rejects_empty_blank_lines_duplicate_keys_and_wrong_version() -> Result<(), String> {
    if FIXTURE_VERSION != 1
        || MAX_FIXTURE_BYTES != 128 * 1024 * 1024
        || INSTALL_NAME != "program_installed"
        || NOTIFICATION_NAME != "notification"
    {
        return Err(String::from(
            "world_fixture public constants diverged from contract",
        ));
    }

    if decode("").is_ok() {
        return Err(String::from("empty fixture must be rejected"));
    }

    let valid_header = FixtureHeader {
        world_id: String::from("w"),
        module_hash: None,
        current_sequence: 1,
        complete: true,
        records: None,
    };
    let valid_event = FixtureEvent::Chat {
        sequence: 1,
        participant_id: 7,
        text: String::from("hi"),
    };
    let valid_text = encode(&valid_header, &[valid_event]);
    let with_blank = format!("{valid_text}\n");
    if decode(&with_blank).is_ok() {
        return Err(String::from(
            "fixture with trailing blank line must be rejected",
        ));
    }

    let bad_version = format!(
        "{{\"fixture\":{},\"world\":\"w\",\"module_hash\":null,\"current_sequence\":0,\"complete\":true,\"records\":null}}\n",
        FIXTURE_VERSION + 1
    );
    if decode(&bad_version).is_ok() {
        return Err(String::from("unsupported fixture version must be rejected"));
    }

    let dup_header_key = "{\"fixture\":1,\"fixture\":1,\"world\":\"w\",\"module_hash\":null,\"current_sequence\":0,\"complete\":true,\"records\":null}\n";
    if decode(dup_header_key).is_ok() {
        return Err(String::from("duplicate header JSON key must be rejected"));
    }

    let bad_system_seq = "{\"fixture\":1,\"world\":\"w\",\"module_hash\":null,\"current_sequence\":1,\"complete\":false,\"records\":null}\n{\"sequence\":1,\"participant_id\":0,\"kind\":\"system\",\"event\":\"tick\"}\n";
    if decode(bad_system_seq).is_ok() {
        return Err(String::from("sequenced system event must be rejected"));
    }

    Ok(())
}

#[test]
fn missing_step_divergence_and_verification_is_deterministic_boundaries() -> Result<(), String> {
    let sys = FixtureEvent::System {
        event: String::from("{}"),
    };
    let other = FixtureEvent::Other {
        sequence: 42,
        name: String::from(INSTALL_NAME),
    };
    if sys.sequence() != 0 || other.sequence() != 42 {
        return Err(String::from("FixtureEvent::sequence() mismatch"));
    }

    let empty_extra = [RecordSnapshot {
        sequence: 3,
        records: BTreeMap::new(),
    }];
    let Some(empty_div) = first_divergence(&empty_extra, &[]) else {
        return Err(String::from("extra empty snapshot must report divergence"));
    };
    if empty_div.sequence != 3
        || empty_div.key != "<records>"
        || empty_div.first.is_some()
        || empty_div.second.is_some()
    {
        return Err(format!("unexpected empty-step divergence: {empty_div:?}"));
    }

    let mut non_empty_records = BTreeMap::new();
    non_empty_records.insert(String::from("b_key"), Value::from(2));
    non_empty_records.insert(String::from("a_key"), Value::from(1));
    let non_empty_extra = [RecordSnapshot {
        sequence: 5,
        records: non_empty_records,
    }];
    let Some(non_empty_div) = first_divergence(&[], &non_empty_extra) else {
        return Err(String::from(
            "extra non-empty snapshot must report divergence",
        ));
    };
    if non_empty_div.sequence != 5
        || non_empty_div.key != "a_key"
        || non_empty_div.first.is_some()
        || non_empty_div.second != Some(Value::from(1))
    {
        return Err(format!(
            "unexpected non-empty-step divergence: {non_empty_div:?}"
        ));
    }

    let replayed = Replayed {
        records: None,
        view: None,
        verdict: Verdict::Match,
    };
    let clean = Verification {
        first: replayed.clone(),
        second: replayed.clone(),
        steps: 1,
        divergence: None,
    };
    let diverged = Verification {
        first: replayed.clone(),
        second: replayed,
        steps: 1,
        divergence: Some(Divergence {
            sequence: 5,
            key: String::from("a_key"),
            first: None,
            second: Some(Value::from(1)),
        }),
    };
    if !clean.is_deterministic() || diverged.is_deterministic() {
        return Err(String::from("Verification::is_deterministic() mismatch"));
    }

    Ok(())
}
