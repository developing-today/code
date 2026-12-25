//! Reachability across namespaces for one shared blob store (IDEA-0499,
//! #22834).
//!
//! Blobs from every namespace live in one content-addressed store, so a
//! blob written by two namespaces is stored once. That makes collection
//! a question about all of them: a blob may go only when no namespace's
//! journal still reaches it. [`ReachabilityLedger`] answers it.
//!
//! - Every namespace that shares the store must report its reachable
//!   digests at a journal head before anything is collected. With one
//!   report missing the plan is [`SweepPlan::Incomplete`], and nothing
//!   is collected: a namespace that has not reported may hold any blob.
//! - A report never moves a namespace's journal head backwards, so a
//!   stale worker cannot replace a newer root set with an older one.
//! - An unreachable blob waits out a grace period (at least
//!   [`MIN_GRACE_SECS`]) from the first sweep that saw it unreachable.
//!   A blob that becomes reachable again restarts the wait.
//! - [`ReachabilityLedger::holders`] names the namespaces that reach a
//!   blob, so a namespace dropping its own reference learns whether the
//!   bytes stay.
//!
//! Tier-2 object keys are the content hash alone ([`tier2_key`]); a
//! namespace in the key would store the same bytes twice. Reads from
//! tier 2 are checked against the hash before use ([`verify_read`]).
//!
//! The ledger plans; it deletes nothing. The fenced two-phase delete of
//! [`crate::gc`] stays the only path that removes bytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A raw BLAKE3-256 content digest.
pub type Digest = [u8; 32];

/// The shortest grace period a ledger accepts, in seconds (one day).
pub const MIN_GRACE_SECS: u64 = 86_400;

/// Why a ledger call was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReachabilityError {
    /// The grace period is shorter than [`MIN_GRACE_SECS`].
    GraceTooShort {
        /// The requested grace, in seconds.
        grace_secs: u64,
    },
    /// The namespace does not share this store.
    UnknownNamespace(String),
    /// The report's journal head is older than the one already held.
    StaleReport {
        /// The namespace.
        namespace: String,
        /// The head already held.
        held: u64,
        /// The head reported.
        reported: u64,
    },
}

impl fmt::Display for ReachabilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GraceTooShort { grace_secs } => write!(
                f,
                "a grace of {grace_secs}s is shorter than the minimum of {MIN_GRACE_SECS}s"
            ),
            Self::UnknownNamespace(namespace) => {
                write!(f, "namespace {namespace} does not share this blob store")
            }
            Self::StaleReport {
                namespace,
                held,
                reported,
            } => write!(
                f,
                "namespace {namespace} reported journal head {reported}, older than {held}"
            ),
        }
    }
}

impl std::error::Error for ReachabilityError {}

#[derive(Debug, Clone)]
struct Report {
    journal_head: u64,
    roots: BTreeSet<Digest>,
}

/// What a sweep may collect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SweepPlan {
    /// At least one namespace has not reported; collect nothing.
    Incomplete {
        /// The namespaces with no report yet.
        missing: Vec<String>,
    },
    /// Every namespace has reported.
    Ready {
        /// Unreachable blobs past their grace, in digest order.
        collectable: Vec<Digest>,
        /// Unreachable blobs still inside their grace.
        waiting: usize,
        /// Blobs some namespace reaches.
        live: usize,
    },
}

/// Reachability of one shared blob store across the namespaces that
/// write to it.
#[derive(Debug, Clone)]
pub struct ReachabilityLedger {
    grace_secs: u64,
    namespaces: BTreeSet<String>,
    reports: BTreeMap<String, Report>,
    unreachable_since: BTreeMap<Digest, u64>,
}

impl ReachabilityLedger {
    /// A ledger for `namespaces` with a grace of `grace_secs`.
    ///
    /// # Errors
    ///
    /// [`ReachabilityError::GraceTooShort`] below [`MIN_GRACE_SECS`].
    pub fn new<I, S>(namespaces: I, grace_secs: u64) -> Result<Self, ReachabilityError>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        if grace_secs < MIN_GRACE_SECS {
            return Err(ReachabilityError::GraceTooShort { grace_secs });
        }
        Ok(Self {
            grace_secs,
            namespaces: namespaces.into_iter().map(Into::into).collect(),
            reports: BTreeMap::new(),
            unreachable_since: BTreeMap::new(),
        })
    }

    /// A namespace starts sharing the store. Until it reports, every
    /// sweep is incomplete.
    pub fn add_namespace(&mut self, namespace: impl Into<String>) {
        self.namespaces.insert(namespace.into());
    }

    /// Record the digests `namespace`'s journal reaches at
    /// `journal_head`. A report at the same head replaces the last one.
    ///
    /// # Errors
    ///
    /// [`ReachabilityError::UnknownNamespace`] for a namespace that does
    /// not share the store, [`ReachabilityError::StaleReport`] for a head
    /// older than the one held.
    pub fn report(
        &mut self,
        namespace: &str,
        journal_head: u64,
        roots: BTreeSet<Digest>,
    ) -> Result<(), ReachabilityError> {
        if !self.namespaces.contains(namespace) {
            return Err(ReachabilityError::UnknownNamespace(namespace.to_owned()));
        }
        if let Some(held) = self.reports.get(namespace)
            && journal_head < held.journal_head
        {
            return Err(ReachabilityError::StaleReport {
                namespace: namespace.to_owned(),
                held: held.journal_head,
                reported: journal_head,
            });
        }
        self.reports.insert(
            namespace.to_owned(),
            Report {
                journal_head,
                roots,
            },
        );
        Ok(())
    }

    /// The namespaces whose last report reaches `digest`.
    #[must_use]
    pub fn holders(&self, digest: &Digest) -> Vec<&str> {
        self.reports
            .iter()
            .filter(|(_, report)| report.roots.contains(digest))
            .map(|(namespace, _)| namespace.as_str())
            .collect()
    }

    /// Whether any namespace's last report reaches `digest`.
    #[must_use]
    pub fn is_reachable(&self, digest: &Digest) -> bool {
        self.reports
            .values()
            .any(|report| report.roots.contains(digest))
    }

    /// Plan a sweep of `stored` (the digests the store holds) at `now`
    /// (unix seconds). Starts the grace clock of each newly unreachable
    /// blob and clears it for each reachable one.
    pub fn sweep(&mut self, stored: &BTreeSet<Digest>, now: u64) -> SweepPlan {
        let missing: Vec<String> = self
            .namespaces
            .iter()
            .filter(|namespace| !self.reports.contains_key(*namespace))
            .cloned()
            .collect();
        if !missing.is_empty() {
            return SweepPlan::Incomplete { missing };
        }
        self.unreachable_since
            .retain(|digest, _| stored.contains(digest));
        let mut collectable = Vec::new();
        let mut waiting = 0;
        let mut live = 0;
        for digest in stored {
            if self.is_reachable(digest) {
                self.unreachable_since.remove(digest);
                live += 1;
                continue;
            }
            let since = *self.unreachable_since.entry(*digest).or_insert(now);
            if now.saturating_sub(since) >= self.grace_secs {
                collectable.push(*digest);
            } else {
                waiting += 1;
            }
        }
        SweepPlan::Ready {
            collectable,
            waiting,
            live,
        }
    }
}

/// The tier-2 object key for `digest`: its lowercase hex and nothing
/// else, so one blob has one key whichever namespace wrote it.
#[must_use]
pub fn tier2_key(digest: &Digest) -> String {
    hex::encode(digest)
}

/// Whether `bytes` read back from tier 2 are the blob `digest` names.
#[must_use]
pub fn verify_read(digest: &Digest, bytes: &[u8]) -> bool {
    blake3::hash(bytes).as_bytes() == digest
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const DAY: u64 = MIN_GRACE_SECS;

    fn digest(n: u8) -> Digest {
        [n; 32]
    }

    fn set(ns: &[u8]) -> BTreeSet<Digest> {
        ns.iter().copied().map(digest).collect()
    }

    fn ledger() -> ReachabilityLedger {
        ReachabilityLedger::new(["notes", "photos"], DAY).unwrap()
    }

    #[test]
    fn nothing_is_collected_until_every_namespace_has_reported() {
        let mut ledger = ledger();
        ledger.report("notes", 5, set(&[1])).unwrap();
        assert_eq!(
            ledger.sweep(&set(&[1, 2]), 0),
            SweepPlan::Incomplete {
                missing: vec!["photos".to_owned()],
            }
        );
        ledger.report("photos", 3, set(&[])).unwrap();
        ledger.add_namespace("mail");
        assert_eq!(
            ledger.sweep(&set(&[1, 2]), 0),
            SweepPlan::Incomplete {
                missing: vec!["mail".to_owned()],
            }
        );
    }

    #[test]
    fn a_blob_one_namespace_still_reaches_is_never_collected() {
        let mut ledger = ledger();
        ledger.report("notes", 1, set(&[])).unwrap();
        ledger.report("photos", 1, set(&[7])).unwrap();
        let plan = ledger.sweep(&set(&[7]), 0);
        assert_eq!(
            plan,
            SweepPlan::Ready {
                collectable: Vec::new(),
                waiting: 0,
                live: 1,
            }
        );
        assert_eq!(ledger.holders(&digest(7)), vec!["photos"]);
        let later = ledger.sweep(&set(&[7]), 10 * DAY);
        assert!(matches!(later, SweepPlan::Ready { live: 1, .. }));
    }

    #[test]
    fn unreachable_blobs_wait_out_the_grace_and_rereference_restarts_it() {
        let mut ledger = ledger();
        ledger.report("notes", 1, set(&[1])).unwrap();
        ledger.report("photos", 1, set(&[1])).unwrap();
        assert!(matches!(
            ledger.sweep(&set(&[1, 2]), 100),
            SweepPlan::Ready {
                waiting: 1,
                live: 1,
                ..
            }
        ));
        assert_eq!(
            ledger.sweep(&set(&[1, 2]), 100 + DAY),
            SweepPlan::Ready {
                collectable: vec![digest(2)],
                waiting: 0,
                live: 1,
            }
        );
        // Blob 2 is referenced again, then dropped: the wait starts over.
        ledger.report("notes", 2, set(&[1, 2])).unwrap();
        assert!(matches!(
            ledger.sweep(&set(&[1, 2]), 200 + DAY),
            SweepPlan::Ready { live: 2, .. }
        ));
        ledger.report("notes", 3, set(&[1])).unwrap();
        assert!(matches!(
            ledger.sweep(&set(&[1, 2]), 300 + DAY),
            SweepPlan::Ready { waiting: 1, .. }
        ));
    }

    #[test]
    fn reports_never_move_a_head_backwards_or_come_from_strangers() {
        let mut ledger = ledger();
        ledger.report("notes", 9, set(&[1])).unwrap();
        assert_eq!(
            ledger.report("notes", 8, set(&[])),
            Err(ReachabilityError::StaleReport {
                namespace: "notes".to_owned(),
                held: 9,
                reported: 8,
            })
        );
        assert!(ledger.is_reachable(&digest(1)));
        assert_eq!(
            ledger.report("mail", 1, set(&[])),
            Err(ReachabilityError::UnknownNamespace("mail".to_owned()))
        );
        assert_eq!(
            ReachabilityLedger::new(["notes"], DAY - 1).unwrap_err(),
            ReachabilityError::GraceTooShort {
                grace_secs: DAY - 1
            }
        );
    }

    #[test]
    fn tier2_keys_carry_only_the_hash_and_reads_are_verified() {
        let bytes = b"shared photo";
        let digest = *blake3::hash(bytes).as_bytes();
        assert_eq!(tier2_key(&digest), hex::encode(digest));
        assert_eq!(tier2_key(&digest).len(), 64);
        assert!(verify_read(&digest, bytes));
        assert!(!verify_read(&digest, b"tampered photo"));
    }
}
