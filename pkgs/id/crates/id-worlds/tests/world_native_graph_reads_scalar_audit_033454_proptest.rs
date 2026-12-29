//! Property-based audit tests for `id_worlds::world_native::graph_reads::scalar`.
//!
//! Producer run: `20261228-033454` (`Gemini`, generic runtime name only).
//! Verifies `scalar::read` and `Journal::replay` over UTF-8 and binary payloads,
//! negative replayable results (`bad_content`, `not_found`, `unavailable`,
//! `result_too_large`), bandwidth accounting, and revoked-grant refusal.

use std::io;

use anyhow::Result;
use id_core::portable_graph::{cid, file, validate};
use id_worlds::world::{WorldEvent, WorldEventKind, WorldProgram};
use id_worlds::world_native::graph_reads::{Grant, Limits, scalar};
use proptest::prelude::*;
use serde_json::{Value, json};

const BUILD_SHA: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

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

struct ScalarGuest {
    object: String,
    events: Vec<String>,
}

impl ScalarGuest {
    fn new(object: &str) -> Self {
        Self {
            object: object.to_owned(),
            events: Vec::new(),
        }
    }
}

impl WorldProgram for ScalarGuest {
    fn wants(&mut self) -> Result<Option<String>> {
        let req = json!({
            "requests": [{
                "id": "r0",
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

proptest! {
    /// `scalar::read` delivers valid UTF-8 and binary payloads under both
    /// descriptor ID and content CID, records exact `bandwidth`, and replays
    /// bit-identically via `Journal::replay`.
    #[test]
    fn prop_scalar_read_and_replay_roundtrip(
        bytes in proptest::collection::vec(any::<u8>(), 0..512),
        use_content_cid in any::<bool>(),
    ) {
        let content = cid(&bytes);
        let Ok(description) = file(&content, bytes.len() as u64, "bin", &[], "bytes") else {
            return Err(TestCaseError::fail("file descriptor creation failed"));
        };
        let Ok(descriptor_id) = validate(&description) else {
            return Err(TestCaseError::fail("file descriptor validation failed"));
        };
        let target = if use_content_cid {
            content.as_str()
        } else {
            descriptor_id.as_str()
        };

        let grant = Grant {
            object: target,
            file: &description,
            publisher: "host",
            app: "viewer",
            build_sha256: BUILD_SHA,
            policy: "viewer-policy",
            active: &|| true,
            observe: &|_, _| {},
            limits: default_limits(),
        };

        let mut guest = ScalarGuest::new(target);
        let Ok(journal) = scalar::read(&mut guest, &grant, |_id, _limit| Ok(Some(bytes.clone()))) else {
            return Err(TestCaseError::fail("scalar::read failed on valid payload"));
        };
        prop_assert_eq!(journal.bandwidth, bytes.len());
        prop_assert_eq!(guest.events.len(), 1);

        let Ok(parsed) = serde_json::from_str::<Value>(&guest.events[0]) else {
            return Err(TestCaseError::fail("delivered event is not valid JSON"));
        };
        prop_assert_eq!(parsed["ok"].as_bool(), Some(true));
        prop_assert_eq!(parsed["value"]["ref"].as_str(), Some(content.as_str()));
        prop_assert_eq!(parsed["value"]["size"].as_u64(), Some(bytes.len() as u64));

        let Ok(ref_a) = journal.reference() else {
            return Err(TestCaseError::fail("Journal::reference failed"));
        };
        let Ok(ref_b) = journal.reference() else {
            return Err(TestCaseError::fail("second Journal::reference failed"));
        };
        prop_assert_eq!(ref_a, ref_b);

        let mut replay_guest = ScalarGuest::new(target);
        prop_assert!(journal.replay(&mut replay_guest, &grant).is_ok());
        prop_assert_eq!(&replay_guest.events, &guest.events);
    }

    /// Mismatched bytes (`bad_content`), missing objects (`not_found`), and
    /// transport I/O errors (`unavailable`) all produce replayable negative
    /// results without aborting the session.
    #[test]
    fn prop_scalar_read_negative_results_are_replayable(
        bytes in proptest::collection::vec(any::<u8>(), 1..128),
        mode in 0u8..3u8,
    ) {
        let content = cid(&bytes);
        let Ok(description) = file(&content, bytes.len() as u64, "bin", &[], "bytes") else {
            return Err(TestCaseError::fail("file descriptor creation failed"));
        };
        let Ok(descriptor_id) = validate(&description) else {
            return Err(TestCaseError::fail("file descriptor validation failed"));
        };
        let grant = Grant {
            object: &descriptor_id,
            file: &description,
            publisher: "host",
            app: "viewer",
            build_sha256: BUILD_SHA,
            policy: "viewer-policy",
            active: &|| true,
            observe: &|_, _| {},
            limits: default_limits(),
        };

        let mut guest = ScalarGuest::new(&descriptor_id);
        let (expected_code, expected_bw, journal) = match mode {
            0 => {
                let mut tampered = bytes.clone();
                tampered[0] ^= 0xff;
                let Ok(j) = scalar::read(&mut guest, &grant, |_, _| Ok(Some(tampered))) else {
                    return Err(TestCaseError::fail("bad_content read aborted unexpectedly"));
                };
                ("bad_content", bytes.len(), j)
            }
            1 => {
                let Ok(j) = scalar::read(&mut guest, &grant, |_, _| Ok(None)) else {
                    return Err(TestCaseError::fail("not_found read aborted unexpectedly"));
                };
                ("not_found", 0, j)
            }
            _ => {
                let Ok(j) = scalar::read(&mut guest, &grant, |_, _| {
                    Err(io::Error::new(io::ErrorKind::ConnectionReset, "down"))
                }) else {
                    return Err(TestCaseError::fail("unavailable read aborted unexpectedly"));
                };
                ("unavailable", bytes.len(), j)
            }
        };

        prop_assert_eq!(journal.bandwidth, expected_bw);
        prop_assert_eq!(guest.events.len(), 1);
        let Ok(parsed) = serde_json::from_str::<Value>(&guest.events[0]) else {
            return Err(TestCaseError::fail("negative event is not valid JSON"));
        };
        prop_assert_eq!(parsed["ok"].as_bool(), Some(false));
        prop_assert_eq!(parsed["value"]["error"].as_str(), Some(expected_code));

        let mut replay_guest = ScalarGuest::new(&descriptor_id);
        prop_assert!(journal.replay(&mut replay_guest, &grant).is_ok());
        prop_assert_eq!(&replay_guest.events, &guest.events);
    }

    /// Exceeding `limits.object` produces a replayable `result_too_large` error
    /// with zero bandwidth charged, and an inactive grant fails closed with `Err`.
    #[test]
    fn prop_scalar_read_enforces_object_limit_and_active_grant(
        bytes in proptest::collection::vec(any::<u8>(), 2..64),
    ) {
        let content = cid(&bytes);
        let Ok(description) = file(&content, bytes.len() as u64, "bin", &[], "bytes") else {
            return Err(TestCaseError::fail("file descriptor creation failed"));
        };
        let Ok(descriptor_id) = validate(&description) else {
            return Err(TestCaseError::fail("file descriptor validation failed"));
        };

        let tight_limits = Limits {
            object: (bytes.len() - 1) as u64,
            ..default_limits()
        };
        let tight_grant = Grant {
            object: &descriptor_id,
            file: &description,
            publisher: "host",
            app: "viewer",
            build_sha256: BUILD_SHA,
            policy: "viewer-policy",
            active: &|| true,
            observe: &|_, _| {},
            limits: tight_limits,
        };
        let mut guest = ScalarGuest::new(&descriptor_id);
        let Ok(journal) = scalar::read(&mut guest, &tight_grant, |_, _| {
            Err(io::Error::other("fetch must not be called when over object limit"))
        }) else {
            return Err(TestCaseError::fail("result_too_large read failed unexpectedly"));
        };
        prop_assert_eq!(journal.bandwidth, 0);
        let Ok(parsed) = serde_json::from_str::<Value>(&guest.events[0]) else {
            return Err(TestCaseError::fail("event JSON parse failed"));
        };
        prop_assert_eq!(parsed["ok"].as_bool(), Some(false));
        prop_assert_eq!(parsed["value"]["error"].as_str(), Some("result_too_large"));

        let inactive_grant = Grant {
            object: &descriptor_id,
            file: &description,
            publisher: "host",
            app: "viewer",
            build_sha256: BUILD_SHA,
            policy: "viewer-policy",
            active: &|| false,
            observe: &|_, _| {},
            limits: default_limits(),
        };
        let mut inactive_guest = ScalarGuest::new(&descriptor_id);
        prop_assert!(
            scalar::read(&mut inactive_guest, &inactive_grant, |_, _| Ok(Some(bytes.clone()))).is_err()
        );
    }
}
