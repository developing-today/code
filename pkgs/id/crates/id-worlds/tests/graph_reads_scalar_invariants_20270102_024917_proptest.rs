//! Property-based invariants for `id_worlds::world_native::graph_reads::scalar` (Wave 215 audit, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::cell::Cell;
use std::io;

use anyhow::Result;
use id_core::portable_graph::{cid, file, validate};
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_reads::{Grant, Limits, scalar};
use proptest::prelude::*;
use serde_json::{Value, json};

const VALID_BUILD_SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn generous_limits() -> Limits {
    Limits {
        object: 1 << 20,
        in_flight: 1 << 20,
        bandwidth: 1 << 20,
        output: 1 << 20,
        input: 1 << 20,
        effects: 256,
    }
}

struct MockGuest {
    object: String,
    events: Vec<String>,
}

impl MockGuest {
    fn new(object: &str) -> Self {
        Self {
            object: object.to_owned(),
            events: Vec::new(),
        }
    }
}

impl WorldProgram for MockGuest {
    fn wants(&mut self) -> Result<Option<String>> {
        let req = json!({
            "requests": [{
                "id": "scalar-w215",
                "cap": "graph.get",
                "args": { "ref": self.object }
            }]
        });
        Ok(Some(req.to_string()))
    }

    fn update(&mut self, event: &WorldEvent) -> Result<()> {
        let WorldEventKind::System { event } = &event.kind else {
            anyhow::bail!("expected system event");
        };
        self.events.push(event.clone());
        Ok(())
    }
}

fn make_descriptor(bytes: &[u8]) -> Result<(String, String, Value)> {
    let content = cid(bytes);
    let size_u64 = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let desc = file(&content, size_u64, "payload", &[], "bytes")?;
    let descriptor_id = validate(&desc)?;
    Ok((content, descriptor_id, desc))
}

proptest! {
    #[test]
    fn scalar_read_and_replay_utf8_and_binary_encoding_invariants(
        bytes in prop::collection::vec(any::<u8>(), 0..=512),
        by_content in any::<bool>(),
    ) {
        let Ok((content, descriptor_id, desc)) = make_descriptor(&bytes) else {
            return Err(TestCaseError::fail("descriptor construction failed"));
        };
        let target = if by_content { content.as_str() } else { descriptor_id.as_str() };
        let grant = Grant {
            object: target,
            file: &desc,
            publisher: "pub-w215",
            app: "app-w215",
            build_sha256: VALID_BUILD_SHA,
            policy: "pol-w215",
            active: &|| true,
            observe: &|_, _| {},
            limits: generous_limits(),
        };

        let mut guest = MockGuest::new(target);
        let read_res = scalar::read(&mut guest, &grant, |req_obj, limit| {
            if req_obj != target || limit != bytes.len() {
                return Err(io::Error::other("unexpected fetch args"));
            }
            Ok(Some(bytes.clone()))
        });
        prop_assert!(read_res.is_ok(), "valid scalar::read must succeed");
        if let Ok(journal) = read_res {
            prop_assert_eq!(journal.bandwidth, bytes.len());
            prop_assert_eq!(guest.events.len(), 1);
            if let Some(ev_text) = guest.events.first() {
                let parsed = serde_json::from_str::<Value>(ev_text);
                prop_assert!(parsed.is_ok());
                if let Ok(val) = parsed {
                    prop_assert_eq!(val.get("ok").and_then(Value::as_bool), Some(true));
                    let expected_enc = if std::str::from_utf8(&bytes).is_ok() { "utf8" } else { "base64" };
                    prop_assert_eq!(
                        val.get("value").and_then(|v| v.get("encoding")).and_then(Value::as_str),
                        Some(expected_enc)
                    );
                    prop_assert_eq!(
                        val.get("value").and_then(|v| v.get("ref")).and_then(Value::as_str),
                        Some(content.as_str())
                    );
                }
            }

            let ref1 = journal.reference();
            let ref2 = journal.reference();
            prop_assert!(ref1.is_ok());
            prop_assert_eq!(ref1.ok(), ref2.ok());

            let replay_grant = Grant {
                limits: Limits { bandwidth: 0, ..generous_limits() },
                ..grant
            };
            let mut replay_guest = MockGuest::new(target);
            prop_assert!(journal.replay(&mut replay_guest, &replay_grant).is_ok());
            prop_assert_eq!(replay_guest.events, guest.events);
        }
    }

    #[test]
    fn scalar_read_negative_outcomes_are_replayable_and_bound_bandwidth(
        bytes in prop::collection::vec(any::<u8>(), 1..=256),
        mode in 0_u8..3,
    ) {
        let Ok((content, _, desc)) = make_descriptor(&bytes) else {
            return Err(TestCaseError::fail("descriptor construction failed"));
        };
        let grant = Grant {
            object: &content,
            file: &desc,
            publisher: "pub-w215",
            app: "app-w215",
            build_sha256: VALID_BUILD_SHA,
            policy: "pol-w215",
            active: &|| true,
            observe: &|_, _| {},
            limits: generous_limits(),
        };

        let mut corrupted = bytes.clone();
        if let Some(first) = corrupted.first_mut() {
            *first ^= 0xFF;
        }
        let expected_code = match mode {
            0 => "not_found",
            1 => "bad_content",
            _ => "unavailable",
        };
        let expected_bw = if mode == 0 { 0 } else { bytes.len() };

        let mut guest = MockGuest::new(&content);
        let res = scalar::read(&mut guest, &grant, |_, _| match mode {
            0 => Ok(None),
            1 => Ok(Some(corrupted.clone())),
            _ => Err(io::Error::other("transport down")),
        });
        prop_assert!(res.is_ok(), "negative outcome must produce replayable journal");
        if let Ok(journal) = res {
            prop_assert_eq!(journal.bandwidth, expected_bw);
            if let Some(ev_text) = guest.events.first() {
                if let Ok(val) = serde_json::from_str::<Value>(ev_text) {
                    prop_assert_eq!(val.get("ok").and_then(Value::as_bool), Some(false));
                    prop_assert_eq!(
                        val.get("value").and_then(|v| v.get("error")).and_then(Value::as_str),
                        Some(expected_code)
                    );
                }
            }
            let mut replay = MockGuest::new(&content);
            prop_assert!(journal.replay(&mut replay, &grant).is_ok());
            prop_assert_eq!(replay.events, guest.events);
        }
    }

    #[test]
    fn scalar_read_oversize_limits_refuse_without_invoking_fetch(
        bytes in prop::collection::vec(any::<u8>(), 2..=256),
        limit_kind in 0_u8..3,
    ) {
        let Ok((content, _, desc)) = make_descriptor(&bytes) else {
            return Err(TestCaseError::fail("descriptor construction failed"));
        };
        let tighter = bytes.len().saturating_sub(1);
        let mut limits = generous_limits();
        match limit_kind {
            0 => limits.output = tighter,
            1 => limits.in_flight = tighter,
            _ => limits.object = u64::try_from(tighter).unwrap_or(0),
        }
        let grant = Grant {
            object: &content,
            file: &desc,
            publisher: "pub-w215",
            app: "app-w215",
            build_sha256: VALID_BUILD_SHA,
            policy: "pol-w215",
            active: &|| true,
            observe: &|_, _| {},
            limits,
        };

        let fetch_called = Cell::new(false);
        let mut guest = MockGuest::new(&content);
        let res = scalar::read(&mut guest, &grant, |_, _| {
            fetch_called.set(true);
            Ok(Some(bytes.clone()))
        });
        prop_assert!(res.is_ok(), "oversize refusal must be delivered as a negative event");
        prop_assert!(!fetch_called.get(), "fetch must not run when descriptor exceeds limits");
        if let Ok(journal) = res {
            prop_assert_eq!(journal.bandwidth, 0);
            if let Some(ev_text) = guest.events.first() {
                if let Ok(val) = serde_json::from_str::<Value>(ev_text) {
                    prop_assert_eq!(val.get("ok").and_then(Value::as_bool), Some(false));
                    prop_assert_eq!(
                        val.get("value").and_then(|v| v.get("error")).and_then(Value::as_str),
                        Some("result_too_large")
                    );
                }
            }
        }
    }

    #[test]
    fn scalar_read_rejects_bad_sha_revoked_grant_and_invalid_effects(
        bytes in prop::collection::vec(any::<u8>(), 1..=64),
        bad_effects in prop_oneof![Just(0_usize), 257_usize..=512],
    ) {
        let Ok((content, _, desc)) = make_descriptor(&bytes) else {
            return Err(TestCaseError::fail("descriptor construction failed"));
        };

        let bad_sha_grant = Grant {
            object: &content,
            file: &desc,
            publisher: "pub-w215",
            app: "app-w215",
            build_sha256: "INVALID_UPPERCASE_SHA",
            policy: "pol-w215",
            active: &|| true,
            observe: &|_, _| {},
            limits: generous_limits(),
        };
        prop_assert!(
            scalar::read(&mut MockGuest::new(&content), &bad_sha_grant, |_, _| Ok(None)).is_err()
        );

        let revoked_grant = Grant {
            build_sha256: VALID_BUILD_SHA,
            active: &|| false,
            ..bad_sha_grant
        };
        prop_assert!(
            scalar::read(&mut MockGuest::new(&content), &revoked_grant, |_, _| Ok(None)).is_err()
        );

        let bad_eff_grant = Grant {
            build_sha256: VALID_BUILD_SHA,
            active: &|| true,
            limits: Limits { effects: bad_effects, ..generous_limits() },
            ..bad_sha_grant
        };
        prop_assert!(
            scalar::read(&mut MockGuest::new(&content), &bad_eff_grant, |_, _| Ok(None)).is_err()
        );
    }

    #[test]
    fn scalar_journal_replay_refuses_policy_or_authority_drift(
        bytes in prop::collection::vec(any::<u8>(), 1..=128),
        alt_policy in "[a-z0-9_-]{1,16}".prop_filter("distinct policy", |p| p != "pol-w215"),
    ) {
        let Ok((content, _, desc)) = make_descriptor(&bytes) else {
            return Err(TestCaseError::fail("descriptor construction failed"));
        };
        let grant = Grant {
            object: &content,
            file: &desc,
            publisher: "pub-w215",
            app: "app-w215",
            build_sha256: VALID_BUILD_SHA,
            policy: "pol-w215",
            active: &|| true,
            observe: &|_, _| {},
            limits: generous_limits(),
        };
        let mut guest = MockGuest::new(&content);
        let res = scalar::read(&mut guest, &grant, |_, _| Ok(Some(bytes.clone())));
        prop_assert!(res.is_ok());
        if let Ok(journal) = res {
            let drifted_policy = Grant { policy: &alt_policy, ..grant };
            prop_assert!(journal.replay(&mut MockGuest::new(&content), &drifted_policy).is_err());

            let inactive = Grant { active: &|| false, ..grant };
            prop_assert!(journal.replay(&mut MockGuest::new(&content), &inactive).is_err());
        }
    }
}
