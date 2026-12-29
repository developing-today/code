//! Property-based tests for `world_records`, `world_fixture`, `world_dev`,
//! and `world_compile` (Wave 5 #8 audit, Refs #20785).

#![allow(missing_docs)]

use std::collections::BTreeMap;

use id_worlds::world_compile::{
    CompileSpec, FunctionInterface, FunctionShape, MAX_COMPILE_FILES, validate_spec,
};
use id_worlds::world_fixture::{
    FIXTURE_VERSION, FixtureEvent, FixtureHeader, RecordSnapshot, decode, encode, first_divergence,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_fixture_encode_decode_roundtrip_and_first_divergence(
        world_id in "[a-z0-9_-]{1,20}",
        chat_text in "[a-zA-Z0-9 _.-]{1,32}",
        input_bytes in prop::collection::vec(any::<u8>(), 1..24),
        key in "[a-z][a-z0-9_]{0,12}",
        v1 in "[a-z0-9]{1,12}",
        v2 in "[a-z0-9]{1,12}",
    ) {
        prop_assert_eq!(FIXTURE_VERSION, 1);

        let header = FixtureHeader {
            world_id,
            module_hash: None,
            current_sequence: 2,
            complete: true,
            records: None,
        };
        let events = vec![
            FixtureEvent::Chat {
                sequence: 1,
                participant_id: 1,
                text: chat_text,
            },
            FixtureEvent::Input {
                sequence: 2,
                participant_id: 2,
                bytes: input_bytes,
            },
        ];

        let encoded = encode(&header, &events);
        let decoded = decode(&encoded);
        prop_assert!(decoded.is_ok());
        if let Ok(fixture) = decoded {
            prop_assert_eq!(fixture.header, header);
            prop_assert_eq!(fixture.events, events);
        }

        let mut r1 = BTreeMap::new();
        r1.insert(key.clone(), serde_json::Value::String(v1.clone()));
        let mut r2 = BTreeMap::new();
        r2.insert(key.clone(), serde_json::Value::String(v2.clone()));

        let snap1 = vec![RecordSnapshot { sequence: 1, records: r1 }];
        let snap2 = vec![RecordSnapshot { sequence: 1, records: r2 }];

        prop_assert_eq!(first_divergence(&snap1, &snap1), None);
        if v1 == v2 {
            prop_assert_eq!(first_divergence(&snap1, &snap2), None);
        } else {
            let div = first_divergence(&snap1, &snap2);
            prop_assert!(div.is_some());
            if let Some(d) = div {
                prop_assert_eq!(d.sequence, 1);
                prop_assert_eq!(d.key, key);
                prop_assert_eq!(d.first, Some(serde_json::Value::String(v1)));
                prop_assert_eq!(d.second, Some(serde_json::Value::String(v2)));
            }
        }
    }

    #[test]
    fn prop_compile_validate_spec_enforces_main_roc_and_file_count_bounds(
        extra_count in 0usize..=MAX_COMPILE_FILES,
        seed in any::<u64>(),
    ) {
        // Empty spec is always invalid.
        let empty = CompileSpec {
            files: Vec::new(),
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&empty).is_err());

        // First file not named main.roc is always invalid.
        let wrong_first = CompileSpec {
            files: vec![("Helper.roc".to_owned(), "module []\n".to_owned())],
            seed,
            native: false,
        };
        prop_assert!(validate_spec(&wrong_first).is_err());

        // Valid main.roc plus extra_count helper files succeeds iff total <= MAX_COMPILE_FILES.
        let mut files = vec![("main.roc".to_owned(), "app [main]\n".to_owned())];
        for i in 0..extra_count {
            files.push((format!("Mod{i}.roc"), "module []\n".to_owned()));
        }
        let spec = CompileSpec {
            files,
            seed,
            native: false,
        };
        prop_assert_eq!(validate_spec(&spec).is_ok(), 1 + extra_count <= MAX_COMPILE_FILES);
    }

    #[test]
    fn prop_function_interface_hash_canonical_and_grant_order_independent(
        func_name in "[a-z][a-z0-9_]{0,15}",
        in_shape in "[a-zA-Z0-9_.:-]{1,16}",
        out_shape in "[a-zA-Z0-9_.:-]{1,16}",
        state_schema in "[a-zA-Z0-9_.:-]{1,16}",
        grants in prop::collection::vec("[a-z]{2,8}", 0..5),
    ) {
        let shape = FunctionShape {
            input: in_shape,
            output: out_shape,
            state_schema,
        };
        let mut reversed = grants.clone();
        reversed.reverse();

        let iface_a = FunctionInterface::new(func_name.clone(), shape.clone(), grants);
        let iface_b = FunctionInterface::new(func_name.clone(), shape.clone(), reversed);

        prop_assert_eq!(iface_a.canonical_bytes(), iface_b.canonical_bytes());
        let hash_a = iface_a.interface_hash();
        let hash_b = iface_b.interface_hash();
        prop_assert_eq!(hash_a.len(), 64);
        prop_assert_eq!(&hash_a, &hash_b);

        let iface_diff = FunctionInterface::new(format!("{func_name}_alt"), shape, Vec::new());
        prop_assert_ne!(hash_a, iface_diff.interface_hash());
    }
}
