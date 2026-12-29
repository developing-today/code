//! Property-based audit suite for `id_store::collab_graph::wire`
//! (`pkgs/id/crates/id-store/src/collab_graph/wire.rs`), exercised through
//! `DocumentLog::sign` and `DocumentLog::accept` step-frame decoding.
//!
//! Refs #32506, #32508.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T15:55:13Z,
//! local=2026-12-29T09:55:13-06:00.

use anyhow::Result;
use id_store::collab_graph::{Descriptor, DocumentLog, Session, witness::NoteWitness};
use p2panda_core::SigningKey;
use proptest::prelude::*;
use serde_json::{Value, json};
use tempfile::tempdir;

const MAX_SAFE_INT: u64 = (1_u64 << 53) - 1;

fn graph(ch: char) -> String {
    let mut s = String::with_capacity(24 + 64);
    s.push_str("content/raw-blake3-256.");
    for _ in 0..64 {
        s.push(ch);
    }
    s
}

fn pm(text: &str) -> Value {
    json!({"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":text}]}]})
}

struct WireFixture {
    log: DocumentLog,
    key: SigningKey,
    session: Session,
}

impl WireFixture {
    fn new(path: &std::path::Path, seed: u8) -> Result<Self> {
        let log = DocumentLog::open(path)?;
        let key = SigningKey::from_bytes(&[seed; 32]);
        let owner = *key.verifying_key().as_bytes();
        let template = Descriptor::new(
            &"0".repeat(64),
            "namespace",
            &graph('d'),
            "rich",
            &graph('e'),
            "private",
        )?;
        let (d, w) = NoteWitness::create(&key, &template, &pm("init"), [seed; 32])?;
        log.save_verified(&d, &[], None, &pm("init"), &w, owner, |_, _, _| Ok(()))?;
        let doc = d.id()?;
        let session = Session {
            doc,
            session: "wire-audit".into(),
            host: hex::encode(owner),
            initial_head: d.origin,
            initial_version: 0,
        };
        Ok(Self { log, key, session })
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_valid_step_frame_roundtrips_through_sign_and_accept(
        key_seed in 1u8..=250u8,
        step_count in 1usize..=5usize,
        client_id in 1u64..100_000u64,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let f = WireFixture::new(&dir.path().join("valid.redb"), key_seed)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let steps: Vec<Value> = (0..step_count)
            .map(|i| {
                json!({
                    "stepType": "replace",
                    "from": i + 1,
                    "to": i + 1,
                    "slice": {"content": [{"type": "text", "text": "x"}]}
                })
            })
            .collect();
        let frame = rmp_serde::to_vec(&(1_u8, 0_u64, steps.clone(), client_id))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let signed = f
            .log
            .sign(&f.session, &f.key, &graph('c'), &frame)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let batch = f
            .log
            .accept(
                &f.session,
                &signed,
                |b| b.authority == graph('c'),
                |decoded| {
                    anyhow::ensure!(decoded == steps.as_slice(), "decoded step mismatch");
                    Ok(())
                },
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(batch.base_version, 0);
        prop_assert_eq!(batch.steps, u64::try_from(step_count).unwrap_or(0));
    }

    #[test]
    fn prop_wire_rejects_prototype_pollution_map_keys(
        key_seed in 1u8..=250u8,
        bad_key in prop_oneof![Just("__proto__"), Just("constructor"), Just("prototype")],
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let f = WireFixture::new(&dir.path().join("proto.redb"), key_seed)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let mut obj = serde_json::Map::new();
        obj.insert("stepType".to_owned(), Value::String("replace".to_owned()));
        obj.insert(bad_key.to_owned(), Value::Bool(true));
        let frame = rmp_serde::to_vec(&(1_u8, 0_u64, vec![Value::Object(obj)], 7_u64))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(f.log.sign(&f.session, &f.key, &graph('c'), &frame).is_err());
    }

    #[test]
    fn prop_wire_rejects_unsafe_editor_integers_above_max_index(
        key_seed in 1u8..=250u8,
        delta in 1u64..1_000_000u64,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let f = WireFixture::new(&dir.path().join("unsafe_int.redb"), key_seed)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let unsafe_int = MAX_SAFE_INT.saturating_add(delta);
        let step = json!({"stepType": "replace", "from": 1, "to": 1});
        let bad_client = rmp_serde::to_vec(&(1_u8, 0_u64, vec![step.clone()], unsafe_int))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(f.log.sign(&f.session, &f.key, &graph('c'), &bad_client).is_err());

        let bad_step_val = json!({"stepType": "replace", "from": unsafe_int, "to": 1});
        let bad_step = rmp_serde::to_vec(&(1_u8, 0_u64, vec![bad_step_val], 7_u64))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(f.log.sign(&f.session, &f.key, &graph('c'), &bad_step).is_err());
    }

    #[test]
    fn prop_wire_rejects_empty_or_non_object_step_arrays(
        key_seed in 1u8..=250u8,
        non_obj in prop_oneof![Just(Value::Null), Just(Value::Bool(true)), Just(json!(42)), Just(json!("str"))],
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let f = WireFixture::new(&dir.path().join("bad_steps.redb"), key_seed)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let empty = rmp_serde::to_vec(&(1_u8, 0_u64, Vec::<Value>::new(), 7_u64))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(f.log.sign(&f.session, &f.key, &graph('c'), &empty).is_err());

        let scalar_step = rmp_serde::to_vec(&(1_u8, 0_u64, vec![non_obj], 7_u64))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert!(f.log.sign(&f.session, &f.key, &graph('c'), &scalar_step).is_err());
    }

    #[test]
    fn prop_wire_rejects_truncated_and_trailing_byte_frames(
        key_seed in 1u8..=250u8,
        trail in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let f = WireFixture::new(&dir.path().join("framing.redb"), key_seed)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let step = json!({"stepType": "replace", "from": 1, "to": 1});
        let valid = rmp_serde::to_vec(&(1_u8, 0_u64, vec![step], 7_u64))
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let cut = valid.len().saturating_sub(1);
        prop_assert!(f.log.sign(&f.session, &f.key, &graph('c'), &valid[..cut]).is_err());

        let mut with_trailing = valid;
        with_trailing.extend_from_slice(&trail);
        prop_assert!(f.log.sign(&f.session, &f.key, &graph('c'), &with_trailing).is_err());
    }
}
