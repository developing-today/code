//! Cross-module property tests for `id_sync::host` x `id_sync::envelope`
//! (run 20261226-110233, Refs #4406).
//!
//! Exercises the seam-9 `SessionHost`, `Availability<T>`, and `EnvelopeReceived`
//! contracts across:
//! - Predicate partition and `into_option()` bijection on `Availability<T>`
//! - Functor identity, composition, and `Busy` laziness laws on `Availability::map`
//! - Total partition and 4-state `Availability<Option<EnvelopeReceived>>` matrix
//! - Async `SessionHost` busy-contention isolation (busy returns must not mutate dedup state)
//! - Multi-sender idempotent `receive_envelope` deduplication with signed `Envelope` values
//! - `SessionHost::read_artifacts` busy-vs-available boundary across arbitrary cursors

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use ed25519_dalek::SigningKey;
use id_sync::artifact::{SignedArtifact, Stored};
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::host::{Availability, EnvelopeReceived, SessionHost};
use proptest::prelude::*;
use tokio::sync::Mutex;

fn hex_encode_32(bytes: &[u8; 32]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(64);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn signed_envelope(sender_seed: u8, audience: &str, at: u64) -> Envelope {
    let key = SigningKey::from_bytes(&[sender_seed; 32]);
    let from = hex_encode_32(&key.verifying_key().to_bytes());
    let to = "cd".repeat(32);
    Envelope::signed(
        &key,
        EnvelopeKind::FriendRequest,
        &from,
        &to,
        audience,
        None,
        at,
    )
    .unwrap()
}

#[derive(Clone, Debug)]
struct MockHost {
    busy: Arc<AtomicBool>,
    seen: Arc<Mutex<HashSet<String>>>,
}

impl MockHost {
    fn new(busy: bool) -> Self {
        Self {
            busy: Arc::new(AtomicBool::new(busy)),
            seen: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    fn set_busy(&self, busy: bool) {
        self.busy.store(busy, Ordering::SeqCst);
    }
}

impl SessionHost for MockHost {
    async fn receive_envelope(
        &self,
        envelope: Envelope,
    ) -> anyhow::Result<Availability<Option<EnvelopeReceived>>> {
        if self.busy.load(Ordering::SeqCst) {
            return Ok(Availability::Busy);
        }
        let mut seen = self.seen.lock().await;
        if seen.insert(envelope.signature) {
            Ok(Availability::Available(Some(EnvelopeReceived::Applied)))
        } else {
            Ok(Availability::Available(Some(EnvelopeReceived::Duplicate)))
        }
    }

    async fn receive_artifact(
        &self,
        _artifact: SignedArtifact,
    ) -> anyhow::Result<Availability<Option<Stored>>> {
        if self.busy.load(Ordering::SeqCst) {
            return Ok(Availability::Busy);
        }
        Ok(Availability::Available(None))
    }

    async fn read_artifacts(
        &self,
        _account: String,
        _after: u64,
    ) -> anyhow::Result<Availability<Vec<SignedArtifact>>> {
        if self.busy.load(Ordering::SeqCst) {
            return Ok(Availability::Busy);
        }
        Ok(Availability::Available(Vec::new()))
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_availability_predicate_partition_and_into_option_bijection(
        maybe_val in prop::option::of(any::<i64>()),
    ) {
        let avail = match maybe_val {
            Some(v) => Availability::Available(v),
            None => Availability::Busy,
        };
        let is_avail = avail.is_available();
        let is_busy = avail.is_busy();
        prop_assert_ne!(is_avail, is_busy);
        prop_assert_eq!(is_avail, maybe_val.is_some());
        prop_assert_eq!(is_busy, maybe_val.is_none());
        prop_assert_eq!(avail.into_option(), maybe_val);
    }

    #[test]
    fn prop_availability_functor_identity_and_composition_laws(
        maybe_val in prop::option::of(any::<i32>()),
        k1 in any::<i32>(),
        k2 in any::<i32>(),
    ) {
        let f = |x: i32| x.wrapping_add(k1);
        let g = |x: i32| x.wrapping_mul(k2).wrapping_add(1);

        let a_id = match maybe_val {
            Some(v) => Availability::Available(v),
            None => Availability::Busy,
        };
        prop_assert_eq!(a_id.map(|v| v).into_option(), maybe_val);

        let a_left = match maybe_val {
            Some(v) => Availability::Available(v),
            None => Availability::Busy,
        };
        let a_right = match maybe_val {
            Some(v) => Availability::Available(v),
            None => Availability::Busy,
        };
        prop_assert_eq!(
            a_left.map(f).map(g).into_option(),
            a_right.map(|v| g(f(v))).into_option()
        );

        let calls = AtomicUsize::new(0);
        let busy: Availability<i32> = Availability::Busy;
        let mapped = busy.map(|v| {
            calls.fetch_add(1, Ordering::SeqCst);
            f(v)
        });
        prop_assert!(mapped.is_busy());
        prop_assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn prop_envelope_received_partition_and_availability_matrix(
        state in 0_u8..4_u8,
    ) {
        let host_out: Availability<Option<EnvelopeReceived>> = match state {
            0 => Availability::Busy,
            1 => Availability::Available(None),
            2 => Availability::Available(Some(EnvelopeReceived::Applied)),
            _ => Availability::Available(Some(EnvelopeReceived::Duplicate)),
        };

        let is_applied = host_out
            .map(|opt| opt.map(EnvelopeReceived::is_applied))
            .into_option();

        match state {
            0 => prop_assert_eq!(is_applied, None),
            1 => prop_assert_eq!(is_applied, Some(None)),
            2 => {
                prop_assert_eq!(is_applied, Some(Some(true)));
                prop_assert!(EnvelopeReceived::Applied.is_applied());
                prop_assert!(!EnvelopeReceived::Applied.is_duplicate());
                prop_assert_eq!(EnvelopeReceived::Applied, EnvelopeReceived::Applied);
                prop_assert_ne!(EnvelopeReceived::Applied, EnvelopeReceived::Duplicate);
            }
            _ => {
                prop_assert_eq!(is_applied, Some(Some(false)));
                prop_assert!(EnvelopeReceived::Duplicate.is_duplicate());
                prop_assert!(!EnvelopeReceived::Duplicate.is_applied());
                prop_assert_eq!(EnvelopeReceived::Duplicate, EnvelopeReceived::Duplicate);
            }
        }
    }

    #[test]
    fn prop_session_host_busy_gate_preserves_dedup_state(
        sender_seed in 1_u8..=250_u8,
        at in 1_u64..1_000_000_u64,
        busy_attempts in 1_usize..=4_usize,
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let env = signed_envelope(sender_seed, "lobby", at);
        let host = MockHost::new(true);

        rt.block_on(async {
            for _ in 0..busy_attempts {
                let res = host.receive_envelope(env.clone()).await.unwrap();
                assert!(res.is_busy());
            }
            assert!(host.seen.lock().await.is_empty());

            host.set_busy(false);
            let first = host.receive_envelope(env.clone()).await.unwrap();
            assert_eq!(first.into_option(), Some(Some(EnvelopeReceived::Applied)));

            let second = host.receive_envelope(env).await.unwrap();
            assert_eq!(second.into_option(), Some(Some(EnvelopeReceived::Duplicate)));
        });
    }

    #[test]
    fn prop_session_host_receive_envelope_idempotent_dedup_across_senders(
        deliveries in prop::collection::vec((1_u8..=6_u8, 1_u64..=5_u64), 1..24),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let host = MockHost::new(false);
        let mut envelopes = HashMap::new();
        let mut expected_seen = HashSet::new();

        rt.block_on(async {
            for (seed, at) in deliveries {
                let env = envelopes
                    .entry((seed, at))
                    .or_insert_with(|| signed_envelope(seed, "world-a", at))
                    .clone();
                let res = host.receive_envelope(env).await.unwrap();
                let verdict = res.into_option().flatten().unwrap();
                if expected_seen.insert((seed, at)) {
                    assert_eq!(verdict, EnvelopeReceived::Applied);
                } else {
                    assert_eq!(verdict, EnvelopeReceived::Duplicate);
                }
            }
            assert_eq!(host.seen.lock().await.len(), expected_seen.len());
        });
    }

    #[test]
    fn prop_session_host_read_artifacts_busy_vs_available_boundary(
        account in "[a-z0-9]{1,32}",
        after in any::<u64>(),
        busy in any::<bool>(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let host = MockHost::new(busy);

        let res = rt
            .block_on(host.read_artifacts(account, after))
            .unwrap();
        prop_assert_eq!(res.is_busy(), busy);
        prop_assert_eq!(res.is_available(), !busy);
        if busy {
            prop_assert!(res.into_option().is_none());
        } else {
            prop_assert_eq!(res.into_option().map(|v| v.len()), Some(0));
        }
    }
}
