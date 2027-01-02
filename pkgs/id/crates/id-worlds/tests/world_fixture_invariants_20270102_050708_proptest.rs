//! Property-based invariants for `id_worlds::world_fixture`.
//!
//! Covers JSONL fixture encode/decode round-trips, contiguous sequence window
//! validation, duplicate-key/unknown-version/blank-line rejection, `FixtureEvent::sequence`,
//! `check_module` rejection paths, and `first_divergence` / `Divergence` / `Verification`
//! determinism invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_worlds::world_fixture::{
    Divergence, FIXTURE_VERSION, FixtureEvent, FixtureHeader, INSTALL_NAME, MAX_FIXTURE_BYTES,
    NOTIFICATION_NAME, RecordSnapshot, Replayed, Verdict, Verification, check_module, decode,
    encode, first_divergence,
};
use proptest::prelude::*;
use serde_json::Value;

fn arb_identifier() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}"
}

fn arb_safe_text() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9 _.,:;!@#%^&()\\-\\[\\]]{0,48}"
}

fn arb_json_scalar() -> impl Strategy<Value = Value> {
    prop_oneof![
        any::<bool>().prop_map(Value::Bool),
        (-10_000_i64..=10_000_i64).prop_map(|n| Value::Number(n.into())),
        arb_safe_text().prop_map(Value::String),
    ]
}

fn arb_records() -> impl Strategy<Value = BTreeMap<String, Value>> {
    prop::collection::btree_map(arb_identifier(), arb_json_scalar(), 0..6)
}

fn arb_sequenced_kind() -> impl Strategy<Value = (u8, u64, String, Vec<u8>)> {
    (
        0_u8..3_u8,
        any::<u64>(),
        arb_safe_text(),
        prop::collection::vec(any::<u8>(), 0..24),
    )
}

fn make_sequenced_event(
    sequence: u64,
    kind_tag: u8,
    participant_id: u64,
    text: String,
    bytes: Vec<u8>,
) -> FixtureEvent {
    match kind_tag {
        0 => FixtureEvent::Chat {
            sequence,
            participant_id,
            text,
        },
        1 => FixtureEvent::Input {
            sequence,
            participant_id,
            bytes,
        },
        _ => FixtureEvent::Other {
            sequence,
            name: if text.is_empty() {
                INSTALL_NAME.to_owned()
            } else {
                text
            },
        },
    }
}

#[test]
fn fixture_constants_match_contract() {
    assert_eq!(FIXTURE_VERSION, 1);
    assert_eq!(MAX_FIXTURE_BYTES, 128 * 1024 * 1024);
    assert_eq!(INSTALL_NAME, "program_installed");
    assert_eq!(NOTIFICATION_NAME, "notification");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Encoding and decoding a complete contiguous fixture (with optional interleaved
    /// host `System` events) is an exact round-trip and deterministic.
    #[test]
    fn complete_fixture_encode_decode_roundtrip(
        world_id in arb_identifier(),
        module_hash in prop::option::of("[0-9a-f]{64}"),
        records in prop::option::of(arb_records()),
        sequenced_specs in prop::collection::vec(arb_sequenced_kind(), 0..8),
        system_payload in arb_safe_text(),
        insert_system in any::<bool>(),
    ) {
        let count = u64::try_from(sequenced_specs.len()).unwrap_or(0);
        let mut events = Vec::new();
        for (idx, (tag, pid, text, bytes)) in sequenced_specs.into_iter().enumerate() {
            let seq = u64::try_from(idx).unwrap_or(0).saturating_add(1);
            events.push(make_sequenced_event(seq, tag, pid, text, bytes));
        }
        if insert_system {
            events.push(FixtureEvent::System { event: system_payload });
        }
        let header = FixtureHeader {
            world_id,
            module_hash,
            current_sequence: count,
            complete: true,
            records,
        };
        let encoded_a = encode(&header, &events);
        let encoded_b = encode(&header, &events);
        prop_assert_eq!(&encoded_a, &encoded_b);

        let decoded = decode(&encoded_a);
        prop_assert!(decoded.is_ok(), "decode failed: {:?}", decoded.err());
        if let Ok(fixture) = decoded {
            prop_assert_eq!(fixture.header, header);
            prop_assert_eq!(fixture.events, events);
        }
    }

    /// Partial fixtures with a contiguous window starting at `start >= 1` and ending at
    /// or before `current_sequence` round-trip cleanly.
    #[test]
    fn partial_fixture_contiguous_window_roundtrip(
        world_id in arb_identifier(),
        start in 1_u64..50_u64,
        len in 0_usize..6_usize,
        tail_gap in 0_u64..20_u64,
        participant_id in any::<u64>(),
        text in arb_safe_text(),
    ) {
        let count = u64::try_from(len).unwrap_or(0);
        let end_seq = if count == 0 {
            start
        } else {
            start.saturating_add(count).saturating_sub(1)
        };
        let current_sequence = end_seq.saturating_add(tail_gap);
        let mut events = Vec::new();
        for offset in 0..count {
            events.push(FixtureEvent::Chat {
                sequence: start.saturating_add(offset),
                participant_id,
                text: text.clone(),
            });
        }
        let header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence,
            complete: false,
            records: None,
        };
        let encoded = encode(&header, &events);
        let decoded = decode(&encoded);
        prop_assert!(decoded.is_ok(), "partial decode failed: {:?}", decoded.err());
        if let Ok(fixture) = decoded {
            prop_assert_eq!(fixture.header, header);
            prop_assert_eq!(fixture.events, events);
        }
    }

    /// `decode` rejects any fixture containing a non-contiguous sequence gap.
    #[test]
    fn decode_rejects_sequence_gap(
        world_id in arb_identifier(),
        start in 1_u64..100_u64,
        gap in 2_u64..10_u64,
        participant_id in any::<u64>(),
    ) {
        let second_seq = start.saturating_add(gap);
        let header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: second_seq,
            complete: false,
            records: None,
        };
        let events = vec![
            FixtureEvent::Chat {
                sequence: start,
                participant_id,
                text: "a".to_owned(),
            },
            FixtureEvent::Chat {
                sequence: second_seq,
                participant_id,
                text: "b".to_owned(),
            },
        ];
        let encoded = encode(&header, &events);
        prop_assert!(decode(&encoded).is_err());
    }

    /// `decode` rejects blank lines, unknown fixture versions, and duplicate header keys.
    #[test]
    fn decode_rejects_malformed_headers_and_blank_lines(
        world_id in arb_identifier(),
        bad_version in 2_u64..100_u64,
    ) {
        let header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence: 0,
            complete: true,
            records: None,
        };
        let with_blank = format!("{}\n\n", encode(&header, &[]).trim_end_matches('\n'));
        prop_assert!(decode(&with_blank).is_err());

        let bad_ver = format!(
            "{{\"fixture\":{bad_version},\"world\":\"{world_id}\",\"module_hash\":null,\"current_sequence\":0,\"complete\":true,\"records\":null}}\n"
        );
        prop_assert!(decode(&bad_ver).is_err());

        let dup_key = format!(
            "{{\"fixture\":1,\"fixture\":1,\"world\":\"{world_id}\",\"module_hash\":null,\"current_sequence\":0,\"complete\":true,\"records\":null}}\n"
        );
        prop_assert!(decode(&dup_key).is_err());
    }

    /// `FixtureEvent::sequence` returns `0` for `System` events and the exact sequence
    /// for sequenced variants.
    #[test]
    fn fixture_event_sequence_accessor(
        seq in any::<u64>(),
        pid in any::<u64>(),
        text in arb_safe_text(),
        bytes in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let chat = FixtureEvent::Chat {
            sequence: seq,
            participant_id: pid,
            text: text.clone(),
        };
        let input = FixtureEvent::Input {
            sequence: seq,
            participant_id: pid,
            bytes,
        };
        let other = FixtureEvent::Other {
            sequence: seq,
            name: text.clone(),
        };
        let system = FixtureEvent::System { event: text };

        prop_assert_eq!(chat.sequence(), seq);
        prop_assert_eq!(input.sequence(), seq);
        prop_assert_eq!(other.sequence(), seq);
        prop_assert_eq!(system.sequence(), 0);
    }

    /// `check_module` always errors when `module_hash` is absent or non-matching.
    #[test]
    fn check_module_rejects_missing_or_mismatched_hash(
        world_id in arb_identifier(),
        wasm in prop::collection::vec(any::<u8>(), 0..64),
        bogus_hash in "[g-z]{8,24}",
    ) {
        let none_header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence: 0,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&none_header, &wasm).is_err());

        let wrong_header = FixtureHeader {
            world_id,
            module_hash: Some(bogus_hash),
            current_sequence: 0,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&wrong_header, &wasm).is_err());
    }

    /// `first_divergence` is reflexive (`None` on identical sequences), selects the
    /// lexicographically smallest differing key at the earliest differing step, and
    /// reports an extra trailing step when lengths differ.
    #[test]
    fn first_divergence_reflexivity_and_ordering(
        seq in 1_u64..1000_u64,
        base_records in arb_records(),
        val_a in -500_i64..=500_i64,
        val_b in 501_i64..=1000_i64,
    ) {
        let snap = RecordSnapshot {
            sequence: seq,
            records: base_records.clone(),
        };
        prop_assert_eq!(first_divergence(&[snap.clone()], &[snap.clone()]), None);

        let mut rec_a = base_records.clone();
        let mut rec_b = base_records;
        rec_a.insert("aaa_first".to_owned(), Value::Number(val_a.into()));
        rec_b.insert("aaa_first".to_owned(), Value::Number(val_b.into()));
        rec_a.insert("zzz_second".to_owned(), Value::Number(val_a.into()));
        rec_b.insert("zzz_second".to_owned(), Value::Number(val_b.into()));

        let div = first_divergence(
            &[RecordSnapshot {
                sequence: seq,
                records: rec_a,
            }],
            &[RecordSnapshot {
                sequence: seq,
                records: rec_b,
            }],
        );
        prop_assert!(div.is_some());
        if let Some(d) = div {
            prop_assert_eq!(d.sequence, seq);
            prop_assert_eq!(&d.key, "aaa_first");
            prop_assert_eq!(&d.first, &Some(Value::Number(val_a.into())));
            prop_assert_eq!(&d.second, &Some(Value::Number(val_b.into())));
            let rendered = d.to_string();
            prop_assert!(rendered.contains("aaa_first"));
            prop_assert!(rendered.contains(&seq.to_string()));
        }

        // Extra trailing step in `first` must report divergence at the extra step.
        let extra = RecordSnapshot {
            sequence: seq.saturating_add(1),
            records: BTreeMap::new(),
        };
        let extra_div = first_divergence(&[snap.clone(), extra], &[snap]);
        prop_assert_eq!(
            extra_div,
            Some(Divergence {
                sequence: seq.saturating_add(1),
                key: "<records>".to_owned(),
                first: None,
                second: None,
            })
        );
    }

    /// `Verification::is_deterministic` is true iff `divergence.is_none()`.
    #[test]
    fn verification_is_deterministic_matches_divergence(
        steps in 0_usize..32_usize,
        has_div in any::<bool>(),
        seq in 1_u64..100_u64,
        key in arb_identifier(),
    ) {
        let replayed = Replayed {
            records: None,
            view: None,
            verdict: Verdict::Match,
        };
        let divergence = if has_div {
            Some(Divergence {
                sequence: seq,
                key,
                first: Some(Value::Bool(true)),
                second: Some(Value::Bool(false)),
            })
        } else {
            None
        };
        let verification = Verification {
            first: replayed.clone(),
            second: replayed,
            steps,
            divergence,
        };
        prop_assert_eq!(verification.is_deterministic(), !has_div);
    }
}
