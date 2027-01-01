//! Property-based edge-case tests for `id_worlds::world_native::graph_reads::scalar`.
//!
//! Exercises `scalar::read`, `scalar::Journal::reference`, and
//! `scalar::Journal::replay` across UTF-8 and binary payloads, negative
//! replayable outcomes (`not_found`, `bad_content`, `unavailable`,
//! `result_too_large`), and grant/limit enforcement.

use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;
use id_core::portable_graph::{cid, file, validate};
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_reads::{Grant, Limits, scalar};
use proptest::prelude::*;
use serde_json::{Value, json};

const VALID_BUILD_SHA256: &str =
    "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";

const fn valid_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 1 << 20,
        bandwidth: 1 << 20,
        output: 1 << 20,
        input: 256 << 10,
        effects: 32,
    }
}

struct ScalarReader {
    request_id: String,
    object: String,
    events: Vec<String>,
}

impl ScalarReader {
    fn new(request_id: &str, object: &str) -> Self {
        Self {
            request_id: request_id.to_owned(),
            object: object.to_owned(),
            events: Vec::new(),
        }
    }
}

impl WorldProgram for ScalarReader {
    fn wants(&mut self) -> Result<Option<String>> {
        Ok(Some(
            json!({
                "requests": [{
                    "id": self.request_id,
                    "cap": "graph.get",
                    "args": { "ref": self.object }
                }]
            })
            .to_string(),
        ))
    }

    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        if let WorldEventKind::System { event } = &event.kind {
            self.events.push(event.clone());
        }
        Ok(())
    }
}

fn make_file_descriptor(payload: &[u8]) -> Result<(String, Value)> {
    let size_u64 = u64::try_from(payload.len())?;
    let descriptor = file(&cid(payload), size_u64, "id.blob/v1", &[], "bytes")?;
    let object_id = validate(&descriptor)?;
    Ok((object_id, descriptor))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `scalar::read` delivers an `ok: true` result matching the pinned content
    /// digest for both UTF-8 and arbitrary binary payloads, records exact
    /// bandwidth, and `Journal::replay` reproduces the exact event bytes.
    #[test]
    fn scalar_read_and_replay_roundtrip_preserves_utf8_and_binary_payloads(
        payload in prop::collection::vec(any::<u8>(), 0..=1024),
        req_suffix in "[a-z0-9]{1,12}",
    ) {
        let Ok((object_id, descriptor)) = make_file_descriptor(&payload) else {
            prop_assert!(false, "descriptor construction should succeed");
            return Ok(());
        };
        let req_id = format!("req-{req_suffix}");
        let active = || true;
        let pulls = AtomicUsize::new(0);
        let observe = |count: usize, _bytes: usize| {
            pulls.fetch_add(count, Ordering::Relaxed);
        };
        let grant = Grant {
            object: &object_id,
            file: &descriptor,
            publisher: "pub-1",
            app: "app-1",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy-1",
            active: &active,
            observe: &observe,
            limits: valid_limits(),
        };

        let mut reader = ScalarReader::new(&req_id, &object_id);
        let payload_clone = payload.clone();
        let res = scalar::read(&mut reader, &grant, move |_obj, _size| {
            Ok(Some(payload_clone))
        });
        prop_assert!(res.is_ok(), "scalar::read failed");

        if let Ok(journal) = res {
            prop_assert_eq!(journal.bandwidth, payload.len());
            prop_assert_eq!(pulls.load(Ordering::Relaxed), 1);
            prop_assert_eq!(reader.events.len(), 1);

            if let Some(first_event) = reader.events.first() {
                let parsed: Result<Value, _> = serde_json::from_str(first_event);
                prop_assert!(parsed.is_ok(), "delivered event must be valid JSON");
                if let Ok(v) = parsed {
                    prop_assert_eq!(v["ok"].as_bool(), Some(true));
                    prop_assert_eq!(v["id"].as_str(), Some(req_id.as_str()));
                    let expected_ref = cid(&payload);
                    prop_assert_eq!(v["value"]["ref"].as_str(), Some(expected_ref.as_str()));
                }
            }

            let ref_a = journal.reference();
            let ref_b = journal.reference();
            prop_assert!(ref_a.is_ok() && ref_b.is_ok());
            if let (Ok(ra), Ok(rb)) = (ref_a, ref_b) {
                prop_assert_eq!(ra, rb);
            }

            let mut replay_reader = ScalarReader::new(&req_id, &object_id);
            let replay = journal.replay(&mut replay_reader, &grant);
            prop_assert!(replay.is_ok(), "journal.replay should succeed");
            prop_assert_eq!(replay_reader.events, reader.events);
        }
    }

    /// `scalar::read` converts `Ok(None)`, hash-mismatched bytes, and transport
    /// `io::Error` into replayable `ok: false` journal results (`not_found`,
    /// `bad_content`, `unavailable`).
    #[test]
    fn scalar_read_records_replayable_negative_outcomes_for_miss_mismatch_and_io_error(
        payload in prop::collection::vec(any::<u8>(), 1..=256),
        mode in 0u8..3u8,
    ) {
        let Ok((object_id, descriptor)) = make_file_descriptor(&payload) else {
            prop_assert!(false, "descriptor construction should succeed");
            return Ok(());
        };
        let active = || true;
        let observe = |_count: usize, _bytes: usize| {};
        let grant = Grant {
            object: &object_id,
            file: &descriptor,
            publisher: "pub-1",
            app: "app-1",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy-1",
            active: &active,
            observe: &observe,
            limits: valid_limits(),
        };

        let mut reader = ScalarReader::new("neg-1", &object_id);
        let expected_error = match mode {
            0 => "not_found",
            1 => "bad_content",
            _ => "unavailable",
        };
        let mut corrupted = payload.clone();
        if let Some(first) = corrupted.first_mut() {
            *first = first.wrapping_add(1);
        }

        let res = scalar::read(&mut reader, &grant, move |_obj, _size| match mode {
            0 => Ok(None),
            1 => Ok(Some(corrupted)),
            _ => Err(io::Error::new(io::ErrorKind::ConnectionReset, "offline")),
        });
        prop_assert!(res.is_ok(), "negative outcome should still journal cleanly");

        if let Ok(journal) = res {
            match mode {
                0 => prop_assert_eq!(journal.bandwidth, 0),
                1 | 2 => prop_assert_eq!(journal.bandwidth, payload.len()),
                _ => {}
            }
            prop_assert_eq!(reader.events.len(), 1);
            if let Some(ev) = reader.events.first() {
                let parsed: Result<Value, _> = serde_json::from_str(ev);
                prop_assert!(parsed.is_ok());
                if let Ok(v) = parsed {
                    prop_assert_eq!(v["ok"].as_bool(), Some(false));
                    prop_assert_eq!(v["value"]["error"].as_str(), Some(expected_error));
                }
            }
            let mut replay_reader = ScalarReader::new("neg-1", &object_id);
            prop_assert!(journal.replay(&mut replay_reader, &grant).is_ok());
            prop_assert_eq!(replay_reader.events, reader.events);
        }
    }

    /// `scalar::read` refuses over-budget objects with a replayable
    /// `result_too_large` error without invoking `fetch`, and aborts with `Err`
    /// when the grant is inactive or has a malformed `build_sha256`.
    #[test]
    fn scalar_read_refuses_oversize_limits_and_inactive_or_bad_grants(
        payload in prop::collection::vec(any::<u8>(), 2..=256),
    ) {
        let Ok((object_id, descriptor)) = make_file_descriptor(&payload) else {
            prop_assert!(false, "descriptor construction should succeed");
            return Ok(());
        };
        let active_yes = || true;
        let active_no = || false;
        let observe = |_count: usize, _bytes: usize| {};

        let mut tight_limits = valid_limits();
        tight_limits.output = payload.len().saturating_sub(1);
        let tight_grant = Grant {
            object: &object_id,
            file: &descriptor,
            publisher: "pub-1",
            app: "app-1",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy-1",
            active: &active_yes,
            observe: &observe,
            limits: tight_limits,
        };

        let fetch_calls = AtomicUsize::new(0);
        let fetch_calls_ref = &fetch_calls;
        let mut reader = ScalarReader::new("big-1", &object_id);
        let res = scalar::read(&mut reader, &tight_grant, move |_obj, _size| {
            fetch_calls_ref.fetch_add(1, Ordering::Relaxed);
            Ok(Some(payload))
        });
        prop_assert!(res.is_ok(), "oversize object should yield replayable refusal");
        prop_assert_eq!(fetch_calls.load(Ordering::Relaxed), 0);
        if let Ok(journal) = res {
            prop_assert_eq!(journal.bandwidth, 0);
            if let Some(ev) = reader.events.first() {
                let parsed: Result<Value, _> = serde_json::from_str(ev);
                prop_assert!(parsed.is_ok());
                if let Ok(v) = parsed {
                    prop_assert_eq!(v["ok"].as_bool(), Some(false));
                    prop_assert_eq!(v["value"]["error"].as_str(), Some("result_too_large"));
                }
            }
        }

        let inactive_grant = Grant {
            active: &active_no,
            limits: valid_limits(),
            ..tight_grant
        };
        let mut inactive_reader = ScalarReader::new("inact-1", &object_id);
        prop_assert!(
            scalar::read(&mut inactive_reader, &inactive_grant, |_o, _s| Ok(None)).is_err()
        );

        let bad_sha_grant = Grant {
            build_sha256: "INVALID",
            limits: valid_limits(),
            ..tight_grant
        };
        let mut bad_sha_reader = ScalarReader::new("sha-1", &object_id);
        prop_assert!(
            scalar::read(&mut bad_sha_reader, &bad_sha_grant, |_o, _s| Ok(None)).is_err()
        );
    }
}
