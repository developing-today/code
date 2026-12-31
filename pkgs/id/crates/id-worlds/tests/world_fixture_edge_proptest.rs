//! Property-based edge-case tests for `id_worlds::world_fixture`.
//!
//! Covers default-feature fixture encoding/decoding round-trips for complete
//! and partial windows, malformed/non-contiguous window rejection, step-by-step
//! `first_divergence` ordering, `check_module` hash verification, and
//! `FixtureEvent` sequence / `WorldEvent` conversion invariants.

use std::collections::BTreeMap;

use id_worlds::world::{Records, WorldEvent, WorldEventKind};
use id_worlds::world_fixture::{
    FixtureEvent, FixtureHeader, INSTALL_NAME, NOTIFICATION_NAME, RecordSnapshot, check_module,
    decode, encode, first_divergence,
};
use id_worlds::world_session::module_hash;
use proptest::prelude::*;
use serde_json::{Value, json};

fn world_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,24}"
}

fn chat_text_strategy() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,!?-]{0,40}"
}

fn event_at_seq(seq: u64) -> impl Strategy<Value = FixtureEvent> {
    prop_oneof![
        (any::<u64>(), chat_text_strategy()).prop_map(move |(participant_id, text)| {
            FixtureEvent::Chat {
                sequence: seq,
                participant_id,
                text,
            }
        }),
        (any::<u64>(), prop::collection::vec(any::<u8>(), 0..32)).prop_map(
            move |(participant_id, bytes)| FixtureEvent::Input {
                sequence: seq,
                participant_id,
                bytes,
            }
        ),
        Just(FixtureEvent::Other {
            sequence: seq,
            name: INSTALL_NAME.to_owned(),
        }),
    ]
}

fn sample_records(k1: &str, v1: i64, k2: &str, v2: i64) -> Records {
    let mut map: BTreeMap<String, Value> = BTreeMap::new();
    map.insert(k1.to_owned(), json!(v1));
    map.insert(k2.to_owned(), json!(v2));
    map
}

proptest! {
    #[test]
    fn encode_decode_roundtrip_for_complete_and_partial_windows(
        world_id in world_id_strategy(),
        count in 0u64..8u64,
        complete in any::<bool>(),
        partial_offset in 1u64..10u64,
        wasm in prop::collection::vec(any::<u8>(), 1..32),
        sys_tag in "[a-z0-9_-]{1,12}",
        r_val in -1000i64..1000i64,
    ) {
        let start = if complete { 1 } else { partial_offset };
        let mut events = Vec::new();
        for idx in 0..count {
            let seq = start.saturating_add(idx);
            if idx % 2 == 0 {
                events.push(FixtureEvent::Chat {
                    sequence: seq,
                    participant_id: idx.saturating_add(1),
                    text: format!("msg-{seq}"),
                });
            } else {
                events.push(FixtureEvent::Input {
                    sequence: seq,
                    participant_id: idx.saturating_add(2),
                    bytes: vec![u8::try_from(idx).unwrap_or(0), 0xAB],
                });
            }
        }
        events.push(FixtureEvent::System {
            event: format!(r#"{{"tag":"{sys_tag}"}}"#),
        });

        let current_sequence = if count == 0 {
            if complete { 0 } else { partial_offset }
        } else {
            start.saturating_add(count).saturating_sub(1)
        };
        let header = FixtureHeader {
            world_id,
            module_hash: Some(module_hash(&wasm)),
            current_sequence,
            complete,
            records: Some(sample_records("alpha", r_val, "beta", r_val.saturating_add(1))),
        };

        let encoded = encode(&header, &events);
        let decoded = match decode(&encoded) {
            Ok(val) => val,
            Err(err) => {
                prop_assert!(false, "valid fixture failed decode: {err:#}");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded.header, header);
        prop_assert_eq!(decoded.events, events);
    }

    #[test]
    fn decode_rejects_empty_blank_line_non_contiguous_or_over_head_sequence(
        world_id in world_id_strategy(),
        gap in 2u64..10u64,
    ) {
        prop_assert!(decode("").is_err());

        let header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence: 2,
            complete: true,
            records: None,
        };
        let valid_events = vec![
            FixtureEvent::Chat {
                sequence: 1,
                participant_id: 1,
                text: "one".to_owned(),
            },
            FixtureEvent::Chat {
                sequence: 2,
                participant_id: 1,
                text: "two".to_owned(),
            },
        ];
        let mut with_blank = encode(&header, &valid_events);
        with_blank.push('\n');
        with_blank.push('\n');
        prop_assert!(decode(&with_blank).is_err());

        let gapped_header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence: 1u64.saturating_add(gap),
            complete: true,
            records: None,
        };
        let gapped_events = vec![
            FixtureEvent::Chat {
                sequence: 1,
                participant_id: 1,
                text: "first".to_owned(),
            },
            FixtureEvent::Chat {
                sequence: 1u64.saturating_add(gap),
                participant_id: 1,
                text: "jumped".to_owned(),
            },
        ];
        prop_assert!(decode(&encode(&gapped_header, &gapped_events)).is_err());

        let over_head_header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: 1,
            complete: false,
            records: None,
        };
        prop_assert!(decode(&encode(&over_head_header, &valid_events)).is_err());
    }

    #[test]
    fn first_divergence_identifies_earliest_step_and_lexicographically_first_key(
        base_a in -500i64..500i64,
        base_b in -500i64..500i64,
        delta in 1i64..50i64,
    ) {
        let snap1 = RecordSnapshot {
            sequence: 1,
            records: sample_records("a_key", base_a, "z_key", base_b),
        };
        let snap2_first = RecordSnapshot {
            sequence: 2,
            records: sample_records("a_key", base_a, "z_key", base_b),
        };
        let snap2_second = RecordSnapshot {
            sequence: 2,
            records: sample_records(
                "a_key",
                base_a.saturating_add(delta),
                "z_key",
                base_b.saturating_add(delta),
            ),
        };

        prop_assert!(first_divergence(&[snap1.clone(), snap2_first.clone()], &[snap1.clone(), snap2_first.clone()]).is_none());

        let div = match first_divergence(
            &[snap1.clone(), snap2_first.clone()],
            &[snap1.clone(), snap2_second],
        ) {
            Some(val) => val,
            None => {
                prop_assert!(false, "expected divergence at sequence 2");
                return Ok(());
            }
        };
        prop_assert_eq!(div.sequence, 2);
        prop_assert_eq!(div.key.as_str(), "a_key");
        prop_assert_eq!(&div.first, &Some(json!(base_a)));
        prop_assert_eq!(&div.second, &Some(json!(base_a.saturating_add(delta))));
        let rendered = div.to_string();
        prop_assert!(rendered.contains("sequence 2"));
        prop_assert!(rendered.contains("a_key"));

        let missing_div = first_divergence(&[snap1.clone(), snap2_first], &[snap1]);
        prop_assert!(missing_div.is_some());
        if let Some(mdiv) = missing_div {
            prop_assert_eq!(mdiv.sequence, 2);
        }
    }

    #[test]
    fn check_module_matches_module_hash_and_rejects_none_or_mismatch(
        world_id in world_id_strategy(),
        wasm in prop::collection::vec(any::<u8>(), 1..128),
        other_wasm in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let matching_header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: Some(module_hash(&wasm)),
            current_sequence: 0,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&matching_header, &wasm).is_ok());

        let none_header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: 0,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&none_header, &wasm).is_err());

        if module_hash(&wasm) != module_hash(&other_wasm) {
            prop_assert!(check_module(&matching_header, &other_wasm).is_err());
        }
    }

    #[test]
    fn fixture_event_sequence_and_world_event_conversion_invariants(
        seq in 1u64..10_000u64,
        participant_id in any::<u64>(),
        text in chat_text_strategy(),
        bytes in prop::collection::vec(any::<u8>(), 0..32),
        entity_ref in "[a-z0-9_-]{1,16}",
        sys_json in "[a-z0-9_-]{1,16}",
        ev in (1u64..10_000u64).prop_flat_map(event_at_seq),
    ) {
        prop_assert!(ev.sequence() >= 1);

        let chat_we = WorldEvent {
            sequence: seq,
            participant_id,
            kind: WorldEventKind::Chat(text.clone()),
        };
        prop_assert_eq!(
            FixtureEvent::from(&chat_we),
            FixtureEvent::Chat {
                sequence: seq,
                participant_id,
                text,
            }
        );

        let entity_we = WorldEvent {
            sequence: seq,
            participant_id,
            kind: WorldEventKind::EntityInput {
                entity_ref,
                input: bytes.clone(),
            },
        };
        prop_assert_eq!(
            FixtureEvent::from(&entity_we),
            FixtureEvent::Input {
                sequence: seq,
                participant_id,
                bytes,
            }
        );

        let sys_we = WorldEvent {
            sequence: seq,
            participant_id,
            kind: WorldEventKind::System {
                event: sys_json.clone(),
            },
        };
        let converted_sys = FixtureEvent::from(&sys_we);
        prop_assert_eq!(converted_sys.sequence(), 0);
        prop_assert_eq!(converted_sys, FixtureEvent::System { event: sys_json });

        let notif_we = WorldEvent {
            sequence: seq,
            participant_id,
            kind: WorldEventKind::Notification {
                text: "notice".to_owned(),
            },
        };
        prop_assert_eq!(
            FixtureEvent::from(&notif_we),
            FixtureEvent::Other {
                sequence: seq,
                name: NOTIFICATION_NAME.to_owned(),
            }
        );
    }
}
