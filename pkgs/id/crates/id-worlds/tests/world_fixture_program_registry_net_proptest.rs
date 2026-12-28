//! Property-based tests for `world_fixture` and `program_registry_net` (#20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::program_registry_net::{
    MAX_BUNDLE_FILE_BYTES, MAX_LIST_RECORDS, MAX_TOMBSTONES_PAGE, REGISTRY_ALPN, RegistryNetError,
    RegistryRequest, RegistryResponse,
};
use id_worlds::world::Records;
use id_worlds::world_fixture::{
    FIXTURE_VERSION, Fixture, FixtureEvent, FixtureHeader, INSTALL_NAME, MAX_FIXTURE_BYTES,
    NOTIFICATION_NAME, RecordSnapshot, Verdict, Verification, check_module, decode, encode,
    first_divergence,
};
use id_worlds::world_session::module_hash;
use proptest::prelude::*;

fn event_kind_strategy() -> impl Strategy<Value = u8> {
    0u8..4
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_fixture_encode_decode_roundtrip_and_determinism(
        world_id in "[a-z][a-z0-9_-]{1,20}",
        has_hash in any::<bool>(),
        complete in any::<bool>(),
        start_offset in 0u64..=5,
        extra_head in 0u64..=5,
        kinds in prop::collection::vec(event_kind_strategy(), 1..=8),
        chat_text in "[a-zA-Z0-9 _.,-]{0,24}",
        input_bytes in prop::collection::vec(any::<u8>(), 0..=24),
        record_val in 0i64..=10_000,
    ) {
        let first_seq = if complete { 1 } else { 1 + start_offset };
        let mut next_seq = first_seq;
        let mut events = Vec::new();
        let mut last_seq = None;

        for (idx, kind) in kinds.iter().enumerate() {
            match kind {
                0 => {
                    events.push(FixtureEvent::Chat {
                        sequence: next_seq,
                        participant_id: (idx as u64) + 1,
                        text: format!("{chat_text}-{idx}"),
                    });
                    last_seq = Some(next_seq);
                    next_seq += 1;
                }
                1 => {
                    events.push(FixtureEvent::Input {
                        sequence: next_seq,
                        participant_id: (idx as u64) + 1,
                        bytes: input_bytes.clone(),
                    });
                    last_seq = Some(next_seq);
                    next_seq += 1;
                }
                2 => {
                    events.push(FixtureEvent::System {
                        event: format!("{{\"tick\":{idx}}}"),
                    });
                }
                _ => {
                    let name = if idx % 2 == 0 {
                        INSTALL_NAME.to_owned()
                    } else {
                        NOTIFICATION_NAME.to_owned()
                    };
                    events.push(FixtureEvent::Other {
                        sequence: next_seq,
                        name,
                    });
                    last_seq = Some(next_seq);
                    next_seq += 1;
                }
            }
        }

        let current_sequence = match last_seq {
            Some(last) if complete => last,
            Some(last) => last + extra_head,
            None if complete => 0,
            None => extra_head,
        };

        let mut recs = Records::new();
        recs.insert("score".to_owned(), serde_json::Value::from(record_val));
        let header = FixtureHeader {
            world_id,
            module_hash: has_hash.then(|| module_hash(&input_bytes)),
            current_sequence,
            complete,
            records: Some(recs),
        };

        let encoded_a = encode(&header, &events);
        let encoded_b = encode(&header, &events);
        prop_assert_eq!(&encoded_a, &encoded_b);

        let decoded = decode(&encoded_a).expect("valid fixture must decode");
        prop_assert_eq!(decoded, Fixture { header, events: events.clone() });

        for ev in &events {
            if matches!(ev, FixtureEvent::System { .. }) {
                prop_assert_eq!(ev.sequence(), 0);
            } else {
                prop_assert!(ev.sequence() >= 1);
            }
        }
    }

    #[test]
    fn prop_fixture_decode_rejects_gaps_overflow_and_unknown_version(
        world_id in "[a-z][a-z0-9_-]{1,16}",
        gap in 2u64..=10,
    ) {
        let header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: None,
            current_sequence: 1 + gap,
            complete: true,
            records: None,
        };
        let gapped = vec![
            FixtureEvent::Chat {
                sequence: 1,
                participant_id: 1,
                text: "a".to_owned(),
            },
            FixtureEvent::Chat {
                sequence: 1 + gap,
                participant_id: 1,
                text: "b".to_owned(),
            },
        ];
        prop_assert!(decode(&encode(&header, &gapped)).is_err());

        // Event sequence exceeding header current_sequence is refused.
        let overflow_header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: 1,
            complete: false,
            records: None,
        };
        let overflow_events = vec![FixtureEvent::Chat {
            sequence: 2,
            participant_id: 1,
            text: "late".to_owned(),
        }];
        prop_assert!(decode(&encode(&overflow_header, &overflow_events)).is_err());

        // Wrong fixture version is refused.
        let valid_text = encode(&overflow_header, &[FixtureEvent::Chat {
            sequence: 1,
            participant_id: 1,
            text: "ok".to_owned(),
        }]);
        let bad_version = valid_text.replacen(
            &format!("\"fixture\":{FIXTURE_VERSION}"),
            &format!("\"fixture\":{}", FIXTURE_VERSION + 1),
            1,
        );
        prop_assert!(decode(&bad_version).is_err());
        prop_assert!(MAX_FIXTURE_BYTES > 0);
    }

    #[test]
    fn prop_first_divergence_symmetry_minimality_and_missing_step(
        step_count in 1usize..=6,
        div_step in 0usize..6,
        base_val in 0i64..=1_000,
        delta in 1i64..=500,
    ) {
        let div_idx = div_step % step_count;
        let mut first = Vec::new();
        for i in 0..step_count {
            let mut records = Records::new();
            records.insert("alpha".to_owned(), serde_json::Value::from(base_val + i as i64));
            records.insert("zeta".to_owned(), serde_json::Value::from(base_val * 2));
            first.push(RecordSnapshot {
                sequence: (i as u64) + 1,
                records,
            });
        }
        prop_assert_eq!(first_divergence(&first, &first), None);

        // Mutate both "zeta" and "alpha" at div_idx: lexicographically smallest ("alpha") wins.
        let mut second = first.clone();
        second[div_idx]
            .records
            .insert("zeta".to_owned(), serde_json::Value::from(base_val * 2 + delta));
        second[div_idx]
            .records
            .insert("alpha".to_owned(), serde_json::Value::from(base_val + div_idx as i64 + delta));

        let div = first_divergence(&first, &second).expect("must detect divergence");
        prop_assert_eq!(div.sequence, (div_idx as u64) + 1);
        prop_assert_eq!(div.key.as_str(), "alpha");
        let rendered = div.to_string();
        prop_assert!(rendered.contains("alpha"));
        prop_assert!(rendered.contains(&format!("sequence {}", div.sequence)), "rendered must contain the sequence");

        // Extra trailing step in second is detected at the extra step's sequence.
        let mut extended = first.clone();
        let mut extra_rec = Records::new();
        extra_rec.insert("tail".to_owned(), serde_json::Value::from(1));
        extended.push(RecordSnapshot {
            sequence: (step_count as u64) + 1,
            records: extra_rec,
        });
        let missing = first_divergence(&first, &extended).expect("extra step diverges");
        prop_assert_eq!(missing.sequence, (step_count as u64) + 1);
        prop_assert_eq!(missing.key.as_str(), "tail");

        let ver = Verification {
            first: id_worlds::world_fixture::Replayed {
                records: None,
                view: None,
                verdict: Verdict::Match,
            },
            second: id_worlds::world_fixture::Replayed {
                records: None,
                view: None,
                verdict: Verdict::Match,
            },
            steps: step_count,
            divergence: None,
        };
        prop_assert!(ver.is_deterministic());
    }

    #[test]
    fn prop_check_module_matches_exact_hash_and_rejects_tampered_bytes(
        wasm in prop::collection::vec(any::<u8>(), 1..=128),
        flip_idx in 0usize..128,
        flip_mask in 1u8..=u8::MAX,
    ) {
        let header = FixtureHeader {
            world_id: "w-1".to_owned(),
            module_hash: Some(module_hash(&wasm)),
            current_sequence: 0,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&header, &wasm).is_ok());

        let mut tampered = wasm;
        let idx = flip_idx % tampered.len();
        tampered[idx] ^= flip_mask;
        prop_assert!(check_module(&header, &tampered).is_err());

        let no_module = FixtureHeader {
            module_hash: None,
            ..header
        };
        prop_assert!(check_module(&no_module, &tampered).is_err());
    }

    #[test]
    fn prop_registry_request_json_roundtrip_and_deny_unknown_fields(
        author in proptest::option::of("[0-9a-f]{64}"),
        name in proptest::option::of("[a-z0-9_-]{1,24}"),
        content_hash in "[0-9a-f]{64}",
        signature in "[0-9a-f]{128}",
        length in 0u64..=10_000_000,
        offset in proptest::option::of(0u64..=10_000),
        limit in proptest::option::of(0usize..=500),
    ) {
        let requests = [
            RegistryRequest::List { author, name },
            RegistryRequest::Fetch {
                content_hash: content_hash.clone(),
            },
            RegistryRequest::Publish { length },
            RegistryRequest::Unpublish {
                content_hash,
                signature,
            },
            RegistryRequest::Tombstones { offset, limit },
        ];
        for req in requests {
            let json = serde_json::to_string(&req).expect("serialize request");
            let back: RegistryRequest =
                serde_json::from_str(&json).expect("deserialize request");
            prop_assert_eq!(back, req);

            // Injecting an unknown field must fail (`deny_unknown_fields`).
            let mut val: serde_json::Value = serde_json::from_str(&json).expect("parse value");
            val.as_object_mut()
                .expect("object")
                .insert("unknown_extra".to_owned(), serde_json::Value::from(1));
            prop_assert!(serde_json::from_value::<RegistryRequest>(val).is_err());
        }

        // Empty List omits optional fields.
        let empty_list = serde_json::to_string(&RegistryRequest::List {
            author: None,
            name: None,
        })
        .expect("serialize empty list");
        prop_assert!(!empty_list.contains("author"));
        prop_assert!(!empty_list.contains("name"));
    }

    #[test]
    fn prop_registry_response_json_roundtrip_and_error_formatting(
        count in 0u64..=100_000,
        length in 0u64..=10_000_000,
        total in proptest::option::of(0u64..=100_000),
        code in "[a-z_]{3,20}",
        message in "[a-zA-Z0-9 ._-]{1,40}",
    ) {
        let responses = [
            RegistryResponse::Records { count },
            RegistryResponse::Bundle { length },
            RegistryResponse::Tombstones { count, total },
            RegistryResponse::Error {
                code: code.clone(),
                message: message.clone(),
            },
        ];
        for resp in responses {
            let json = serde_json::to_string(&resp).expect("serialize response");
            let back: RegistryResponse =
                serde_json::from_str(&json).expect("deserialize response");
            prop_assert_eq!(back, resp);

            let mut val: serde_json::Value = serde_json::from_str(&json).expect("parse value");
            val.as_object_mut()
                .expect("object")
                .insert("unknown_extra".to_owned(), serde_json::Value::from(true));
            prop_assert!(serde_json::from_value::<RegistryResponse>(val).is_err());
        }

        let refused = RegistryNetError::Refused {
            code: code.clone(),
            message: message.clone(),
        };
        let refused_str = refused.to_string();
        prop_assert!(refused_str.contains(&code));
        prop_assert!(refused_str.contains(&message));

        let invalid = RegistryNetError::Invalid(message.clone());
        prop_assert!(invalid.to_string().contains(&message));

        let transport: RegistryNetError = anyhow::anyhow!("transport down").into();
        prop_assert!(transport.to_string().contains("transport down"));

        prop_assert!(!REGISTRY_ALPN.is_empty());
        prop_assert!(MAX_BUNDLE_FILE_BYTES > 0);
        prop_assert!(MAX_LIST_RECORDS > 0);
        prop_assert!(MAX_TOMBSTONES_PAGE > 0);
    }
}
