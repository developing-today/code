//! The unknown-schema-version reader contract (IDEA-0507).
//!
//! An offline document can carry a resource written under a namespace schema version this host
//! does not know yet, or under one it no longer reads. The reader must not guess at such bytes,
//! and must not drop them. This module is the contract every reader goes through:
//!
//! - **Known versions resolve.** [`read_resource`] returns [`ReadOutcome::Resolved`] when the
//!   resource's version is inside the host's [`SchemaSupport`] for its namespace.
//! - **Unknown versions are kept and surfaced.** Any other version gives
//!   [`ReadOutcome::Unresolved`], holding an [`UnresolvedResource`] with the exact original bytes,
//!   their BLAKE3 digest, and a [`RetryHint`]: a newer host is needed, or a migration from a
//!   version this host has dropped. The bytes have no setter and re-encode to themselves, so the
//!   resource can be written back or forwarded unchanged.
//! - **A retry resolves what it can.** An [`UnresolvedSet`] keeps unresolved resources by
//!   digest. When the host's support widens, [`UnresolvedSet::retry`] hands back the ones that
//!   now resolve and keeps the rest. Nothing leaves the set except by resolving.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

/// The schema versions a host reads for one namespace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaSupport {
    /// The namespace.
    pub namespace: String,
    /// The versions this host reads, oldest to newest.
    pub versions: RangeInclusive<u64>,
}

/// What a reader needs before it can read an unresolved resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetryHint {
    /// A host that reads this newer version.
    NewerHost {
        /// The version the resource is in.
        needs: u64,
        /// The newest version this host reads.
        reads_up_to: u64,
    },
    /// A migration from a version this host no longer reads.
    Migration {
        /// The version the resource is in.
        from: u64,
        /// The oldest version this host reads.
        oldest_read: u64,
    },
}

/// A resource this host could not read, kept exactly as it arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnresolvedResource {
    namespace: String,
    version: u64,
    original: Vec<u8>,
    digest: [u8; 32],
    retry: RetryHint,
}

impl UnresolvedResource {
    /// The namespace it belongs to.
    #[must_use]
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// The schema version it is in.
    #[must_use]
    pub const fn version(&self) -> u64 {
        self.version
    }

    /// The exact bytes it arrived as.
    #[must_use]
    pub fn original(&self) -> &[u8] {
        &self.original
    }

    /// The BLAKE3 digest of those bytes.
    #[must_use]
    pub const fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    /// What reading it needs.
    #[must_use]
    pub const fn retry(&self) -> RetryHint {
        self.retry
    }

    /// The bytes to write back or forward: always the original, byte for byte.
    #[must_use]
    pub fn reencode(&self) -> Vec<u8> {
        self.original.clone()
    }
}

/// The outcome of reading one resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadOutcome {
    /// The version is one this host reads.
    Resolved {
        /// The version.
        version: u64,
    },
    /// The version is not one this host reads.
    Unresolved(UnresolvedResource),
}

/// Reads a resource of `namespace` at `version` under `support`.
///
/// A resource whose namespace `support` does not cover is unresolved too, with a
/// [`RetryHint::NewerHost`] at its own version, because a host that knows nothing of the
/// namespace reads no version of it.
#[must_use]
pub fn read_resource(
    namespace: &str,
    version: u64,
    bytes: &[u8],
    support: &SchemaSupport,
) -> ReadOutcome {
    let covers_namespace = support.namespace == namespace;
    if covers_namespace && support.versions.contains(&version) {
        return ReadOutcome::Resolved { version };
    }
    let retry = if covers_namespace && version < *support.versions.start() {
        RetryHint::Migration {
            from: version,
            oldest_read: *support.versions.start(),
        }
    } else {
        RetryHint::NewerHost {
            needs: version,
            reads_up_to: if covers_namespace {
                *support.versions.end()
            } else {
                0
            },
        }
    };
    ReadOutcome::Unresolved(UnresolvedResource {
        namespace: namespace.to_owned(),
        version,
        original: bytes.to_vec(),
        digest: *blake3::hash(bytes).as_bytes(),
        retry,
    })
}

/// Unresolved resources kept for a later retry, by digest.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnresolvedSet {
    held: BTreeMap<[u8; 32], UnresolvedResource>,
}

impl UnresolvedSet {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps `resource`. The same bytes are kept once.
    pub fn keep(&mut self, resource: UnresolvedResource) {
        self.held.entry(resource.digest).or_insert(resource);
    }

    /// How many resources are held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.held.len()
    }

    /// Whether none are held.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    /// Reads every held resource again under `support`. Returns those that now resolve, with
    /// their original bytes, and keeps the rest with refreshed retry hints.
    pub fn retry(&mut self, support: &SchemaSupport) -> Vec<(u64, Vec<u8>)> {
        let mut resolved = Vec::new();
        let held = std::mem::take(&mut self.held);
        for (digest, resource) in held {
            match read_resource(
                &resource.namespace,
                resource.version,
                &resource.original,
                support,
            ) {
                ReadOutcome::Resolved { version } => resolved.push((version, resource.original)),
                ReadOutcome::Unresolved(again) => {
                    self.held.insert(digest, again);
                }
            }
        }
        resolved
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn support(versions: RangeInclusive<u64>) -> SchemaSupport {
        SchemaSupport {
            namespace: "notes".to_owned(),
            versions,
        }
    }

    fn unresolved(outcome: ReadOutcome) -> UnresolvedResource {
        match outcome {
            ReadOutcome::Unresolved(resource) => resource,
            ReadOutcome::Resolved { version } => panic!("resolved at {version}"),
        }
    }

    #[test]
    fn a_known_version_resolves() {
        assert_eq!(
            read_resource("notes", 2, b"x", &support(1..=3)),
            ReadOutcome::Resolved { version: 2 }
        );
    }

    #[test]
    fn a_newer_version_is_kept_byte_for_byte_with_a_retry_hint() {
        let bytes = b"\xa1\x01\x02future fields".to_vec();
        let resource = unresolved(read_resource("notes", 5, &bytes, &support(1..=3)));
        assert_eq!(resource.original(), bytes.as_slice());
        assert_eq!(resource.reencode(), bytes);
        assert_eq!(resource.digest(), blake3::hash(&bytes).as_bytes());
        assert_eq!(
            resource.retry(),
            RetryHint::NewerHost {
                needs: 5,
                reads_up_to: 3
            }
        );
        assert_eq!(resource.namespace(), "notes");
        assert_eq!(resource.version(), 5);
    }

    #[test]
    fn a_dropped_version_asks_for_a_migration_and_an_unknown_namespace_for_a_newer_host() {
        let old = unresolved(read_resource("notes", 0, b"old", &support(1..=3)));
        assert_eq!(
            old.retry(),
            RetryHint::Migration {
                from: 0,
                oldest_read: 1
            }
        );
        let foreign = unresolved(read_resource("chat", 1, b"hi", &support(1..=3)));
        assert_eq!(
            foreign.retry(),
            RetryHint::NewerHost {
                needs: 1,
                reads_up_to: 0
            }
        );
    }

    #[test]
    fn a_retry_resolves_what_the_wider_support_reads_and_keeps_the_rest() {
        let mut set = UnresolvedSet::new();
        for (version, bytes) in [(4, b"four".as_slice()), (5, b"five"), (9, b"nine")] {
            set.keep(unresolved(read_resource(
                "notes",
                version,
                bytes,
                &support(1..=3),
            )));
        }
        set.keep(unresolved(read_resource(
            "notes",
            4,
            b"four",
            &support(1..=3),
        )));
        assert_eq!(set.len(), 3, "the same bytes are kept once");

        let mut resolved = set.retry(&support(1..=5));
        resolved.sort();
        assert_eq!(resolved, vec![(4, b"four".to_vec()), (5, b"five".to_vec())]);
        assert_eq!(set.len(), 1);
        assert_eq!(set.retry(&support(1..=5)), Vec::new(), "nothing is dropped");
        assert_eq!(set.len(), 1);
        assert_eq!(set.retry(&support(1..=9)), vec![(9, b"nine".to_vec())]);
        assert!(set.is_empty());
    }
}
