//! Property-based tests for `id_worlds::world_native::graph_reads::scalar`.
//!
//! Exercises scalar read admission, UTF-8/base64 wire encoding roundtrips,
//! replayable refusal outcomes, oversize transport rejection, invalid build
//! digest / inactive grant refusal, and replay binding enforcement.

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, bail};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use id_core::portable_graph::{cid, file, validate};
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_reads::scalar;
use id_worlds::world_native::graph_reads::{Grant, Limits};
use proptest::prelude::*;
use serde_json::{Value, json};

const VALID_BUILD_SHA256: &str =
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct ScalarGuest {
    request_id: String,
    target_ref: String,
    events: Vec<String>,
}

impl ScalarGuest {
    fn new(request_id: String, target_ref: String) -> Self {
        Self {
            request_id,
            target_ref,
            events: Vec::new(),
        }
    }
}

impl WorldProgram for ScalarGuest {
    fn wants(&mut self) -> Result<Option<String>> {
        Ok(Some(
            json!({
                "requests": [{
                    "id": self.request_id,
                    "cap": "graph.get",
                    "args": { "ref": self.target_ref }
                }]
            })
            .to_string(),
        ))
    }

    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        let WorldEventKind::System { event } = &event.kind else {
            bail!("unexpected non-system event");
        };
        self.events.push(event.clone());
        Ok(())
    }
}

fn default_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 1 << 20,
        bandwidth: 1 << 20,
        input: 1 << 20,
        output: 1 << 20,
        effects: 256,
    }
}

fn make_descriptor(bytes: &[u8]) -> Result<(String, String, Value)> {
    let content = cid(bytes);
    let size_u64 = u64::try_from(bytes.len())?;
    // The descriptor format must be one of production's accepted
    // vocabulary ("bytes" | "text" | "json" | "record" —
    // portable_graph.rs check_file); "blob" is refused, so the test's
    // descriptors carry "bytes".
    let desc_val = file(&content, size_u64, "blob", &[], "bytes")?;
    let descriptor_id = validate(&desc_val)?;
    Ok((descriptor_id, content, desc_val))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_scalar_read_and_replay_roundtrip(
        bytes in proptest::collection::vec(any::<u8>(), 0..=2048),
        req_id in "[a-zA-Z0-9_-]{1,24}",
        use_descriptor_ref in any::<bool>(),
    ) {
        let Ok((descriptor_id, content, desc_val)) = make_descriptor(&bytes) else {
            prop_assert!(false, "failed to construct valid file descriptor");
            unreachable!();
        };
        let target_ref = if use_descriptor_ref {
            descriptor_id
        } else {
            content.clone()
        };
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: &target_ref,
            file: &desc_val,
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy",
            active: &active,
            observe: &observe,
            limits: default_limits(),
        };

        let mut guest = ScalarGuest::new(req_id.clone(), target_ref.clone());
        let read_res = scalar::read(&mut guest, &grant, |requested, limit| {
            if requested != target_ref || limit != bytes.len() {
                return Err(io::Error::other("unexpected fetch args"));
            }
            Ok(Some(bytes.clone()))
        });
        let Ok(journal) = read_res else {
            prop_assert!(false, "scalar::read failed for valid payload");
            unreachable!();
        };

        prop_assert_eq!(journal.bandwidth, bytes.len());
        prop_assert_eq!(guest.events.len(), 1);

        let Ok(parsed) = serde_json::from_str::<Value>(&guest.events[0]) else {
            prop_assert!(false, "delivered event was not valid JSON");
            unreachable!();
        };
        prop_assert_eq!(parsed["cap"].as_str(), Some("result"));
        prop_assert_eq!(parsed["id"].as_str(), Some(req_id.as_str()));
        prop_assert_eq!(parsed["ok"].as_bool(), Some(true));
        prop_assert_eq!(parsed["value"]["ref"].as_str(), Some(content.as_str()));
        prop_assert_eq!(parsed["value"]["size"].as_u64(), u64::try_from(bytes.len()).ok());

        let decoded = match parsed["value"]["encoding"].as_str() {
            Some("utf8") => parsed["value"]["data"]
                .as_str()
                .map(|s| s.as_bytes().to_vec()),
            Some("base64") => parsed["value"]["data"]
                .as_str()
                .and_then(|s| STANDARD.decode(s).ok()),
            _ => None,
        };
        prop_assert_eq!(decoded, Some(bytes));

        let ref_a = journal.reference().ok();
        let ref_b = journal.reference().ok();
        prop_assert!(ref_a.is_some());
        prop_assert_eq!(ref_a, ref_b);

        let mut replay_guest = ScalarGuest::new(req_id, target_ref.clone());
        prop_assert!(journal.replay(&mut replay_guest, &grant).is_ok());
        prop_assert_eq!(replay_guest.events, guest.events);
    }

    #[test]
    fn prop_scalar_read_refusals_are_replayable(
        bytes in proptest::collection::vec(any::<u8>(), 1..=512),
        req_id in "[a-zA-Z0-9_-]{1,16}",
        mode in 0u8..4u8,
    ) {
        let Ok((descriptor_id, _content, desc_val)) = make_descriptor(&bytes) else {
            prop_assert!(false, "failed to construct valid file descriptor");
            unreachable!();
        };
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: &descriptor_id,
            file: &desc_val,
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy",
            active: &active,
            observe: &observe,
            limits: default_limits(),
        };

        let mut guest = ScalarGuest::new(req_id.clone(), descriptor_id.clone());
        let expected_code = match mode {
            0 => "not_found",
            1 => "unavailable",
            _ => "bad_content",
        };
        let expected_bw = match mode {
            0 => 0usize,
            1 | 2 => bytes.len(),
            _ => bytes.len().saturating_sub(1),
        };

        let read_res = scalar::read(&mut guest, &grant, |_, _| match mode {
            0 => Ok(None),
            1 => Err(io::Error::other("transport down")),
            2 => {
                let mut corrupted = bytes.clone();
                corrupted[0] ^= 0xFF;
                Ok(Some(corrupted))
            }
            _ => Ok(Some(bytes[..bytes.len().saturating_sub(1)].to_vec())),
        });
        let Ok(journal) = read_res else {
            prop_assert!(false, "refusal outcome should return Ok(Journal)");
            unreachable!();
        };

        prop_assert_eq!(journal.bandwidth, expected_bw);
        prop_assert_eq!(guest.events.len(), 1);
        let Ok(parsed) = serde_json::from_str::<Value>(&guest.events[0]) else {
            prop_assert!(false, "refusal event was not valid JSON");
            unreachable!();
        };
        prop_assert_eq!(parsed["ok"].as_bool(), Some(false));
        prop_assert_eq!(parsed["value"]["error"].as_str(), Some(expected_code));

        let mut replay_guest = ScalarGuest::new(req_id, descriptor_id.clone());
        prop_assert!(journal.replay(&mut replay_guest, &grant).is_ok());
        prop_assert_eq!(replay_guest.events, guest.events);
    }

    #[test]
    fn prop_scalar_read_result_too_large_skips_fetch(
        bytes in proptest::collection::vec(any::<u8>(), 2..=256),
        req_id in "[a-zA-Z0-9_-]{1,16}",
    ) {
        let Ok((descriptor_id, _content, desc_val)) = make_descriptor(&bytes) else {
            prop_assert!(false, "failed to construct valid file descriptor");
            unreachable!();
        };
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let mut limits = default_limits();
        limits.object = u64::try_from(bytes.len().saturating_sub(1)).unwrap_or(0);
        let grant = Grant {
            object: &descriptor_id,
            file: &desc_val,
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy",
            active: &active,
            observe: &observe,
            limits,
        };

        let fetched = Arc::new(AtomicBool::new(false));
        let fetched_flag = Arc::clone(&fetched);
        let mut guest = ScalarGuest::new(req_id.clone(), descriptor_id.clone());
        let read_res = scalar::read(&mut guest, &grant, move |_, _| {
            fetched_flag.store(true, Ordering::SeqCst);
            Ok(Some(bytes.clone()))
        });
        let Ok(journal) = read_res else {
            prop_assert!(false, "result_too_large should be a replayable refusal");
            unreachable!();
        };

        prop_assert!(!fetched.load(Ordering::SeqCst));
        prop_assert_eq!(journal.bandwidth, 0);
        prop_assert_eq!(guest.events.len(), 1);
        let Ok(parsed) = serde_json::from_str::<Value>(&guest.events[0]) else {
            prop_assert!(false, "event was not valid JSON");
            unreachable!();
        };
        prop_assert_eq!(parsed["ok"].as_bool(), Some(false));
        prop_assert_eq!(parsed["value"]["error"].as_str(), Some("result_too_large"));

        let mut replay_guest = ScalarGuest::new(req_id, descriptor_id.clone());
        prop_assert!(journal.replay(&mut replay_guest, &grant).is_ok());
        prop_assert_eq!(replay_guest.events, guest.events);
    }

    #[test]
    fn prop_scalar_read_rejects_oversize_transport(
        bytes in proptest::collection::vec(any::<u8>(), 0..=256),
        extra in 1usize..=32usize,
    ) {
        let Ok((descriptor_id, _content, desc_val)) = make_descriptor(&bytes) else {
            prop_assert!(false, "failed to construct valid file descriptor");
            unreachable!();
        };
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: &descriptor_id,
            file: &desc_val,
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "viewer-policy",
            active: &active,
            observe: &observe,
            limits: default_limits(),
        };

        let mut oversized = bytes;
        oversized.resize(oversized.len().saturating_add(extra), 0x42);
        let mut guest = ScalarGuest::new("req-oversize".to_owned(), descriptor_id.clone());
        let res = scalar::read(&mut guest, &grant, |_, _| Ok(Some(oversized)));
        prop_assert!(res.is_err());
        prop_assert!(guest.events.is_empty());
    }

    #[test]
    fn prop_scalar_read_rejects_invalid_build_sha256_or_inactive_grant(
        bytes in proptest::collection::vec(any::<u8>(), 1..=64),
        bad_build in "[A-Z0-9]{1,63}",
        inactive in any::<bool>(),
    ) {
        let Ok((descriptor_id, _content, desc_val)) = make_descriptor(&bytes) else {
            prop_assert!(false, "failed to construct valid file descriptor");
            unreachable!();
        };
        let build_sha = if inactive {
            VALID_BUILD_SHA256
        } else {
            bad_build.as_str()
        };
        let active_flag = !inactive;
        let active = || active_flag;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: &descriptor_id,
            file: &desc_val,
            publisher: "host",
            app: "viewer",
            build_sha256: build_sha,
            policy: "viewer-policy",
            active: &active,
            observe: &observe,
            limits: default_limits(),
        };

        let fetched = Arc::new(AtomicBool::new(false));
        let fetched_flag = Arc::clone(&fetched);
        let mut guest = ScalarGuest::new("req-bad".to_owned(), descriptor_id.clone());
        let res = scalar::read(&mut guest, &grant, move |_, _| {
            fetched_flag.store(true, Ordering::SeqCst);
            Ok(Some(bytes.clone()))
        });
        prop_assert!(res.is_err());
        prop_assert!(!fetched.load(Ordering::SeqCst));
        prop_assert!(guest.events.is_empty());
    }

    #[test]
    fn prop_scalar_replay_rejects_mutated_policy_or_request_id(
        bytes in proptest::collection::vec(any::<u8>(), 1..=256),
        req_id in "[a-z0-9]{1,12}",
        mutate_policy in any::<bool>(),
    ) {
        let Ok((descriptor_id, _content, desc_val)) = make_descriptor(&bytes) else {
            prop_assert!(false, "failed to construct valid file descriptor");
            unreachable!();
        };
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let grant = Grant {
            object: &descriptor_id,
            file: &desc_val,
            publisher: "host",
            app: "viewer",
            build_sha256: VALID_BUILD_SHA256,
            policy: "policy-a",
            active: &active,
            observe: &observe,
            limits: default_limits(),
        };

        let mut guest = ScalarGuest::new(req_id.clone(), descriptor_id.clone());
        let Ok(journal) = scalar::read(&mut guest, &grant, |_, _| Ok(Some(bytes.clone()))) else {
            prop_assert!(false, "initial scalar::read failed");
            unreachable!();
        };

        let alt_policy = if mutate_policy { "policy-b" } else { "policy-a" };
        let alt_req_id = if mutate_policy {
            req_id
        } else {
            format!("{req_id}-mut")
        };
        let alt_grant = Grant {
            policy: alt_policy,
            ..grant
        };
        let mut replay_guest = ScalarGuest::new(alt_req_id, descriptor_id.clone());
        prop_assert!(journal.replay(&mut replay_guest, &alt_grant).is_err());
        prop_assert!(replay_guest.events.is_empty());
    }
}
