//! B01 key lifecycle — contract module (slice B01, #10183).
//!
//! Key lifecycle: rotation, generation overlap, and preserving
//! validity of data signed by a then-current key.
//!
//! The contract, in one paragraph: a signer's keys form an explicit
//! lineage of generations. Generation 1 is enrolled at a point in
//! time; each rotation enrolls the next generation and gives the
//! outgoing generation a bounded overlap window during which it may
//! still sign. Verification is always relative to the event's own
//! signing time: an event verifies — and is attributed to its
//! generation — when the signing key's generation window covers the
//! signing time and the signature itself is valid. Rotation therefore
//! never invalidates history: an event signed under a then-current
//! key keeps verifying, with its original attribution, forever. What
//! rotation ends is the old key's authority to sign *new* events once
//! its overlap window closes.
//!
//! Times are logical seconds supplied by the caller (the module never
//! reads a clock), which keeps the state machine deterministic and
//! independently testable. Signature verification is Ed25519
//! (ed25519-dalek, strict). This module is deliberately
//! self-contained: the federation roots record slice paths without
//! declaring them (slice 9110-02), so the slice's integration test
//! includes this file directly and no shared root names it yet;
//! #9110-09 wires versioned public exports after module outputs land.

use ed25519_dalek::{Signature, VerifyingKey};

/// A generation number within one signer's key lineage. Generations
/// start at 1 and increase by exactly 1 per rotation.
pub type Generation = u64;

/// Logical seconds, supplied by the caller.
pub type LogicalTime = u64;

/// One generation of a signer's key: the verifying key, the window
/// during which it may sign, and its place in the lineage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyGeneration {
    /// Monotonically increasing 1-based generation number in this lineage.
    pub generation: Generation,
    /// Ed25519 verifying-key bytes; also the key's identity.
    pub verifying_key: [u8; 32],
    /// First logical second at which this generation may sign
    /// (inclusive).
    pub valid_from: LogicalTime,
    /// First logical second at which this generation may no longer
    /// sign (exclusive). `None` while this is the current generation
    /// and no rotation has bounded it.
    pub valid_until: Option<LogicalTime>,
    /// The generation this one replaced, if any.
    pub supersedes: Option<Generation>,
    /// The generation that replaced this one, once rotated away.
    pub superseded_by: Option<Generation>,
}

impl KeyGeneration {
    /// Stable fingerprint of the verifying key: lowercase hex of the
    /// full key bytes. Attribution names a generation by number and
    /// fingerprint together, so two lineages can never blur.
    #[must_use]
    pub fn fingerprint(&self) -> String {
        let mut out = String::with_capacity(64);
        for b in self.verifying_key {
            let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
        }
        out
    }

    /// Whether this generation may sign at `at`.
    #[must_use]
    pub fn covers(&self, at: LogicalTime) -> bool {
        at >= self.valid_from && self.valid_until.is_none_or(|until| at < until)
    }
}

/// Successful verification: the event is authentic and attributable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribution {
    /// Generation number of the signing key that verified the event.
    pub generation: Generation,
    /// Lowercase hex fingerprint of the signing key.
    pub fingerprint: String,
}

/// Why a lifecycle operation or verification failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleError {
    /// The lineage already has a generation 1.
    AlreadyEnrolled,
    /// Rotation attempted before any enrollment.
    NotEnrolled,
    /// The same verifying key is already a generation in this lineage.
    DuplicateKey,
    /// Rotation time is not strictly after the current generation's
    /// start; generations must move forward.
    NonMonotonicRotation {
        /// Start time of the current generation.
        current_from: LogicalTime,
        /// Requested rotation time that was not strictly after `current_from`.
        at: LogicalTime,
    },
    /// No generation in the lineage holds this verifying key.
    UnknownKey,
    /// The key exists but its generation window does not cover the
    /// signing time (not yet valid, or past its overlap window).
    KeyNotValidAtTime {
        /// Generation number whose signing window did not cover `at`.
        generation: Generation,
        /// Signing time that fell outside the generation's window.
        at: LogicalTime,
    },
    /// The window covers the time but the signature does not verify.
    BadSignature,
}

impl std::fmt::Display for LifecycleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AlreadyEnrolled => write!(f, "lineage already enrolled"),
            Self::NotEnrolled => write!(f, "lineage not enrolled"),
            Self::DuplicateKey => write!(f, "verifying key already in lineage"),
            Self::NonMonotonicRotation { current_from, at } => write!(
                f,
                "rotation at {at} is not after current generation start {current_from}"
            ),
            Self::UnknownKey => write!(f, "verifying key not in lineage"),
            Self::KeyNotValidAtTime { generation, at } => write!(
                f,
                "generation {generation} does not cover signing time {at}"
            ),
            Self::BadSignature => write!(f, "signature does not verify"),
        }
    }
}

impl std::error::Error for LifecycleError {}

/// One signer's key lineage: the full, explicit generation chain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeyLineage {
    generations: Vec<KeyGeneration>,
}

impl KeyLineage {
    /// Create an empty, unenrolled key lineage.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The explicit lineage, oldest generation first. Every entry
    /// names its predecessor and successor, so the chain can be
    /// audited without trusting this type's internals.
    #[must_use]
    pub fn generations(&self) -> &[KeyGeneration] {
        &self.generations
    }

    /// The current (newest) generation, if any.
    #[must_use]
    pub fn current(&self) -> Option<&KeyGeneration> {
        self.generations.last()
    }

    fn find_key(&self, verifying_key: &[u8; 32]) -> Option<&KeyGeneration> {
        self.generations
            .iter()
            .find(|g| &g.verifying_key == verifying_key)
    }

    /// Enroll generation 1 for a signer, valid from `at` with no
    /// scheduled end. Fails if the lineage is already enrolled.
    pub fn enroll(
        &mut self,
        verifying_key: [u8; 32],
        at: LogicalTime,
    ) -> Result<Generation, LifecycleError> {
        if !self.generations.is_empty() {
            return Err(LifecycleError::AlreadyEnrolled);
        }
        self.generations.push(KeyGeneration {
            generation: 1,
            verifying_key,
            valid_from: at,
            valid_until: None,
            supersedes: None,
            superseded_by: None,
        });
        Ok(1)
    }

    /// Rotate to a new key at time `at`. The outgoing generation
    /// keeps signing authority until `at + overlap` (its overlap
    /// window); the new generation signs from `at`. History is
    /// untouched: events the outgoing key signed while it was valid
    /// keep their window and their attribution.
    pub fn rotate(
        &mut self,
        new_key: [u8; 32],
        at: LogicalTime,
        overlap: LogicalTime,
    ) -> Result<Generation, LifecycleError> {
        let current = self.generations.last().ok_or(LifecycleError::NotEnrolled)?;
        if at <= current.valid_from {
            return Err(LifecycleError::NonMonotonicRotation {
                current_from: current.valid_from,
                at,
            });
        }
        if self.find_key(&new_key).is_some() {
            return Err(LifecycleError::DuplicateKey);
        }
        let outgoing = self
            .generations
            .last_mut()
            .ok_or(LifecycleError::NotEnrolled)?;
        outgoing.valid_until = Some(at.saturating_add(overlap));
        let generation = outgoing.generation.saturating_add(1);
        outgoing.superseded_by = Some(generation);
        let supersedes = outgoing.generation;
        self.generations.push(KeyGeneration {
            generation,
            verifying_key: new_key,
            valid_from: at,
            valid_until: None,
            supersedes: Some(supersedes),
            superseded_by: None,
        });
        Ok(generation)
    }

    /// Verify an event: `signature` over `message`, produced by
    /// `verifying_key` at signing time `at`. Succeeds only when the
    /// key is in the lineage, its generation window covers `at`, and
    /// the signature verifies; the returned attribution names the
    /// exact generation, so an event signed under a prior — but
    /// then-current — key still attributes to that prior generation
    /// after any number of later rotations.
    pub fn verify_at(
        &self,
        verifying_key: &[u8; 32],
        message: &[u8],
        signature: &[u8; 64],
        at: LogicalTime,
    ) -> Result<Attribution, LifecycleError> {
        let record = self
            .find_key(verifying_key)
            .ok_or(LifecycleError::UnknownKey)?;
        if !record.covers(at) {
            return Err(LifecycleError::KeyNotValidAtTime {
                generation: record.generation,
                at,
            });
        }
        let key =
            VerifyingKey::from_bytes(verifying_key).map_err(|_| LifecycleError::BadSignature)?;
        let sig = Signature::from_bytes(signature);
        key.verify_strict(message, &sig)
            .map_err(|_| LifecycleError::BadSignature)?;
        Ok(Attribution {
            generation: record.generation,
            fingerprint: record.fingerprint(),
        })
    }
}

/// Point-in-time observability snapshot of a [`KeyLineage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyLineageSnapshot {
    /// Total number of enrolled generations in the lineage.
    pub total_generations: usize,
    /// The newest enrolled generation number, if any.
    pub current_generation: Option<Generation>,
    /// Number of generations whose validity window covers `at`.
    pub active_at_count: usize,
    /// Number of superseded generations still covering `at` (overlap window).
    pub overlapping_count: usize,
    /// Number of generations whose validity window has ended at or before `at`.
    pub expired_count: usize,
    /// Whether at least one superseded generation is still active at `at`.
    pub in_overlap_window: bool,
    /// Earliest upcoming expiry (`valid_until > at`) across all generations.
    pub next_expiry: Option<LogicalTime>,
}

impl KeyGeneration {
    /// Whether this generation is unbounded (the current active generation).
    #[must_use]
    pub const fn is_current(&self) -> bool {
        self.valid_until.is_none()
    }

    /// Whether this generation's signing window has closed at or before `at`.
    #[must_use]
    pub fn is_expired_at(&self, at: LogicalTime) -> bool {
        self.valid_until.is_some_and(|until| at >= until)
    }

    /// Logical seconds remaining before `valid_until` at `at`, saturating at 0.
    /// Returns `None` while this generation has no scheduled expiry.
    #[must_use]
    pub fn remaining_validity_at(&self, at: LogicalTime) -> Option<LogicalTime> {
        self.valid_until.map(|until| until.saturating_sub(at))
    }
}

impl KeyLineage {
    /// Total number of enrolled generations in this lineage.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.generations.len()
    }

    /// Whether no generation has been enrolled yet.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.generations.is_empty()
    }

    /// Look up a specific generation record by its 1-based generation number.
    #[must_use]
    pub fn generation(&self, generation: Generation) -> Option<&KeyGeneration> {
        let index = usize::try_from(generation.checked_sub(1)?).ok()?;
        self.generations.get(index)
    }

    /// Return the generation numbers whose signing window covers `at`, oldest first.
    #[must_use]
    pub fn active_generations_at(&self, at: LogicalTime) -> Vec<Generation> {
        self.generations
            .iter()
            .filter(|g| g.covers(at))
            .map(|g| g.generation)
            .collect()
    }

    /// Build a point-in-time observability snapshot of this lineage at `at`.
    #[must_use]
    pub fn snapshot_at(&self, at: LogicalTime) -> KeyLineageSnapshot {
        let mut active_at_count = 0usize;
        let mut overlapping_count = 0usize;
        let mut expired_count = 0usize;
        let mut next_expiry: Option<LogicalTime> = None;

        for g in &self.generations {
            if g.covers(at) {
                active_at_count += 1;
                if g.superseded_by.is_some() {
                    overlapping_count += 1;
                }
            }
            if g.is_expired_at(at) {
                expired_count += 1;
            }
            if let Some(until) = g.valid_until {
                if until > at {
                    next_expiry = Some(next_expiry.map_or(until, |cur| cur.min(until)));
                }
            }
        }

        KeyLineageSnapshot {
            total_generations: self.generations.len(),
            current_generation: self.current().map(|g| g.generation),
            active_at_count,
            overlapping_count,
            expired_count,
            in_overlap_window: overlapping_count > 0,
            next_expiry,
        }
    }
}

#[cfg(test)]
mod observability_tests {
    use super::*;

    #[test]
    fn empty_lineage_snapshot_reports_zeros() {
        let lineage = KeyLineage::new();
        assert!(lineage.is_empty());
        assert_eq!(lineage.len(), 0);
        assert_eq!(lineage.generation(0), None);
        assert_eq!(lineage.generation(1), None);
        assert!(lineage.active_generations_at(100).is_empty());
        assert_eq!(
            lineage.snapshot_at(100),
            KeyLineageSnapshot {
                total_generations: 0,
                current_generation: None,
                active_at_count: 0,
                overlapping_count: 0,
                expired_count: 0,
                in_overlap_window: false,
                next_expiry: None,
            }
        );
    }

    #[test]
    fn rotation_overlap_and_expiry_are_observable() {
        let mut lineage = KeyLineage::new();
        let k1 = [1u8; 32];
        let k2 = [2u8; 32];
        assert_eq!(lineage.enroll(k1, 100), Ok(1));
        assert_eq!(lineage.rotate(k2, 200, 50), Ok(2));
        assert_eq!(lineage.len(), 2);
        assert!(!lineage.is_empty());

        let g1 = lineage.generation(1);
        assert!(g1.is_some());
        if let Some(g1) = g1 {
            assert!(!g1.is_current());
            assert!(!g1.is_expired_at(220));
            assert_eq!(g1.remaining_validity_at(220), Some(30));
            assert!(g1.is_expired_at(250));
            assert_eq!(g1.remaining_validity_at(260), Some(0));
        }
        let g2 = lineage.generation(2);
        assert!(g2.is_some());
        if let Some(g2) = g2 {
            assert!(g2.is_current());
            assert_eq!(g2.remaining_validity_at(220), None);
        }

        // During overlap window [200, 250)
        assert_eq!(lineage.active_generations_at(220), vec![1, 2]);
        assert_eq!(
            lineage.snapshot_at(220),
            KeyLineageSnapshot {
                total_generations: 2,
                current_generation: Some(2),
                active_at_count: 2,
                overlapping_count: 1,
                expired_count: 0,
                in_overlap_window: true,
                next_expiry: Some(250),
            }
        );

        // After overlap closes at 250
        assert_eq!(lineage.active_generations_at(250), vec![2]);
        assert_eq!(
            lineage.snapshot_at(250),
            KeyLineageSnapshot {
                total_generations: 2,
                current_generation: Some(2),
                active_at_count: 1,
                overlapping_count: 0,
                expired_count: 1,
                in_overlap_window: false,
                next_expiry: None,
            }
        );
    }
}
