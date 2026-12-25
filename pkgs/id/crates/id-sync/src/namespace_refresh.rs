//! Herd-proof namespace refresh (#22006, IDEA-0629).
//!
//! When an upstream namespace registry restarts or a popular name
//! expires everywhere at once, every hub re-resolves at the same moment.
//! This module holds the pure pieces that keep that from becoming a herd,
//! beside the bounded negative cache in [`crate::negative_cache`]:
//!
//! - **Jittered refresh.** [`refresh_at`] spreads a lease's refresh time
//!   over ±20% around three quarters of its lifetime, chosen
//!   deterministically from the requester and the name. The result always
//!   falls strictly before expiry, so a binding never lapses while its
//!   refresh is pending.
//! - **Singleflight.** [`Singleflight`] lets the first request for a key
//!   fetch and makes later requests for that key wait for the same
//!   result. One upstream fetch serves every waiter, and a failed fetch
//!   releases them all at once.
//! - **Offline fallback with a staleness badge.** [`offline_answer`] serves
//!   the last verified binding when upstream is down. It labels the answer
//!   with its age, and with [`Staleness::Stale`] once that age passes the
//!   binding's lease, so callers never present a stale binding as fresh.
//!
//! - **Signed snapshots.** [`SignedSnapshot`] is a curated namespace
//!   snapshot as one immutable blob: canonical CBOR of the registry, a
//!   generation and the sorted bindings, named by its BLAKE3 digest and
//!   signed by the registry key. Any CDN, bucket or iroh-blobs peer can
//!   serve it, because [`SnapshotHolder::admit`] checks the digest, the
//!   signature and that the generation moves forward before it replaces
//!   what a hub holds.
//!
//! Times are caller-supplied milliseconds; nothing here reads a clock.

use std::collections::BTreeMap;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_core::canonical_cbor::{Value, decode_canonical, encode_canonical};

const JITTER_CONTEXT: &str = "id-sync/namespace-refresh/jitter/v1";

/// The share of a lease's lifetime at which refresh is centred, in
/// thousandths.
pub const REFRESH_CENTRE_PER_MILLE: u64 = 750;
/// How far refresh may move from its centre either way, in thousandths
/// of the centre.
pub const JITTER_PER_MILLE: u64 = 200;

/// When to refresh a lease granted at `granted_at` for `ttl_ms`.
///
/// The time is `granted_at + ttl * 0.75 * (1 ± 0.2)`, with the offset
/// taken from a keyed hash of `requester` and `name`, so one requester
/// refreshes one name at the same point every time while different
/// requesters spread out. It is always strictly before
/// `granted_at + ttl_ms` for a lease of at least 2 ms, and never before
/// `granted_at`.
#[must_use]
pub fn refresh_at(granted_at: u64, ttl_ms: u64, requester: &[u8; 32], name: &[u8]) -> u64 {
    let centre = u128::from(ttl_ms) * u128::from(REFRESH_CENTRE_PER_MILLE) / 1000;
    let spread = centre * u128::from(JITTER_PER_MILLE) / 1000;
    let mut hasher = blake3::Hasher::new_derive_key(JITTER_CONTEXT);
    hasher.update(requester);
    hasher.update(&(name.len() as u64).to_be_bytes());
    hasher.update(name);
    let digest = hasher.finalize();
    let mut word = [0u8; 8];
    word.copy_from_slice(&digest.as_bytes()[..8]);
    let draw = u128::from(u64::from_be_bytes(word));
    // An offset in [0, 2 * spread], shifted to [-spread, +spread].
    let offset = if spread == 0 {
        0
    } else {
        draw % (2 * spread + 1)
    };
    let delay = (centre + offset).saturating_sub(spread);
    let latest = u128::from(ttl_ms.saturating_sub(1));
    let delay = u64::try_from(delay.min(latest)).unwrap_or(u64::MAX);
    granted_at.saturating_add(delay)
}

/// What a request for a key should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flight {
    /// Fetch: this request leads the flight.
    Lead,
    /// Wait for the leader's result, under this waiter id.
    Wait(u64),
}

/// One flight per key: the leader fetches, everyone else waits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Singleflight<K: Ord> {
    flights: BTreeMap<K, Vec<u64>>,
    next_waiter: u64,
}

impl<K: Ord + Clone> Singleflight<K> {
    /// No flights.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            flights: BTreeMap::new(),
            next_waiter: 0,
        }
    }

    /// Joins or starts the flight for `key`.
    pub fn join(&mut self, key: &K) -> Flight {
        if let Some(waiters) = self.flights.get_mut(key) {
            let waiter = self.next_waiter;
            self.next_waiter += 1;
            waiters.push(waiter);
            Flight::Wait(waiter)
        } else {
            self.flights.insert(key.clone(), Vec::new());
            Flight::Lead
        }
    }

    /// Ends the flight for `key`, success or failure alike, and returns
    /// the waiters to hand the leader's result to, in arrival order.
    pub fn land(&mut self, key: &K) -> Vec<u64> {
        self.flights.remove(key).unwrap_or_default()
    }

    /// Whether a flight for `key` is under way.
    #[must_use]
    pub fn in_flight(&self, key: &K) -> bool {
        self.flights.contains_key(key)
    }

    /// How many flights are under way.
    #[must_use]
    pub fn len(&self) -> usize {
        self.flights.len()
    }

    /// Whether no flight is under way.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.flights.is_empty()
    }
}

/// How current an offline answer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Staleness {
    /// Within the binding's last lease.
    WithinLease {
        /// Milliseconds since the binding was last verified.
        age_ms: u64,
    },
    /// Past the binding's last lease: serve it only badged as stale.
    Stale {
        /// Milliseconds since the binding was last verified.
        age_ms: u64,
    },
}

/// A binding served without upstream, with its badge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfflineAnswer<V> {
    /// The last verified binding.
    pub value: V,
    /// How current it is.
    pub staleness: Staleness,
}

/// The last verified binding for a name, as a local petname store keeps
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified<V> {
    /// The binding.
    pub value: V,
    /// When it was last verified against upstream.
    pub verified_at: u64,
    /// The lease it was verified under.
    pub ttl_ms: u64,
}

/// The answer to serve while upstream is down, or `None` when nothing
/// was ever verified for the name.
#[must_use]
pub fn offline_answer<V: Clone>(last: Option<&Verified<V>>, now: u64) -> Option<OfflineAnswer<V>> {
    let last = last?;
    let age_ms = now.saturating_sub(last.verified_at);
    let staleness = if age_ms < last.ttl_ms {
        Staleness::WithinLease { age_ms }
    } else {
        Staleness::Stale { age_ms }
    };
    Some(OfflineAnswer {
        value: last.value.clone(),
        staleness,
    })
}

/// Largest snapshot blob a hub admits, in bytes.
pub const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;
/// Snapshot encoding version.
pub const SNAPSHOT_VERSION: u64 = 1;
const SNAPSHOT_SIGNING_CONTEXT: &[u8] = b"id-sync/namespace-snapshot/v1\0";

/// One curated namespace snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamespaceSnapshot {
    /// The registry it belongs to.
    pub registry: String,
    /// Strictly increasing per registry.
    pub generation: u64,
    /// Name to binding bytes.
    pub bindings: BTreeMap<String, Vec<u8>>,
}

/// Why a snapshot was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotError {
    /// The blob is larger than [`MAX_SNAPSHOT_BYTES`].
    TooLarge,
    /// The blob's digest is not the name it was fetched by.
    DigestMismatch,
    /// The signature does not verify under the registry key.
    BadSignature,
    /// The blob is not a canonical snapshot encoding.
    Malformed,
    /// The snapshot is for another registry.
    WrongRegistry,
    /// The generation is not newer than the one held.
    NotNewer,
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "snapshot too large",
            Self::DigestMismatch => "snapshot digest does not match its name",
            Self::BadSignature => "snapshot signature does not verify",
            Self::Malformed => "snapshot is not canonical",
            Self::WrongRegistry => "snapshot belongs to another registry",
            Self::NotNewer => "snapshot generation is not newer",
        })
    }
}

impl std::error::Error for SnapshotError {}

/// A snapshot as published: the blob, its digest name and the signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedSnapshot {
    /// Canonical CBOR of the snapshot.
    pub blob: Vec<u8>,
    /// BLAKE3 of `blob`: the name it is served under.
    pub digest: [u8; 32],
    /// Ed25519 over the signing context and `digest`.
    pub signature: [u8; 64],
}

fn snapshot_message(digest: &[u8; 32]) -> Vec<u8> {
    let mut message = SNAPSHOT_SIGNING_CONTEXT.to_vec();
    message.extend_from_slice(digest);
    message
}

impl NamespaceSnapshot {
    fn to_value(&self) -> Value {
        Value::Array(vec![
            Value::UInt(SNAPSHOT_VERSION),
            Value::Text(self.registry.clone()),
            Value::UInt(self.generation),
            Value::Array(
                self.bindings
                    .iter()
                    .map(|(name, binding)| {
                        Value::Array(vec![
                            Value::Text(name.clone()),
                            Value::Bytes(binding.clone()),
                        ])
                    })
                    .collect(),
            ),
        ])
    }

    fn from_value(value: Value) -> Option<Self> {
        let Value::Array(items) = value else {
            return None;
        };
        let [
            Value::UInt(SNAPSHOT_VERSION),
            Value::Text(registry),
            Value::UInt(generation),
            Value::Array(entries),
        ] = items.as_slice()
        else {
            return None;
        };
        let mut bindings = BTreeMap::new();
        let mut previous: Option<&String> = None;
        for entry in entries {
            let Value::Array(pair) = entry else {
                return None;
            };
            let [Value::Text(name), Value::Bytes(binding)] = pair.as_slice() else {
                return None;
            };
            if previous.is_some_and(|last| name <= last) {
                return None;
            }
            previous = Some(name);
            bindings.insert(name.clone(), binding.clone());
        }
        Some(Self {
            registry: registry.clone(),
            generation: *generation,
            bindings,
        })
    }

    /// Encodes, names and signs the snapshot with the registry key.
    ///
    /// # Errors
    ///
    /// [`SnapshotError::Malformed`] if the encoder refuses it, or
    /// [`SnapshotError::TooLarge`] past [`MAX_SNAPSHOT_BYTES`].
    pub fn sign(&self, key: &SigningKey) -> Result<SignedSnapshot, SnapshotError> {
        let blob = encode_canonical(&self.to_value()).map_err(|_error| SnapshotError::Malformed)?;
        if blob.len() > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotError::TooLarge);
        }
        let digest = *blake3::hash(&blob).as_bytes();
        let signature = key.sign(&snapshot_message(&digest)).to_bytes();
        Ok(SignedSnapshot {
            blob,
            digest,
            signature,
        })
    }
}

/// The snapshot a hub serves for one registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotHolder {
    registry: String,
    key: VerifyingKey,
    held: Option<NamespaceSnapshot>,
}

impl SnapshotHolder {
    /// A holder for `registry`, trusting snapshots signed by `key`.
    #[must_use]
    pub const fn new(registry: String, key: VerifyingKey) -> Self {
        Self {
            registry,
            key,
            held: None,
        }
    }

    /// The snapshot held, if any.
    #[must_use]
    pub const fn held(&self) -> Option<&NamespaceSnapshot> {
        self.held.as_ref()
    }

    /// Admits a snapshot fetched under the name `expected_digest` from
    /// any mirror. Nothing changes on refusal.
    ///
    /// # Errors
    ///
    /// [`SnapshotError`] naming the first check that failed.
    pub fn admit(
        &mut self,
        expected_digest: &[u8; 32],
        signed: &SignedSnapshot,
    ) -> Result<&NamespaceSnapshot, SnapshotError> {
        if signed.blob.len() > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotError::TooLarge);
        }
        let digest = *blake3::hash(&signed.blob).as_bytes();
        if digest != *expected_digest || digest != signed.digest {
            return Err(SnapshotError::DigestMismatch);
        }
        let signature = Signature::from_bytes(&signed.signature);
        self.key
            .verify_strict(&snapshot_message(&digest), &signature)
            .map_err(|_error| SnapshotError::BadSignature)?;
        let value = decode_canonical(&signed.blob).map_err(|_error| SnapshotError::Malformed)?;
        let snapshot = NamespaceSnapshot::from_value(value).ok_or(SnapshotError::Malformed)?;
        if snapshot.registry != self.registry {
            return Err(SnapshotError::WrongRegistry);
        }
        if self
            .held
            .as_ref()
            .is_some_and(|held| snapshot.generation <= held.generation)
        {
            return Err(SnapshotError::NotNewer);
        }
        Ok(self.held.insert(snapshot))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn refresh_is_deterministic_and_spread() {
        let requester = [7; 32];
        let first = refresh_at(1_000, 60_000, &requester, b"atlas");
        assert_eq!(first, refresh_at(1_000, 60_000, &requester, b"atlas"));
        let times: std::collections::BTreeSet<u64> = (0u8..64)
            .map(|n| refresh_at(0, 60_000, &[n; 32], b"atlas"))
            .collect();
        assert!(times.len() > 32, "requesters should spread out");
        assert!(times.iter().all(|&t| (36_000..=54_000).contains(&t)));
    }

    #[test]
    fn singleflight_leads_once_and_releases_all_waiters() {
        let mut flights = Singleflight::new();
        assert_eq!(flights.join(&"atlas"), Flight::Lead);
        assert_eq!(flights.join(&"atlas"), Flight::Wait(0));
        assert_eq!(flights.join(&"atlas"), Flight::Wait(1));
        assert_eq!(flights.join(&"other"), Flight::Lead);
        assert_eq!(flights.len(), 2);
        assert_eq!(flights.land(&"atlas"), vec![0, 1]);
        assert!(!flights.in_flight(&"atlas"));
        assert_eq!(flights.join(&"atlas"), Flight::Lead);
        assert_eq!(flights.land(&"missing"), Vec::<u64>::new());
    }

    #[test]
    fn offline_answers_are_badged() {
        let last = Verified {
            value: "binding",
            verified_at: 1_000,
            ttl_ms: 500,
        };
        assert_eq!(offline_answer::<&str>(None, 2_000), None);
        assert_eq!(
            offline_answer(Some(&last), 1_200).unwrap().staleness,
            Staleness::WithinLease { age_ms: 200 }
        );
        assert_eq!(
            offline_answer(Some(&last), 1_500).unwrap().staleness,
            Staleness::Stale { age_ms: 500 }
        );
    }

    fn snapshot(generation: u64) -> NamespaceSnapshot {
        NamespaceSnapshot {
            registry: "atlas".to_owned(),
            generation,
            bindings: [
                ("home".to_owned(), vec![1, 2]),
                ("work".to_owned(), vec![3]),
            ]
            .into_iter()
            .collect(),
        }
    }

    #[test]
    fn signed_snapshot_admits_from_any_mirror_and_only_moves_forward() {
        let key = SigningKey::from_bytes(&[5; 32]);
        let mut holder = SnapshotHolder::new("atlas".to_owned(), key.verifying_key());
        let first = snapshot(1).sign(&key).unwrap();
        assert_eq!(holder.admit(&first.digest, &first).unwrap(), &snapshot(1));
        assert_eq!(
            holder.admit(&first.digest, &first),
            Err(SnapshotError::NotNewer)
        );
        let second = snapshot(2).sign(&key).unwrap();
        assert_eq!(holder.admit(&second.digest, &second).unwrap().generation, 2);
        let older = snapshot(1).sign(&key).unwrap();
        assert_eq!(
            holder.admit(&older.digest, &older),
            Err(SnapshotError::NotNewer)
        );
        assert_eq!(holder.held().unwrap().generation, 2);
    }

    #[test]
    fn tampered_or_foreign_snapshots_are_refused() {
        let key = SigningKey::from_bytes(&[5; 32]);
        let other = SigningKey::from_bytes(&[6; 32]);
        let mut holder = SnapshotHolder::new("atlas".to_owned(), key.verifying_key());
        let signed = snapshot(1).sign(&key).unwrap();
        let mut tampered = signed.clone();
        *tampered.blob.last_mut().unwrap() ^= 1;
        assert_eq!(
            holder.admit(&signed.digest, &tampered),
            Err(SnapshotError::DigestMismatch)
        );
        let forged = snapshot(1).sign(&other).unwrap();
        assert_eq!(
            holder.admit(&forged.digest, &forged),
            Err(SnapshotError::BadSignature)
        );
        let mut foreign = snapshot(1);
        foreign.registry = "elsewhere".to_owned();
        let foreign = foreign.sign(&key).unwrap();
        assert_eq!(
            holder.admit(&foreign.digest, &foreign),
            Err(SnapshotError::WrongRegistry)
        );
        assert_eq!(holder.held(), None);
    }

    proptest! {
        #[test]
        fn refresh_always_precedes_expiry(
            granted_at in 0u64..u64::MAX / 2,
            ttl_ms in 2u64..u64::MAX / 4,
            requester in any::<[u8; 32]>(),
            name in prop::collection::vec(any::<u8>(), 0..32),
        ) {
            let at = refresh_at(granted_at, ttl_ms, &requester, &name);
            prop_assert!(at >= granted_at);
            prop_assert!(at < granted_at + ttl_ms);
            // Within ±20% of three quarters of the lease.
            let delay = u128::from(at - granted_at);
            let centre = u128::from(ttl_ms) * 750 / 1000;
            prop_assert!(delay + centre / 5 + 1 >= centre);
            prop_assert!(delay <= centre + centre / 5 + 1);
        }
    }
}
