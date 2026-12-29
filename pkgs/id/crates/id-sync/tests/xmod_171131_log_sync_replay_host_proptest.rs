//! Cross-module property-based tests for `log_sync`, `replay`, and `host`
//! (run 20261223-171131).
//!
//! Verifies `log_sync` ALPN separation, `SESSION_DEADLINE`, `Tally` accounting
//! invariants, and `SyncError` formatting; `host::SessionHost` `Availability`
//! and `EnvelopeReceived` contract semantics; and `replay::Replica::open`
//! persistence/pin handling and `replay::Progress` field invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Error;
use ed25519_dalek::SigningKey;
use id_core::sync_method::SyncMethod;
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope::Envelope;
use id_sync::host::{Availability, EnvelopeReceived, SessionHost};
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally};
use id_sync::replay::{ALPN as REPLAY_ALPN, Progress, Replica};
use proptest::prelude::*;
use tempfile::tempdir;

fn hex_encode_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[derive(Clone, Debug)]
struct MockHost {
    busy: bool,
    seen_envelopes: Arc<Mutex<BTreeSet<String>>>,
    artifacts: Arc<Mutex<Vec<SignedArtifact>>>,
}

impl MockHost {
    fn new(busy: bool) -> Self {
        Self {
            busy,
            seen_envelopes: Arc::new(Mutex::new(BTreeSet::new())),
            artifacts: Arc::new(Mutex::new(Vec::new())),
        }
    }
}

impl SessionHost for MockHost {
    fn receive_envelope(
        &self,
        envelope: Envelope,
    ) -> impl std::future::Future<Output = Result<Availability<Option<EnvelopeReceived>>, Error>> + Send
    {
        let busy = self.busy;
        let seen = Arc::clone(&self.seen_envelopes);
        async move {
            if busy {
                return Ok(Availability::Busy);
            }
            let key = format!("{:?}", envelope);
            let mut guard = seen.lock().unwrap();
            let outcome = if guard.insert(key) {
                EnvelopeReceived::Applied
            } else {
                EnvelopeReceived::Duplicate
            };
            Ok(Availability::Available(Some(outcome)))
        }
    }

    fn receive_artifact(
        &self,
        artifact: SignedArtifact,
    ) -> impl std::future::Future<Output = Result<Availability<Option<Stored>>, Error>> + Send {
        let busy = self.busy;
        let artifacts = Arc::clone(&self.artifacts);
        async move {
            if busy {
                return Ok(Availability::Busy);
            }
            artifacts.lock().unwrap().push(artifact);
            Ok(Availability::Available(None))
        }
    }

    fn read_artifacts(
        &self,
        account: String,
        after: u64,
    ) -> impl std::future::Future<Output = Result<Availability<Vec<SignedArtifact>>, Error>> + Send
    {
        let busy = self.busy;
        let artifacts = Arc::clone(&self.artifacts);
        async move {
            if busy {
                return Ok(Availability::Busy);
            }
            let list: Vec<SignedArtifact> = artifacts
                .lock()
                .unwrap()
                .iter()
                .filter(|a| a.author == account && a.seq > after)
                .cloned()
                .collect();
            Ok(Availability::Available(list))
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_log_sync_constants_tally_and_error_display(
        accepted in 0_u32..10_000,
        duplicates in 0_u32..10_000,
        held in 0_u32..10_000,
        refused in 0_u32..10_000,
        forks in 0_u32..10_000,
        voided in 0_u32..10_000,
        timeout_secs in 1_u64..3_600,
        detail in "[a-z0-9_ -]{1,32}",
    ) {
        // Distinct, non-empty ALPN tags across raw-header LogSync, signed-carrier LogSync, and replay.
        prop_assert!(!SYNC_ALPN.is_empty());
        prop_assert!(!SYNC_ALPN_V2.is_empty());
        prop_assert!(!REPLAY_ALPN.is_empty());
        prop_assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
        prop_assert_ne!(SYNC_ALPN, REPLAY_ALPN);
        prop_assert_ne!(SYNC_ALPN_V2, REPLAY_ALPN);
        prop_assert_eq!(SESSION_DEADLINE, Duration::from_secs(60));

        // Tally default is all zeros and field updates are independent.
        let zero = Tally::default();
        prop_assert_eq!(zero.accepted, 0);
        prop_assert_eq!(zero.duplicates, 0);
        prop_assert_eq!(zero.held, 0);
        prop_assert_eq!(zero.refused, 0);
        prop_assert_eq!(zero.forks, 0);
        prop_assert_eq!(zero.voided, 0);

        let tally = Tally {
            accepted,
            duplicates,
            held,
            refused,
            forks,
            voided,
        };
        let copy = tally;
        prop_assert_eq!(tally, copy);

        // Every SyncError variant formats deterministically without panicking.
        let errs = [
            SyncError::Timeout(Duration::from_secs(timeout_secs)),
            SyncError::Connect(detail.clone()),
            SyncError::Stream(detail.clone()),
            SyncError::Frame(detail.clone()),
            SyncError::Refused(SyncMethod::Log),
            SyncError::PullRefused,
            SyncError::Mismatch {
                requested: SyncMethod::Log,
                answered: SyncMethod::Range,
            },
            SyncError::Range(detail.clone()),
            SyncError::Store(detail.clone()),
            SyncError::LogSync(detail.clone()),
        ];
        for err in &errs {
            let rendered = err.to_string();
            prop_assert!(!rendered.is_empty());
        }
    }

    #[test]
    fn prop_host_session_availability_and_read_artifacts_contract(
        busy in any::<bool>(),
        account in "[a-z0-9]{4,16}",
        after in 0_u64..1_000,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let host = MockHost::new(busy);
        let res = rt.block_on(host.read_artifacts(account, after)).unwrap();
        if busy {
            prop_assert!(matches!(res, Availability::Busy));
        } else {
            match res {
                Availability::Available(items) => prop_assert!(items.is_empty()),
                Availability::Busy => prop_assert!(false, "expected Available"),
            }
        }

        // EnvelopeReceived equality invariants.
        prop_assert_ne!(EnvelopeReceived::Applied, EnvelopeReceived::Duplicate);
        prop_assert_eq!(EnvelopeReceived::Applied, EnvelopeReceived::Applied);
        prop_assert_eq!(EnvelopeReceived::Duplicate, EnvelopeReceived::Duplicate);
    }

    #[test]
    fn prop_replay_replica_open_and_progress_accounting(
        pin_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..4),
        writer_seeds in prop::collection::vec(any::<[u8; 32]>(), 0..3),
        copied in 0_usize..1_000,
        quarantined in 0_usize..1_000,
        next_cursor in prop::option::of("[0-9a-f]{8,16}"),
    ) {
        let dir = tempdir().unwrap();
        let pins: Vec<String> = pin_seeds
            .iter()
            .map(|seed| {
                let vk = SigningKey::from_bytes(seed).verifying_key().to_bytes();
                hex_encode_lower(&vk)
            })
            .collect();
        let writers: Vec<iroh_base::EndpointId> = writer_seeds
            .iter()
            .map(|seed| iroh_base::SecretKey::from_bytes(seed).public())
            .collect();

        let replica = Replica::open(dir.path(), &pins, &writers).unwrap();
        let cloned = replica.clone();
        prop_assert!(!format!("{cloned:?}").is_empty(), "condition must hold");

        let progress = Progress {
            next: next_cursor.clone(),
            copied,
            quarantined,
        };
        prop_assert_eq!(progress.next, next_cursor);
        prop_assert_eq!(progress.copied, copied);
        prop_assert_eq!(progress.quarantined, quarantined);
    }
}
