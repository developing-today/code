//! Cross-module property-based tests for `world_compile`, `world_fixture`,
//! and `world_functions` (`Refs #20785`).
//!
//! Covers `CompileSpec` file-count bounds, `world_fixture` encode/decode
//! round-trips, module hash checks, and `first_divergence` localization,
//! and `FunctionRegistry` expectation gating, publish, and tick-boundary
//! activation transitions.

use id_worlds::world::{ModuleProvenance, SourceBuildProvenance};
use id_worlds::world_compile::{
    CompileSpec, FunctionArtifact, FunctionBinding, FunctionInterface, FunctionShape,
    MAX_COMPILE_FILES, validate_spec,
};
use std::collections::BTreeMap;

use id_worlds::world_fixture::{
    FIXTURE_VERSION, FixtureEvent, FixtureHeader, RecordSnapshot, check_module, decode, encode,
    first_divergence,
};
use serde_json::json;
use id_worlds::world_functions::{
    BoundaryOutcome, FunctionRegistry, InstantiateOutcome, RejectionReason, RestoreOutcome,
};
use proptest::prelude::*;

fn make_artifact(function: &str, bytes: &[u8]) -> (FunctionBinding, FunctionArtifact) {
    let iface = FunctionInterface::new(
        function.to_owned(),
        FunctionShape {
            input: "bytes".to_owned(),
            output: "bytes".to_owned(),
            state_schema: "v1".to_owned(),
        },
        Vec::new(),
    );
    let binding = FunctionBinding::expecting(&iface);
    let module_hash = blake3::hash(bytes).to_hex().to_string();
    let artifact = FunctionArtifact {
        function: function.to_owned(),
        module: bytes.to_vec(),
        diagnostics: String::new(),
        provenance: ModuleProvenance::SourceBuild(SourceBuildProvenance {
            schema_version: 1,
            compiler_blake3: "22".repeat(32),
            compiler_version: "roc-0.0".to_owned(),
            platform_blake3: "00".repeat(32),
            source_blake3: "11".repeat(32),
            target: "wasm32".to_owned(),
            arguments: Vec::new(),
        }),
        module_hash,
        interface_hash: iface.interface_hash(),
        interface: iface,
    };
    (binding, artifact)
}

proptest! {
    #[test]
    fn world_compile_validate_spec_enforces_file_count_bounds(
        file_count in 1_usize..=16_usize,
        seed in any::<u64>(),
        native in any::<bool>(),
    ) {
        let empty = CompileSpec {
            files: Vec::new(),
            seed,
            native,
        };
        prop_assert!(validate_spec(&empty).is_err());

        let count = file_count.min(MAX_COMPILE_FILES);
        let valid = CompileSpec {
            files: (0..count)
                .map(|i| {
                    let name = if i == 0 {
                        "main.roc".to_owned()
                    } else {
                        format!("mod_{i}.roc")
                    };
                    (name, format!("val_{i} = {i}"))
                })
                .collect(),
            seed,
            native,
        };
        prop_assert!(validate_spec(&valid).is_ok());

        let overflow = CompileSpec {
            files: (0..=MAX_COMPILE_FILES)
                .map(|i| (format!("f_{i}.roc"), "x = 1".to_owned()))
                .collect(),
            seed,
            native,
        };
        prop_assert!(validate_spec(&overflow).is_err());
    }

    #[test]
    fn world_fixture_encode_decode_roundtrip_and_module_hash_check(
        world_id in "[a-z][a-z0-9-]{2,16}",
        wasm_bytes in prop::collection::vec(any::<u8>(), 1..64),
        texts in prop::collection::vec("[a-zA-Z0-9 ]{1,24}", 1..8),
    ) {
        prop_assert_eq!(FIXTURE_VERSION, 1);
        let hash = blake3::hash(&wasm_bytes).to_hex().to_string();
        let header = FixtureHeader {
            world_id: world_id.clone(),
            module_hash: Some(hash),
            current_sequence: texts.len() as u64,
            complete: true,
            records: None,
        };
        let events: Vec<FixtureEvent> = texts
            .iter()
            .enumerate()
            .map(|(idx, t)| FixtureEvent::Chat {
                sequence: (idx as u64) + 1,
                participant_id: 1,
                text: t.clone(),
            })
            .collect();

        let encoded = encode(&header, &events);
        let fixture = decode(&encoded)
            .map_err(|e| TestCaseError::fail(format!("decode failed: {e}")))?;
        let (dec_header, dec_events) = (fixture.header, fixture.events);
        prop_assert_eq!(&dec_header, &header);
        prop_assert_eq!(&dec_events, &events);

        prop_assert!(check_module(&dec_header, &wasm_bytes).is_ok());
        let mut tampered = wasm_bytes;
        tampered[0] ^= 0xFF;
        prop_assert!(check_module(&dec_header, &tampered).is_err());
    }

    #[test]
    fn world_fixture_first_divergence_pinpoints_exact_mismatch(
        texts in prop::collection::vec("[a-z]{2,10}", 1..10),
        flip_idx in 0_usize..10_usize,
    ) {
        let snaps_a: Vec<RecordSnapshot> = texts
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut records = BTreeMap::new();
                records.insert("k".to_owned(), json!(t));
                RecordSnapshot {
                    sequence: (i as u64) + 1,
                    records,
                }
            })
            .collect();
        prop_assert_eq!(first_divergence(&snaps_a, &snaps_a), None);

        let target = flip_idx % snaps_a.len();
        let mut snaps_b = snaps_a.clone();
        snaps_b[target]
            .records
            .insert("k".to_owned(), json!(format!("{}-mut", texts[target])));
        let div = first_divergence(&snaps_a, &snaps_b);
        let Some(d) = div else {
            return Err(TestCaseError::fail("expected divergence on mutated snapshot"));
        };
        prop_assert_eq!(d.sequence, (target as u64) + 1);
        prop_assert_eq!(d.key.as_str(), "k");
    }

    #[test]
    fn world_functions_registry_requires_expectation_and_activates_on_tick(
        owner in "[a-z][a-z0-9-]{2,12}",
        fn_name in "[a-z][a-z0-9_]{2,12}",
        module_bytes in prop::collection::vec(any::<u8>(), 4..48),
    ) {
        let mut reg = FunctionRegistry::new();
        let (binding, artifact) = make_artifact(&fn_name, &module_bytes);

        let err = reg.publish(&owner, &fn_name, &artifact, InstantiateOutcome::Ready);
        prop_assert!(matches!(err, Err(RejectionReason::NoExpectation { .. })), "expected Err");
        prop_assert_eq!(reg.rejections(&owner, &fn_name).len(), 1);

        let exp_ver = reg.set_expectation(&owner, binding);
        prop_assert_eq!(exp_ver, 1);

        let accepted = reg
            .publish(&owner, &fn_name, &artifact, InstantiateOutcome::Ready)
            .map_err(|e| TestCaseError::fail(format!("publish failed: {e:?}")))?;
        prop_assert_eq!(accepted.version, 1);
        prop_assert_eq!(accepted.superseded, None);
        prop_assert!(reg.pending(&owner, &fn_name).is_some());
        prop_assert!(reg.resolve(&owner, &fn_name).is_none());

        let outcome = reg.tick_boundary(&owner, &fn_name, |_swap| RestoreOutcome::Restored);
        prop_assert_eq!(
            outcome,
            BoundaryOutcome::Activated {
                version: 1,
                previous: None,
            }
        );
        let Some(active) = reg.resolve(&owner, &fn_name) else {
            return Err(TestCaseError::fail("expected active function after tick_boundary"));
        };
        prop_assert_eq!(active.version, 1);
        prop_assert_eq!(
            reg.tick_boundary(&owner, &fn_name, |_swap| RestoreOutcome::Restored),
            BoundaryOutcome::NothingPending
        );
    }

    #[test]
    fn world_functions_registry_sequential_publish_and_promotion(
        owner in "[a-z][a-z0-9-]{2,12}",
        fn_name in "[a-z][a-z0-9_]{2,12}",
        bytes_v1 in prop::collection::vec(any::<u8>(), 4..32),
        bytes_v2 in prop::collection::vec(any::<u8>(), 4..32),
    ) {
        prop_assume!(bytes_v1 != bytes_v2);
        let mut reg = FunctionRegistry::new();
        let (binding, art_v1) = make_artifact(&fn_name, &bytes_v1);
        let (_, art_v2) = make_artifact(&fn_name, &bytes_v2);

        reg.set_expectation(&owner, binding);
        let p1 = reg
            .publish(&owner, &fn_name, &art_v1, InstantiateOutcome::Ready)
            .map_err(|e| TestCaseError::fail(format!("publish v1 failed: {e:?}")))?;
        prop_assert_eq!(p1.version, 1);
        let b1 = reg.tick_boundary(&owner, &fn_name, |_| RestoreOutcome::Restored);
        prop_assert_eq!(
            b1,
            BoundaryOutcome::Activated {
                version: 1,
                previous: None,
            }
        );

        let p2 = reg
            .publish(&owner, &fn_name, &art_v2, InstantiateOutcome::Ready)
            .map_err(|e| TestCaseError::fail(format!("publish v2 failed: {e:?}")))?;
        prop_assert_eq!(p2.version, 2);
        let b2 = reg.tick_boundary(&owner, &fn_name, |_| RestoreOutcome::Restored);
        prop_assert_eq!(
            b2,
            BoundaryOutcome::Activated {
                version: 2,
                previous: Some(1),
            }
        );
        let Some(active) = reg.resolve(&owner, &fn_name) else {
            return Err(TestCaseError::fail("expected v2 active"));
        };
        prop_assert_eq!(active.version, 2);
    }
}
