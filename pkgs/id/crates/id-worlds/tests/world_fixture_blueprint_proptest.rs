//! Property-based tests for `id_worlds::world_fixture` JSONL encoding/decoding,
//! sequence-window validation, deterministic divergence reporting, and module
//! hash checks (`src/world_fixture.rs`, Refs #20785).

use std::collections::BTreeMap;

use id_worlds::world::Records;
use id_worlds::world_fixture::{
    FIXTURE_VERSION, Fixture, FixtureEvent, FixtureHeader, INSTALL_NAME, NOTIFICATION_NAME,
    RecordSnapshot, check_module, decode, encode, first_divergence,
};
use id_worlds::world_session::module_hash;
use proptest::prelude::*;
use serde_json::Value;

fn arb_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9._:/-]{0,31}".prop_map(String::from)
}

fn arb_safe_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 .,;:!?/_-]{0,64}".prop_map(String::from)
}

fn arb_records() -> impl Strategy<Value = Records> {
    prop::collection::btree_map("[a-z][a-z0-9_]{0,12}", any::<i64>(), 0..5).prop_map(|entries| {
        entries
            .into_iter()
            .map(|(k, v)| (k, Value::from(v)))
            .collect::<BTreeMap<String, Value>>()
    })
}

#[derive(Clone, Debug)]
enum EventShape {
    Chat(u64, String),
    Input(u64, Vec<u8>),
    Other(String),
}

fn arb_event_shape() -> impl Strategy<Value = EventShape> {
    prop_oneof![
        (1u64..100, arb_safe_text()).prop_map(|(p, t)| EventShape::Chat(p, t)),
        (1u64..100, prop::collection::vec(any::<u8>(), 0..24))
            .prop_map(|(p, b)| EventShape::Input(p, b)),
        prop_oneof![
            Just(INSTALL_NAME.to_owned()),
            Just(NOTIFICATION_NAME.to_owned()),
        ]
        .prop_map(EventShape::Other),
    ]
}

fn build_sequenced_events(
    start_seq: u64,
    shapes: &[EventShape],
    interleave_system: bool,
) -> Vec<FixtureEvent> {
    let mut out = Vec::new();
    for (idx, shape) in shapes.iter().enumerate() {
        let seq = start_seq.saturating_add(u64::try_from(idx).unwrap_or(0));
        if interleave_system && idx % 2 == 0 {
            out.push(FixtureEvent::System {
                event: format!("{{\"tick\":{seq}}}"),
            });
        }
        let ev = match shape {
            EventShape::Chat(participant_id, text) => FixtureEvent::Chat {
                sequence: seq,
                participant_id: *participant_id,
                text: text.clone(),
            },
            EventShape::Input(participant_id, bytes) => FixtureEvent::Input {
                sequence: seq,
                participant_id: *participant_id,
                bytes: bytes.clone(),
            },
            EventShape::Other(name) => FixtureEvent::Other {
                sequence: seq,
                name: name.clone(),
            },
        };
        out.push(ev);
    }
    out
}

proptest! {
    #[test]
    fn fixture_encode_decode_complete_history_roundtrip(
        world_id in arb_world_id(),
        wasm in prop::option::of(prop::collection::vec(any::<u8>(), 1..32)),
        records in prop::option::of(arb_records()),
        shapes in prop::collection::vec(arb_event_shape(), 0..8),
        interleave_system in any::<bool>(),
    ) {
        let events = build_sequenced_events(1, &shapes, interleave_system);
        let current_sequence = u64::try_from(shapes.len()).unwrap_or(0);
        let header = FixtureHeader {
            world_id,
            module_hash: wasm.as_deref().map(module_hash),
            current_sequence,
            complete: true,
            records,
        };

        let encoded_a = encode(&header, &events);
        let encoded_b = encode(&header, &events);
        prop_assert_eq!(&encoded_a, &encoded_b);

        let decoded = match decode(&encoded_a) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err:#}"))),
        };
        prop_assert_eq!(decoded, Fixture { header, events });
    }

    #[test]
    fn fixture_decode_partial_window_and_gap_rejection(
        world_id in arb_world_id(),
        start_seq in 2u64..100,
        shapes in prop::collection::vec(arb_event_shape(), 2..6),
        head_slack in 0u64..10,
    ) {
        let events = build_sequenced_events(start_seq, &shapes, false);
        let last_seq = start_seq
            .saturating_add(u64::try_from(shapes.len()).unwrap_or(0))
            .saturating_sub(1);
        let current_sequence = last_seq.saturating_add(head_slack);

        // Partial window starting at >= 2 decodes cleanly.
        let partial_header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence,
            complete: false,
            records: None,
        };
        let encoded_partial = encode(&partial_header, &events);
        prop_assert!(decode(&encoded_partial).is_ok());

        // Marking the same non-1-starting window as complete is rejected.
        let bad_complete = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence: last_seq,
            complete: true,
            records: None,
        };
        prop_assert!(decode(&encode(&bad_complete, &events)).is_err());

        // Introducing a sequence gap inside the window is rejected.
        let mut gapped = events;
        gapped.push(FixtureEvent::Other {
            sequence: last_seq.saturating_add(2),
            name: NOTIFICATION_NAME.to_owned(),
        });
        let gapped_header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: last_seq.saturating_add(2),
            complete: false,
            records: None,
        };
        prop_assert!(decode(&encode(&gapped_header, &gapped)).is_err());
    }

    #[test]
    fn fixture_decode_rejects_unknown_version_and_blank_lines(
        world_id in arb_world_id(),
        bad_version in 2u64..1000,
    ) {
        prop_assert!(decode("").is_err());

        let bad_ver_line = format!(
            "{{\"fixture\":{bad_version},\"world\":\"{world_id}\",\"module_hash\":null,\"current_sequence\":0,\"complete\":true,\"records\":null}}\n"
        );
        prop_assert!(decode(&bad_ver_line).is_err());

        let blank_event_line = format!(
            "{{\"fixture\":{FIXTURE_VERSION},\"world\":\"{world_id}\",\"module_hash\":null,\"current_sequence\":0,\"complete\":true,\"records\":null}}\n\n"
        );
        prop_assert!(decode(&blank_event_line).is_err());
    }

    #[test]
    fn first_divergence_identifies_earliest_step_and_lexicographic_key(
        prefix in prop::collection::vec(arb_records(), 0..4),
        k1 in "[a-m][a-z]{1,6}",
        k2 in "[n-z][a-z]{1,6}",
        v1 in any::<i64>(),
        v2 in any::<i64>(),
        v3 in any::<i64>(),
    ) {
        prop_assume!(v1 != v2);
        let mut first = Vec::new();
        let mut second = Vec::new();
        for (idx, recs) in prefix.into_iter().enumerate() {
            let seq = u64::try_from(idx).unwrap_or(0).saturating_add(1);
            first.push(RecordSnapshot { sequence: seq, records: recs.clone() });
            second.push(RecordSnapshot { sequence: seq, records: recs });
        }

        // Identical sequences never diverge.
        prop_assert_eq!(first_divergence(&first, &second), None);

        // Append a diverging step where both k1 < k2 differ; k1 must be reported.
        let diverge_seq = u64::try_from(first.len()).unwrap_or(0).saturating_add(1);
        let mut map_a = BTreeMap::new();
        map_a.insert(k1.clone(), Value::from(v1));
        map_a.insert(k2.clone(), Value::from(v3));

        let mut map_b = BTreeMap::new();
        map_b.insert(k1.clone(), Value::from(v2));
        map_b.insert(k2, Value::from(v3.wrapping_add(1)));

        first.push(RecordSnapshot { sequence: diverge_seq, records: map_a });
        second.push(RecordSnapshot { sequence: diverge_seq, records: map_b });

        let div = match first_divergence(&first, &second) {
            Some(d) => d,
            None => return Err(TestCaseError::fail("expected divergence")),
        };
        // Display text captured BEFORE the field compares: `first` and
        // `second` are Option<Value> (not Copy), so the by-value
        // prop_assert_eq!s move them out of `div`.
        let div_display = div.to_string();
        prop_assert_eq!(div.sequence, diverge_seq);
        prop_assert_eq!(&div.key, &k1);
        prop_assert_eq!(div.first, Some(Value::from(v1)));
        prop_assert_eq!(div.second, Some(Value::from(v2)));
        prop_assert!(div_display.contains(&k1));
    }

    #[test]
    fn first_divergence_missing_step_and_check_module_invariants(
        world_id in arb_world_id(),
        extra_records in arb_records(),
        wasm_a in prop::collection::vec(any::<u8>(), 1..64),
        wasm_b in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let short: Vec<RecordSnapshot> = Vec::new();
        let long = vec![RecordSnapshot {
            sequence: 1,
            records: extra_records,
        }];
        let div = first_divergence(&short, &long);
        prop_assert!(div.is_some());
        if let Some(d) = div {
            prop_assert_eq!(d.sequence, 1);
            prop_assert!(d.first.is_none());
        }

        let hash_a = module_hash(&wasm_a);
        let header_with = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: Some(hash_a),
            current_sequence: 0,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&header_with, &wasm_a).is_ok());
        if wasm_a != wasm_b {
            prop_assert!(check_module(&header_with, &wasm_b).is_err());
        }

        let header_none = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: 0,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&header_none, &wasm_a).is_err());
    }
}
