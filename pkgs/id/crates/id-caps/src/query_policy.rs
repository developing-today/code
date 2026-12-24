//! Graph-wide data classification composed with existing graph authority.
//!
//! This policy is for trusted server-side callers of
//! [`id_core::graph::query::run`]. It does not change the standalone
//! capability-serving functions in [`crate::query_cap`]. Mixed-class
//! rows/fields require a separate projection; classify a whole graph at
//! its maximum effective level when using this adapter (#22047).

use std::collections::HashMap;

use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use sha2::{Digest as _, Sha256};

/// Data sensitivity and requester clearance, ordered S0 through S3 (#5817).
/// This is not a provider manifest's effect/risk classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum QuerySensitivity {
    /// Public.
    S0,
    /// Internal.
    S1,
    /// Confidential: the classification of genuinely unclassified data.
    #[default]
    S2,
    /// Restricted: never available to remote queries.
    S3,
}

/// Execution origin resolved by the serving server, never by query input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryOrigin {
    /// Local execution.
    Local,
    /// Remote execution; restricted data is always withheld.
    Remote,
}

/// Server-resolved classification inputs reused by classified query-serving
/// entry points. The catalogue maps each graph to its maximum effective
/// sensitivity; a missing entry defaults to S2.
///
/// Construct this only from trusted server state. Query inputs must never
/// choose the classification catalogue, clearance, or execution origin.
pub struct ClassifiedQueryContext<'a> {
    classifications: &'a HashMap<LogicalGraphId, QuerySensitivity>,
    clearance: QuerySensitivity,
    origin: QueryOrigin,
}

impl<'a> ClassifiedQueryContext<'a> {
    /// Capture the trusted classification inputs for one serving context.
    #[must_use]
    pub const fn new(
        classifications: &'a HashMap<LogicalGraphId, QuerySensitivity>,
        clearance: QuerySensitivity,
        origin: QueryOrigin,
    ) -> Self {
        Self {
            classifications,
            clearance,
            origin,
        }
    }

    /// Compose these inputs over an existing graph authority.
    pub(crate) fn policy<'b>(
        &'b self,
        authority: &'b dyn GraphReadPolicy,
    ) -> ClassifiedGraphPolicy<'b> {
        ClassifiedGraphPolicy {
            authority,
            classifications: self.classifications,
            clearance: self.clearance,
            origin: self.origin,
        }
    }
}

/// A deny-wins decorator over graph authority and trusted classifications.
///
/// Classification never grants access by itself. The server supplies the
/// effective maximum classification for each graph, requester clearance,
/// and origin. A missing label means S2, not public. Do not omit known S3
/// labels or let the client select its own clearance/origin.
pub struct ClassifiedGraphPolicy<'a> {
    /// Existing graph authority; its revocation generation is preserved.
    pub authority: &'a dyn GraphReadPolicy,
    /// Server-owned classification catalogue, uniformly applied per graph.
    pub classifications: &'a HashMap<LogicalGraphId, QuerySensitivity>,
    /// Requester's server-resolved clearance.
    pub clearance: QuerySensitivity,
    /// Server-resolved execution origin.
    pub origin: QueryOrigin,
}

impl GraphReadPolicy for ClassifiedGraphPolicy<'_> {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        if !self.authority.may_read(graph) {
            return false;
        }
        let classification = self.classifications.get(graph).copied().unwrap_or_default();
        classification <= self.clearance
            && !(self.origin == QueryOrigin::Remote && classification == QuerySensitivity::S3)
    }

    fn authority_generation(&self) -> u64 {
        let mut hash = Sha256::new();
        hash.update(b"id/classified-graph-policy/v1\0");
        hash.update(self.authority.authority_generation().to_be_bytes());
        hash.update([self.clearance as u8]);
        hash.update([match self.origin {
            QueryOrigin::Local => 0,
            QueryOrigin::Remote => 1,
        }]);
        // Classifications are an authority input to `may_read`, so a
        // reclassification must advance the generation even when the
        // readable set (and thus the cursor scope hash) is unchanged.
        // Sorted by graph id so map insertion order cannot matter.
        let mut entries: Vec<(&LogicalGraphId, &QuerySensitivity)> =
            self.classifications.iter().collect();
        entries.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        hash.update((entries.len() as u64).to_be_bytes());
        for (graph, sensitivity) in entries {
            hash.update(graph.as_bytes());
            hash.update([*sensitivity as u8]);
        }
        let digest = hash.finalize();
        let mut generation = [0_u8; 8];
        generation.copy_from_slice(&digest[..8]);
        u64::from_be_bytes(generation)
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        // S3 withholding must not reveal whether a named graph exists.
        DisclosureProfile::LowDisclosure
    }
}
