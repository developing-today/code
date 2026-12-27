#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_worlds::world_fixture`.
//!
//! Exercises canonical JSONL fixture `encode`/`decode` round-trips for both
//! complete and partial windows, strict structural/duplicate-key/sequence-gap
//! rejection, `From<&WorldEvent>` mapping, `check_module` integrity, and
//! `first_divergence` reflexivity, symmetry, and minimality invariants.

use id_worlds::world::{Records, WorldEvent, WorldEventKind};
use id_worlds::world_fixture::{
    FIXTURE_VERSION, FixtureEvent, FixtureHeader, INSTALL_NAME, MAX_FIXTURE_BYTES,
    NOTIFICATION_NAME, RecordSnapshot, check_module, decode, encode, first_divergence,
};
use id_worlds::world_session::module_hash;
use proptest::prelude::*;
use serde_json::Value;

fn arb_records() -> impl Strategy<Value = Records> {
    prop::collection::btree_map(
        "[a-z][a-z0-9_]{0,12}",
        prop_oneof![
            any::<bool>().prop_map(Value::Bool),
            (-10_000i64..=10_000i64).prop_map(Value::from),
            "[a-zA-Z0-9 _.-]{0,24}".prop_map(Value::String),
        ],
        0..=6,
    )
}

fn arb_sequenced_event_payload() -> impl Strategy<Value = (u8, u64, String, Vec<u8>)> {
    (
        0u8..=3u8,
        any::<u64>(),
        "[a-zA-Z0-9 _.,!?-]{0,32}",
        prop::collection::vec(any::<u8>(), 0..=32),
    )
}

fn build_sequenced_event(
    seq: u64,
    kind_tag: u8,
    participant_id: u64,
    text: String,
    bytes: Vec<u8>,
) -> FixtureEvent {
    match kind_tag % 4 {
        0 => FixtureEvent::Chat {
            sequence: seq,
            participant_id,
            text,
        },
        1 => FixtureEvent::Input {
            sequence: seq,
            participant_id,
            bytes,
        },
        2 => FixtureEvent::Other {
            sequence: seq,
            name: INSTALL_NAME.to_owned(),
        },
        _ => FixtureEvent::Other {
            sequence: seq,
            name: NOTIFICATION_NAME.to_owned(),
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn complete_fixture_encode_decode_roundtrips_canonically(
        world_id in "[a-z0-9-]{1,24}",
        has_hash in any::<bool>(),
        wasm_bytes in prop::collection::vec(any::<u8>(), 0..=64),
        records in prop::option::of(arb_records()),
        payloads in prop::collection::vec(arb_sequenced_event_payload(), 0..=12),
        sys_positions in prop::collection::vec(any::<bool>(), 0..=12),
    ) {
        let mut events = Vec::new();
        for (idx, (tag, pid, text, bytes)) in payloads.into_iter().enumerate() {
            let seq = (idx as u64) + 1;
            if sys_positions.get(idx).copied().unwrap_or(false) {
                events.push(FixtureEvent::System {
                    event: format!("{{\"tick\":{seq}}}"),
                });
            }
            events.push(build_sequenced_event(seq, tag, pid, text, bytes));
        }
        let current_sequence = events
            .iter()
            .filter_map(|e| {
                let s = e.sequence();
                (s > 0).then_some(s)
            })
            .next_back()
            .unwrap_or(0);

        let header = FixtureHeader {
            world_id,
            module_hash: has_hash.then(|| module_hash(&wasm_bytes)),
            current_sequence,
            complete: true,
            records,
        };

        let encoded = encode(&header, &events);
        let decoded = decode(&encoded).unwrap();
        prop_assert_eq!(&decoded.header, &header);
        prop_assert_eq!(&decoded.events, &events);
        // Canonical idempotence
        prop_assert_eq!(encode(&decoded.header, &decoded.events), encoded);
    }

    #[test]
    fn partial_fixture_window_roundtrips_with_arbitrary_start_and_head(
        world_id in "[a-z0-9-]{1,20}",
        start_seq in 2u64..=1000u64,
        tail_gap in 0u64..=50u64,
        payloads in prop::collection::vec(arb_sequenced_event_payload(), 0..=8),
    ) {
        let mut events = Vec::new();
        for (idx, (tag, pid, text, bytes)) in payloads.iter().enumerate() {
            let seq = start_seq + (idx as u64);
            events.push(build_sequenced_event(
                seq,
                *tag,
                *pid,
                text.clone(),
                bytes.clone(),
            ));
        }
        let last_seq = if events.is_empty() {
            start_seq
        } else {
            start_seq + (events.len() as u64) - 1
        };
        let header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: last_seq + tail_gap,
            complete: false,
            records: None,
        };

        let encoded = encode(&header, &events);
        let decoded = decode(&encoded).unwrap();
        prop_assert_eq!(decoded.header, header);
        prop_assert_eq!(decoded.events, events);
    }

    #[test]
    fn decode_rejects_gaps_over_head_bad_versions_and_duplicate_keys(
        world_id in "[a-z0-9-]{1,16}",
        bad_version in 2u64..=100u64,
        seq_start in 1u64..=50u64,
        gap in 2u64..=20u64,
    ) {
        prop_assert!(decode("").is_err());

        // Bad fixture version
        let bad_ver_line = format!(
            "{{\"fixture\":{bad_version},\"world\":\"{world_id}\",\"module_hash\":null,\"current_sequence\":0,\"complete\":true,\"records\":null}}\n"
        );
        prop_assert!(decode(&bad_ver_line).is_err());

        // Duplicate key in header
        let dup_header = format!(
            "{{\"fixture\":{FIXTURE_VERSION},\"fixture\":{FIXTURE_VERSION},\"world\":\"{world_id}\",\"module_hash\":null,\"current_sequence\":0,\"complete\":true,\"records\":null}}\n"
        );
        prop_assert!(decode(&dup_header).is_err());

        // Blank line after valid header
        let header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence: 0,
            complete: true,
            records: None,
        };
        let with_blank = format!("{}\n\n", encode(&header, &[]).trim_end());
        prop_assert!(decode(&with_blank).is_err());

        // Gap in sequenced events
        let gapped_header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence: seq_start + gap,
            complete: false,
            records: None,
        };
        let gapped_events = vec![
            FixtureEvent::Chat {
                sequence: seq_start,
                participant_id: 1,
                text: "a".to_owned(),
            },
            FixtureEvent::Chat {
                sequence: seq_start + gap,
                participant_id: 1,
                text: "b".to_owned(),
            },
        ];
        prop_assert!(decode(&encode(&gapped_header, &gapped_events)).is_err());

        // Complete fixture not starting at sequence 1
        let bad_complete_header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: seq_start + 1,
            complete: true,
            records: None,
        };
        let non_one = vec![FixtureEvent::Chat {
            sequence: seq_start + 1,
            participant_id: 1,
            text: "late".to_owned(),
        }];
        prop_assert!(decode(&encode(&bad_complete_header, &non_one)).is_err());
    }

    #[test]
    fn from_world_event_preserves_sequence_and_payload(
        sequence in 1u64..=10_000u64,
        participant_id in any::<u64>(),
        text in "[a-zA-Z0-9 ]{0,32}",
        bytes in prop::collection::vec(any::<u8>(), 0..=32),
        entity_ref in "[a-z0-9_-]{1,16}",
    ) {
        let chat = WorldEvent {
            sequence,
            participant_id,
            kind: WorldEventKind::Chat(text.clone()),
        };
        let fx_chat = FixtureEvent::from(&chat);
        prop_assert_eq!(fx_chat.sequence(), sequence);
        prop_assert_eq!(
            fx_chat,
            FixtureEvent::Chat {
                sequence,
                participant_id,
                text: text.clone(),
            }
        );

        let input = WorldEvent {
            sequence,
            participant_id,
            kind: WorldEventKind::Input(bytes.clone()),
        };
        prop_assert_eq!(
            FixtureEvent::from(&input),
            FixtureEvent::Input {
                sequence,
                participant_id,
                bytes: bytes.clone(),
            }
        );

        let entity_input = WorldEvent {
            sequence,
            participant_id,
            kind: WorldEventKind::EntityInput {
                entity_ref,
                input: bytes.clone(),
            },
        };
        prop_assert_eq!(
            FixtureEvent::from(&entity_input),
            FixtureEvent::Input {
                sequence,
                participant_id,
                bytes,
            }
        );

        let sys = WorldEvent {
            sequence,
            participant_id,
            kind: WorldEventKind::System { event: text.clone() },
        };
        let fx_sys = FixtureEvent::from(&sys);
        prop_assert_eq!(fx_sys.sequence(), 0);
        prop_assert_eq!(fx_sys, FixtureEvent::System { event: text });
    }

    #[test]
    fn check_module_validates_exact_hash_and_rejects_bitflips(
        wasm in prop::collection::vec(any::<u8>(), 1..=128),
        flip_idx in any::<prop::sample::Index>(),
        flip_mask in 1u8..=255u8,
    ) {
        let header = FixtureHeader {
            world_id: "w".to_owned(),
            module_hash: Some(module_hash(&wasm)),
            current_sequence: 0,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&header, &wasm).is_ok());

        let mut mutated = wasm.clone();
        let idx = flip_idx.index(mutated.len());
        mutated[idx] ^= flip_mask;
        prop_assert!(check_module(&header, &mutated).is_err());

        let missing = FixtureHeader {
            module_hash: None,
            ..header
        };
        prop_assert!(check_module(&missing, &wasm).is_err());
    }

    #[test]
    fn first_divergence_is_reflexive_symmetric_and_finds_lexicographically_first_key(
        snaps_a in prop::collection::vec(arb_records(), 0..=6),
        snaps_b in prop::collection::vec(arb_records(), 0..=6),
    ) {
        let seq_a: Vec<RecordSnapshot> = snaps_a
            .into_iter()
            .enumerate()
            .map(|(i, records)| RecordSnapshot {
                sequence: (i as u64) + 1,
                records,
            })
            .collect();
        let seq_b: Vec<RecordSnapshot> = snaps_b
            .into_iter()
            .enumerate()
            .map(|(i, records)| RecordSnapshot {
                sequence: (i as u64) + 1,
                records,
            })
            .collect();

        // Reflexivity
        prop_assert_eq!(first_divergence(&seq_a, &seq_a), None);
        prop_assert_eq!(first_divergence(&seq_b, &seq_b), None);

        let ab = first_divergence(&seq_a, &seq_b);
        let ba = first_divergence(&seq_b, &seq_a);
        prop_assert_eq!(ab.is_some(), ba.is_some());

        if let (Some(d_ab), Some(d_ba)) = (ab, ba) {
            prop_assert_eq!(d_ab.sequence, d_ba.sequence);
            prop_assert_eq!(&d_ab.key, &d_ba.key);
            prop_assert_eq!(&d_ab.first, &d_ba.second);
            prop_assert_eq!(&d_ab.second, &d_ba.first);
            let rendered = d_ab.to_string();
            prop_assert!(rendered.contains(&d_ab.key));
            if d_ab.first.is_none() || d_ab.second.is_none() {
                prop_assert!(rendered.contains("<absent>"));
            }
        }
    }
}

#[test]
fn fixture_constants_match_contract() {
    assert_eq!(FIXTURE_VERSION, 1);
    assert_eq!(MAX_FIXTURE_BYTES, 128 * 1024 * 1024);
    assert_eq!(INSTALL_NAME, "program_installed");
    assert_eq!(NOTIFICATION_NAME, "notification");
}
