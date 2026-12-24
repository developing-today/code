//! Property-based tests for `id_sync::host` seam types (#4406, #20785).
//!
//! Verifies:
//! - `EnvelopeReceived` value semantics (`Copy`, `Eq`, `Debug`) and
//!   distinctness of `Applied` vs `Duplicate`.
//! - `Availability<T>` discrimination (`Available(T)` vs `Busy`) and `Debug`
//!   formatting across arbitrary payload types and boundary values.
//! - `SessionHost` trait contract for `read_artifacts` across `Available`,
//!   `Busy`, and error outcomes with arbitrary `(account, after)` boundaries
//!   including `0` and `u64::MAX`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use anyhow::Error;
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope::Envelope;
use id_sync::host::{Availability, EnvelopeReceived, SessionHost};
use proptest::prelude::*;

fn arb_envelope_received() -> impl Strategy<Value = EnvelopeReceived> {
    prop_oneof![
        Just(EnvelopeReceived::Applied),
        Just(EnvelopeReceived::Duplicate),
    ]
}

#[derive(Clone, Copy, Debug)]
enum MockMode {
    AvailableEmpty,
    Busy,
    Fail,
}

fn arb_mock_mode() -> impl Strategy<Value = MockMode> {
    prop_oneof![
        Just(MockMode::AvailableEmpty),
        Just(MockMode::Busy),
        Just(MockMode::Fail),
    ]
}

#[derive(Clone, Debug)]
struct RecordingHost {
    mode: MockMode,
    reads: Arc<Mutex<Vec<(String, u64)>>>,
}

impl RecordingHost {
    fn new(mode: MockMode) -> Self {
        Self {
            mode,
            reads: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl SessionHost for RecordingHost {
    async fn receive_envelope(
        &self,
        _envelope: Envelope,
    ) -> Result<Availability<Option<EnvelopeReceived>>, Error> {
        match self.mode {
            MockMode::AvailableEmpty => Ok(Availability::Available(None)),
            MockMode::Busy => Ok(Availability::Busy),
            MockMode::Fail => Err(anyhow::anyhow!("host refused envelope")),
        }
    }

    async fn receive_artifact(
        &self,
        _artifact: SignedArtifact,
    ) -> Result<Availability<Option<Stored>>, Error> {
        match self.mode {
            MockMode::AvailableEmpty => Ok(Availability::Available(None)),
            MockMode::Busy => Ok(Availability::Busy),
            MockMode::Fail => Err(anyhow::anyhow!("host refused artifact")),
        }
    }

    async fn read_artifacts(
        &self,
        account: String,
        after: u64,
    ) -> Result<Availability<Vec<SignedArtifact>>, Error> {
        self.reads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((account, after));
        match self.mode {
            MockMode::AvailableEmpty => Ok(Availability::Available(Vec::new())),
            MockMode::Busy => Ok(Availability::Busy),
            MockMode::Fail => Err(anyhow::anyhow!("host read failed")),
        }
    }
}

proptest! {
    /// `EnvelopeReceived` preserves `Copy`/`Eq` reflexivity, symmetry, and
    /// non-empty `Debug` output.
    #[test]
    fn envelope_received_value_invariants(
        a in arb_envelope_received(),
        b in arb_envelope_received(),
    ) {
        let a_copy = a;
        prop_assert_eq!(a, a_copy);
        prop_assert_eq!(a == b, b == a);
        prop_assert_eq!(
            a == b,
            matches!(
                (a, b),
                (EnvelopeReceived::Applied, EnvelopeReceived::Applied)
                    | (EnvelopeReceived::Duplicate, EnvelopeReceived::Duplicate)
            )
        );
        prop_assert!(!format!("{a:?}").is_empty(), "condition must hold");
    }

    /// `Availability<T>` cleanly distinguishes `Available(v)` from `Busy` and
    /// formats via `Debug` without panicking for any payload.
    #[test]
    fn availability_variant_and_debug_invariants(
        payload in prop::option::of(arb_envelope_received()),
        is_busy in any::<bool>(),
    ) {
        let avail: Availability<Option<EnvelopeReceived>> = if is_busy {
            Availability::Busy
        } else {
            Availability::Available(payload)
        };
        let dbg = format!("{avail:?}");
        if is_busy {
            prop_assert!(matches!(avail, Availability::Busy));
            prop_assert!(dbg.contains("Busy"));
        } else {
            match avail {
                Availability::Available(inner) => prop_assert_eq!(inner, payload),
                Availability::Busy => prop_assert!(false, "expected Available"),
            }
            prop_assert!(dbg.contains("Available"));
        }
    }

    /// `SessionHost::read_artifacts` records exact `(account, after)` queries
    /// across boundary values (`0`, `u64::MAX`) and preserves `Available` /
    /// `Busy` / `Err` outcomes across cloned handles.
    #[test]
    fn session_host_read_artifacts_contract(
        mode in arb_mock_mode(),
        queries in prop::collection::vec(
            (
                "[a-z0-9_-]{0,24}",
                prop_oneof![Just(0_u64), 1_u64..=1024, Just(u64::MAX)],
            ),
            0..16,
        ),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let host = RecordingHost::new(mode);
        let cloned = host.clone();

        for (account, after) in &queries {
            let res = rt.block_on(cloned.read_artifacts(account.clone(), *after));
            match mode {
                MockMode::AvailableEmpty => {
                    let avail = res.unwrap();
                    match avail {
                        Availability::Available(items) => prop_assert!(items.is_empty()),
                        Availability::Busy => prop_assert!(false, "expected Available"),
                    }
                }
                MockMode::Busy => {
                    let avail = res.unwrap();
                    prop_assert!(matches!(avail, Availability::Busy));
                }
                MockMode::Fail => {
                    prop_assert!(res.is_err());
                }
            }
        }

        let recorded = host
            .reads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        prop_assert_eq!(recorded, queries);
    }
}
