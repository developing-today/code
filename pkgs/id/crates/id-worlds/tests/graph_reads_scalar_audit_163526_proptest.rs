//! Property-based and boundary audit tests for `id_worlds::world_native::graph_reads::scalar`.
//!
//! Exercises single-object scalar `graph.get` invariants:
//! - UTF-8 vs base64 encoding selection and byte-exact payload round-trip
//! - Content-CID and descriptor-CID addressing under the same pinned file descriptor
//! - Zero-bandwidth receipt-stable replay and policy/request binding enforcement
//! - Replayable negative outcomes (`not_found`, `unavailable`, `bad_content`,
//!   `result_too_large`) and their exact bandwidth accounting
//! - Grant/limit validation, oversize-transport aborts, and mid-update grant withdrawal.

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use id_core::portable_graph::{cid, file, validate};
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_reads::{Grant, Limits, scalar};
use proptest::prelude::*;
use serde_json::{Value, json};

const VALID_BUILD_SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn generous_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 1 << 20,
        bandwidth: 1 << 20,
        input: 1 << 20,
        output: 1 << 20,
        effects: 256,
    }
}

struct ScalarGuest {
    wants: String,
    events: Vec<String>,
}

impl ScalarGuest {
    fn new(req_id: &str, object_id: &str) -> Self {
        Self {
            wants: json!({
                "requests": [{
                    "cap": "graph.get",
                    "id": req_id,
                    "args": { "ref": object_id }
                }]
            })
            .to_string(),
            events: Vec::new(),
        }
    }

    fn with_raw_wants(wants: String) -> Self {
        Self {
            wants,
            events: Vec::new(),
        }
    }
}

impl WorldProgram for ScalarGuest {
    fn wants(&mut self) -> Result<Option<String>> {
        Ok(Some(self.wants.clone()))
    }

    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        let WorldEventKind::System { event } = &event.kind else {
            bail!("expected System event");
        };
        self.events.push(event.clone());
        Ok(())
    }
}

struct RevokingGuest {
    wants: String,
    events: Vec<String>,
    active_flag: std::sync::Arc<AtomicBool>,
}

impl WorldProgram for RevokingGuest {
    fn wants(&mut self) -> Result<Option<String>> {
        Ok(Some(self.wants.clone()))
    }

    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        let WorldEventKind::System { event } = &event.kind else {
            bail!("expected System event");
        };
        self.events.push(event.clone());
        self.active_flag.store(false, Ordering::SeqCst);
        Ok(())
    }
}

fn make_grant<'a>(
    object: &'a str,
    descriptor: &'a Value,
    active: &'a dyn Fn() -> bool,
    observe: &'a dyn Fn(usize, usize),
    limits: Limits,
) -> Grant<'a> {
    Grant {
        object,
        file: descriptor,
        publisher: "host",
        app: "viewer",
        build_sha256: VALID_BUILD_SHA,
        policy: "viewer-policy",
        active,
        observe,
        limits,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn scalar_utf8_and_binary_reads_encode_faithfully_and_replay_zero_bandwidth(
        payload in prop_oneof![
            prop::collection::vec(any::<u8>(), 0..=192),
            "[a-zA-Z0-9 _.,!?-]{0,128}".prop_map(String::into_bytes),
        ],
        use_descriptor_id in any::<bool>(),
        req_id in "req-[a-z0-9]{1,8}",
    ) {
        let content_cid = cid(&payload);
        let size_u64 = u64::try_from(payload.len()).unwrap_or(u64::MAX);
        let desc_res = file(&content_cid, size_u64, "application/octet-stream", &[], "bytes");
        prop_assert!(desc_res.is_ok());
        if let Ok(desc) = desc_res {
            let desc_cid_res = validate(&desc);
            prop_assert!(desc_cid_res.is_ok());
            if let Ok(desc_cid) = desc_cid_res {
                let target_id = if use_descriptor_id { &desc_cid } else { &content_cid };
                let active = || true;
                let observe = |_: usize, _: usize| {};
                let mut grant = make_grant(target_id, &desc, &active, &observe, generous_limits());

                let mut guest = ScalarGuest::new(&req_id, target_id);
                let journal_res = scalar::read(&mut guest, &grant, |requested, limit| {
                    if requested != target_id || limit != payload.len() {
                        return Err(io::Error::other("unexpected fetch args"));
                    }
                    Ok(Some(payload.clone()))
                });
                prop_assert!(journal_res.is_ok());
                if let Ok(journal) = journal_res {
                    prop_assert_eq!(journal.bandwidth, payload.len());
                    prop_assert_eq!(guest.events.len(), 1);

                    let parsed: Result<Value, _> = serde_json::from_str(&guest.events[0]);
                    prop_assert!(parsed.is_ok());
                    if let Ok(ev) = parsed {
                        prop_assert_eq!(ev["ok"].as_bool(), Some(true));
                        prop_assert_eq!(ev["id"].as_str(), Some(req_id.as_str()));
                        prop_assert_eq!(ev["value"]["ref"].as_str(), Some(content_cid.as_str()));
                        prop_assert_eq!(ev["value"]["size"].as_u64(), Some(size_u64));

                        let encoding = ev["value"]["encoding"].as_str().unwrap_or("");
                        let data = ev["value"]["data"].as_str().unwrap_or("");
                        if std::str::from_utf8(&payload).is_ok() {
                            prop_assert_eq!(encoding, "utf8");
                            prop_assert_eq!(data.as_bytes(), payload.as_slice());
                        } else {
                            prop_assert_eq!(encoding, "base64");
                            let decoded = STANDARD.decode(data).ok();
                            prop_assert_eq!(decoded.as_deref(), Some(payload.as_slice()));
                        }
                    }

                    // Reference is deterministic.
                    let r1 = journal.reference();
                    let r2 = journal.reference();
                    prop_assert!(r1.is_ok() && r2.is_ok());
                    if let (Ok(a), Ok(b)) = (r1, r2) {
                        prop_assert_eq!(a, b);
                    }

                    // Replay succeeds with zero bandwidth and reproduces the exact event.
                    grant.limits.bandwidth = 0;
                    let mut replay_guest = ScalarGuest::new(&req_id, target_id);
                    prop_assert!(journal.replay(&mut replay_guest, &grant).is_ok());
                    prop_assert_eq!(&replay_guest.events, &guest.events);

                    // Policy or request ID change fails replay.
                    let mut diff_policy = make_grant(target_id, &desc, &active, &observe, grant.limits);
                    diff_policy.policy = "other-policy";
                    let mut g2 = ScalarGuest::new(&req_id, target_id);
                    prop_assert!(journal.replay(&mut g2, &diff_policy).is_err());

                    let mut g3 = ScalarGuest::new("different-req-id", target_id);
                    prop_assert!(journal.replay(&mut g3, &grant).is_err());
                }
            }
        }
    }

    #[test]
    fn scalar_negative_outcomes_are_replayable_with_exact_error_codes_and_bandwidth(
        payload in prop::collection::vec(any::<u8>(), 1..=96),
        mode in 0_u8..4,
    ) {
        let content_cid = cid(&payload);
        let size_u64 = u64::try_from(payload.len()).unwrap_or(u64::MAX);
        if let Ok(desc) = file(&content_cid, size_u64, "application/octet-stream", &[], "bytes") {
            let active = || true;
            let observe = |_: usize, _: usize| {};
            let mut grant = make_grant(&content_cid, &desc, &active, &observe, generous_limits());
            let mut guest = ScalarGuest::new("neg-1", &content_cid);

            let (expected_code, expected_bw, journal_res) = match mode {
                0 => (
                    "not_found",
                    0_usize,
                    scalar::read(&mut guest, &grant, |_, _| Ok(None)),
                ),
                1 => (
                    "unavailable",
                    payload.len(),
                    scalar::read(&mut guest, &grant, |_, _| Err(io::Error::other("io down"))),
                ),
                2 => {
                    let mut corrupted = payload.clone();
                    corrupted[0] ^= 0xff;
                    (
                        "bad_content",
                        corrupted.len(),
                        scalar::read(&mut guest, &grant, |_, _| Ok(Some(corrupted))),
                    )
                }
                _ => {
                    let truncated = payload[..payload.len() - 1].to_vec();
                    (
                        "bad_content",
                        truncated.len(),
                        scalar::read(&mut guest, &grant, |_, _| Ok(Some(truncated))),
                    )
                }
            };

            prop_assert!(journal_res.is_ok());
            if let Ok(journal) = journal_res {
                prop_assert_eq!(journal.bandwidth, expected_bw);
                prop_assert_eq!(guest.events.len(), 1);
                if let Ok(ev) = serde_json::from_str::<Value>(&guest.events[0]) {
                    prop_assert_eq!(ev["ok"].as_bool(), Some(false));
                    prop_assert_eq!(ev["value"]["error"].as_str(), Some(expected_code));
                }
                prop_assert!(journal.reference().is_ok());

                // Negative outcomes replay cleanly with zero bandwidth.
                grant.limits.bandwidth = 0;
                let mut replay_guest = ScalarGuest::new("neg-1", &content_cid);
                prop_assert!(journal.replay(&mut replay_guest, &grant).is_ok());
                prop_assert_eq!(&replay_guest.events, &guest.events);
            }
        }
    }

    #[test]
    fn scalar_size_ceilings_return_result_too_large_without_invoking_fetch(
        size in 1_usize..=512,
        ceiling_kind in 0_u8..3,
    ) {
        let payload = vec![b'z'; size];
        let content_cid = cid(&payload);
        let size_u64 = u64::try_from(size).unwrap_or(u64::MAX);
        if let Ok(desc) = file(&content_cid, size_u64, "text/plain", &[], "text") {
            let mut limits = generous_limits();
            match ceiling_kind {
                0 => limits.object = size_u64 - 1,
                1 => limits.output = size - 1,
                _ => limits.in_flight = size - 1,
            }
            let active = || true;
            let observe = |_: usize, _: usize| {};
            let grant = make_grant(&content_cid, &desc, &active, &observe, limits);
            let mut guest = ScalarGuest::new("too-big", &content_cid);
            let fetch_called = AtomicBool::new(false);

            let res = scalar::read(&mut guest, &grant, |_, _| {
                fetch_called.store(true, Ordering::SeqCst);
                Ok(Some(payload.clone()))
            });
            prop_assert!(res.is_ok());
            prop_assert!(!fetch_called.load(Ordering::SeqCst));
            if let Ok(journal) = res {
                prop_assert_eq!(journal.bandwidth, 0);
                if let Ok(ev) = serde_json::from_str::<Value>(&guest.events[0]) {
                    prop_assert_eq!(ev["ok"].as_bool(), Some(false));
                    prop_assert_eq!(ev["value"]["error"].as_str(), Some("result_too_large"));
                }
            }
        }
    }

    #[test]
    fn scalar_grant_and_transport_aborts_are_enforced(
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let content_cid = cid(&payload);
        let size_u64 = u64::try_from(payload.len()).unwrap_or(u64::MAX);
        if let Ok(desc) = file(&content_cid, size_u64, "application/octet-stream", &[], "bytes") {
            let active = || true;
            let inactive = || false;
            let observe = |_: usize, _: usize| {};

            // Inactive grant aborts without calling fetch.
            let g_inactive = make_grant(&content_cid, &desc, &inactive, &observe, generous_limits());
            let mut guest1 = ScalarGuest::new("ab-1", &content_cid);
            prop_assert!(scalar::read(&mut guest1, &g_inactive, |_, _| Ok(Some(payload.clone()))).is_err());
            prop_assert!(guest1.events.is_empty());

            // Uppercase build_sha256 aborts.
            let mut g_upper = make_grant(&content_cid, &desc, &active, &observe, generous_limits());
            g_upper.build_sha256 = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
            let mut guest2 = ScalarGuest::new("ab-2", &content_cid);
            prop_assert!(scalar::read(&mut guest2, &g_upper, |_, _| Ok(Some(payload.clone()))).is_err());

            // Extra argument in request args aborts.
            let g_ok = make_grant(&content_cid, &desc, &active, &observe, generous_limits());
            let mut guest3 = ScalarGuest::with_raw_wants(
                json!({
                    "requests": [{
                        "cap": "graph.get",
                        "id": "ab-3",
                        "args": { "ref": content_cid, "extra": 1 }
                    }]
                })
                .to_string(),
            );
            prop_assert!(scalar::read(&mut guest3, &g_ok, |_, _| Ok(Some(payload.clone()))).is_err());

            // Oversize transport (> size) aborts.
            let mut oversized = payload.clone();
            oversized.push(0);
            let mut guest4 = ScalarGuest::new("ab-4", &content_cid);
            prop_assert!(scalar::read(&mut guest4, &g_ok, |_, _| Ok(Some(oversized))).is_err());
            prop_assert!(guest4.events.is_empty());

            // Bandwidth ceiling below size aborts before delivery.
            let mut bw_limits = generous_limits();
            bw_limits.bandwidth = payload.len() - 1;
            let g_bw = make_grant(&content_cid, &desc, &active, &observe, bw_limits);
            let mut guest5 = ScalarGuest::new("ab-5", &content_cid);
            prop_assert!(scalar::read(&mut guest5, &g_bw, |_, _| Ok(Some(payload.clone()))).is_err());
        }
    }
}

#[test]
fn empty_payload_utf8_read_and_replay_succeeds() {
    let payload: Vec<u8> = Vec::new();
    let content_cid = cid(&payload);
    let desc_res = file(&content_cid, 0, "text/plain", &[], "text");
    assert!(desc_res.is_ok());
    if let Ok(desc) = desc_res {
        let active = || true;
        let observe = |_: usize, _: usize| {};
        let grant = make_grant(&content_cid, &desc, &active, &observe, generous_limits());
        let mut guest = ScalarGuest::new("empty-1", &content_cid);
        let res = scalar::read(&mut guest, &grant, |_, _| Ok(Some(Vec::new())));
        assert!(res.is_ok());
        if let Ok(journal) = res {
            assert_eq!(journal.bandwidth, 0);
            let mut replay = ScalarGuest::new("empty-1", &content_cid);
            assert!(journal.replay(&mut replay, &grant).is_ok());
            assert_eq!(replay.events, guest.events);
        }
    }
}

#[test]
fn grant_withdrawal_during_update_aborts_read() {
    let payload = b"hello".to_vec();
    let content_cid = cid(&payload);
    let desc_res = file(&content_cid, 5, "text/plain", &[], "text");
    assert!(desc_res.is_ok());
    if let Ok(desc) = desc_res {
        let active_flag = std::sync::Arc::new(AtomicBool::new(true));
        let active_ref = std::sync::Arc::clone(&active_flag);
        let active = move || active_ref.load(Ordering::SeqCst);
        let observe = |_: usize, _: usize| {};
        let grant = make_grant(&content_cid, &desc, &active, &observe, generous_limits());
        let mut guest = RevokingGuest {
            wants: json!({
                "requests": [{
                    "cap": "graph.get",
                    "id": "revoke-1",
                    "args": { "ref": content_cid }
                }]
            })
            .to_string(),
            events: Vec::new(),
            active_flag,
        };
        assert!(scalar::read(&mut guest, &grant, |_, _| Ok(Some(payload.clone()))).is_err());
    }
}
