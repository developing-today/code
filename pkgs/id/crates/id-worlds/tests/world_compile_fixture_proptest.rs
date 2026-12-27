//! Property-based invariant tests for `world_compile` and `world_fixture`
//! (Wave 20 audit, Refs #20785).

use std::collections::BTreeMap;

use id_worlds::world_compile::{
    CompileSpec, MAX_COMPILE_FILES, MAX_COMPILE_FILE_BYTES, check_imports, validate_spec,
};
use id_worlds::world_fixture::{
    FixtureEvent, FixtureHeader, INSTALL_NAME, RecordSnapshot, check_module, decode, encode,
    first_divergence,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn compile_validate_spec_enforces_main_roc_and_count_and_size_bounds(
        extra_count in 0usize..MAX_COMPILE_FILES,
        body in "[a-zA-Z0-9 _\n]{1,64}",
        seed in any::<u64>(),
    ) {
        // Empty spec must be rejected.
        let empty = CompileSpec {
            files: Vec::new(),
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&empty).is_err());

        // Missing main.roc as first file must be rejected.
        let wrong_first = CompileSpec {
            files: vec![("other.roc".to_owned(), body.clone())],
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&wrong_first).is_err());

        // Valid spec with 1..=MAX_COMPILE_FILES unique safe names must pass.
        let mut files = vec![("main.roc".to_owned(), body.clone())];
        for i in 0..extra_count {
            files.push((format!("helper_{i}.roc"), body.clone()));
        }
        let valid = CompileSpec {
            files: files.clone(),
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&valid).is_ok());

        // Exceeding MAX_COMPILE_FILES must be rejected.
        let mut too_many = vec![("main.roc".to_owned(), body.clone())];
        for i in 0..MAX_COMPILE_FILES {
            too_many.push((format!("extra_{i}.roc"), body.clone()));
        }
        let over_files = CompileSpec {
            files: too_many,
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&over_files).is_err());

        // Single file exceeding MAX_COMPILE_FILE_BYTES must be rejected.
        let oversized = CompileSpec {
            files: vec![("main.roc".to_owned(), "a".repeat(MAX_COMPILE_FILE_BYTES + 1))],
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&oversized).is_err());
    }

    #[test]
    fn compile_validate_spec_rejects_duplicate_and_dot_prefixed_names(
        suffix in "[a-z0-9]{2,8}",
    ) {
        let dup = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), "app [] {}".to_owned()),
                (format!("m_{suffix}.roc"), "x".to_owned()),
                (format!("m_{suffix}.roc"), "y".to_owned()),
            ],
            seed: 1,
            native: false,
        };
        prop_assert!(validate_spec(&dup).is_err());

        let hidden = CompileSpec {
            files: vec![
                ("main.roc".to_owned(), "app [] {}".to_owned()),
                (format!(".hidden_{suffix}.roc"), "x".to_owned()),
            ],
            seed: 1,
            native: false,
        };
        prop_assert!(validate_spec(&hidden).is_err());
    }

    #[test]
    fn compile_check_imports_accepts_granted_and_rejects_ungranted_module(
        mod_suffix in "[A-Z][a-z]{2,8}",
    ) {
        let mod_name = format!("Cap{mod_suffix}");
        // The import checker tokenizes on the singular `import` keyword.
        let src = format!("import pf.{mod_name}\nmain = 1\n");
        let spec = CompileSpec {
            files: vec![("main.roc".to_owned(), src)],
            seed: 0,
            native: false,
        };
        let modules = vec![mod_name.clone()];
        prop_assert!(check_imports(&spec, &modules, std::slice::from_ref(&mod_name)).is_ok());
        prop_assert!(check_imports(&spec, &modules, &[]).is_err());
    }

    #[test]
    fn fixture_encode_decode_roundtrip_preserves_header_and_events(
        world_id in "[a-z0-9-]{3,12}",
        current_seq in 1u64..1000,
        complete in any::<bool>(),
        chat_text in "[a-zA-Z0-9 ]{0,24}",
        input_bytes in prop::collection::vec(any::<u8>(), 0..16),
        participant_id in 1u64..100,
    ) {
        let events = vec![
            FixtureEvent::Chat {
                sequence: 1,
                participant_id,
                text: chat_text,
            },
            FixtureEvent::Input {
                sequence: 2,
                participant_id,
                bytes: input_bytes,
            },
            FixtureEvent::System {
                event: "{\"kind\":\"tick\"}".to_owned(),
            },
            FixtureEvent::Other {
                sequence: 3,
                name: INSTALL_NAME.to_owned(),
            },
        ];

        // `decode` now validates the event window against the header: a
        // complete history must end exactly at the header sequence, and
        // no event may sit beyond it. The sequenced events end at 3, so
        // a complete header sits at 3 and a partial one at or after it.
        let header = FixtureHeader {
            world_id,
            module_hash: Some("a".repeat(64)),
            current_sequence: if complete { 3 } else { current_seq.max(3) },
            complete,
            records: None,
        };

        let encoded = encode(&header, &events);
        let decoded = match decode(&encoded) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };

        prop_assert_eq!(decoded.header, header);
        prop_assert_eq!(decoded.events, events);
    }

    #[test]
    fn fixture_event_sequence_and_check_module_refusal_invariants(
        seq in 1u64..10_000,
        pid in 0u64..100,
        wasm in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let chat = FixtureEvent::Chat {
            sequence: seq,
            participant_id: pid,
            text: "hi".to_owned(),
        };
        let sys = FixtureEvent::System {
            event: "{}".to_owned(),
        };
        prop_assert_eq!(chat.sequence(), seq);
        prop_assert_eq!(sys.sequence(), 0);

        let no_mod_header = FixtureHeader {
            world_id: "w-1".to_owned(),
            module_hash: None,
            current_sequence: seq,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&no_mod_header, &wasm).is_err());

        let wrong_hash_header = FixtureHeader {
            world_id: "w-1".to_owned(),
            module_hash: Some("not-a-matching-hash".to_owned()),
            current_sequence: seq,
            complete: true,
            records: None,
        };
        prop_assert!(check_module(&wrong_hash_header, &wasm).is_err());
    }

    #[test]
    fn fixture_first_divergence_identifies_earliest_step_and_sorted_key(
        base_seq in 1u64..100,
        v1 in any::<i64>(),
        v2 in any::<i64>(),
    ) {
        prop_assume!(v1 != v2);
        let mut r_same = BTreeMap::new();
        r_same.insert("a_key".to_owned(), serde_json::json!(v1));
        r_same.insert("b_key".to_owned(), serde_json::json!(v1));

        let mut r_diff = r_same.clone();
        r_diff.insert("a_key".to_owned(), serde_json::json!(v2));
        r_diff.insert("b_key".to_owned(), serde_json::json!(v2));

        let s1 = vec![
            RecordSnapshot {
                sequence: base_seq,
                records: r_same.clone(),
            },
            RecordSnapshot {
                sequence: base_seq.saturating_add(1),
                records: r_same.clone(),
            },
        ];
        let s2 = vec![
            RecordSnapshot {
                sequence: base_seq,
                records: r_same,
            },
            RecordSnapshot {
                sequence: base_seq.saturating_add(1),
                records: r_diff,
            },
        ];

        prop_assert_eq!(first_divergence(&s1, &s1), None);
        let Some(div) = first_divergence(&s1, &s2) else {
            return Err(TestCaseError::fail("expected divergence at step 2"));
        };
        prop_assert_eq!(div.sequence, base_seq.saturating_add(1));
        prop_assert_eq!(div.key, "a_key");
        prop_assert_eq!(div.first, Some(serde_json::json!(v1)));
        prop_assert_eq!(div.second, Some(serde_json::json!(v2)));
    }
}
