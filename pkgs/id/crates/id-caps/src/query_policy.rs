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

impl QuerySensitivity {
    /// Whether this sensitivity level is public (`S0`).
    #[must_use]
    pub const fn is_public(self) -> bool {
        matches!(self, Self::S0)
    }

    /// Whether this sensitivity level is restricted (`S3`).
    #[must_use]
    pub const fn is_restricted(self) -> bool {
        matches!(self, Self::S3)
    }

    /// Whether data at this sensitivity level may be served to `origin`.
    /// Restricted (`S3`) data is never available to remote queries.
    #[must_use]
    pub const fn allows_origin(self, origin: QueryOrigin) -> bool {
        !(matches!(origin, QueryOrigin::Remote) && matches!(self, Self::S3))
    }
}

/// Execution origin resolved by the serving server, never by query input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryOrigin {
    /// Local execution.
    Local,
    /// Remote execution; restricted data is always withheld.
    Remote,
}

impl QueryOrigin {
    /// Whether this origin represents local execution.
    #[must_use]
    pub const fn is_local(self) -> bool {
        matches!(self, Self::Local)
    }

    /// Whether this origin represents remote execution.
    #[must_use]
    pub const fn is_remote(self) -> bool {
        matches!(self, Self::Remote)
    }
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

    /// Requester's server-resolved clearance.
    #[must_use]
    pub const fn clearance(&self) -> QuerySensitivity {
        self.clearance
    }

    /// Server-resolved execution origin.
    #[must_use]
    pub const fn origin(&self) -> QueryOrigin {
        self.origin
    }

    /// Effective maximum sensitivity for `graph`, defaulting to `S2` when unlabeled.
    #[must_use]
    pub fn effective_sensitivity(&self, graph: &LogicalGraphId) -> QuerySensitivity {
        self.classifications.get(graph).copied().unwrap_or_default()
    }

    /// Whether this context's clearance and origin permit reading `graph`'s classification
    /// (independent of underlying graph authority).
    #[must_use]
    pub fn permits_classification(&self, graph: &LogicalGraphId) -> bool {
        let level = self.effective_sensitivity(graph);
        level <= self.clearance && level.allows_origin(self.origin)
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
        classification <= self.clearance && classification.allows_origin(self.origin)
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn sensitivity_and_origin_predicates_match_s3_withholding_rule() {
        assert!(QuerySensitivity::S0.is_public());
        assert!(!QuerySensitivity::S2.is_public());
        assert!(QuerySensitivity::S3.is_restricted());
        assert!(!QuerySensitivity::S2.is_restricted());
        assert_eq!(QuerySensitivity::default(), QuerySensitivity::S2);

        assert!(QueryOrigin::Local.is_local());
        assert!(!QueryOrigin::Local.is_remote());
        assert!(QueryOrigin::Remote.is_remote());
        assert!(!QueryOrigin::Remote.is_local());

        assert!(QuerySensitivity::S0.allows_origin(QueryOrigin::Remote));
        assert!(QuerySensitivity::S2.allows_origin(QueryOrigin::Remote));
        assert!(!QuerySensitivity::S3.allows_origin(QueryOrigin::Remote));
        assert!(QuerySensitivity::S3.allows_origin(QueryOrigin::Local));
    }

    #[test]
    fn context_exposes_clearance_and_origin() {
        let catalogue = HashMap::new();
        let ctx = ClassifiedQueryContext::new(&catalogue, QuerySensitivity::S3, QueryOrigin::Local);
        assert_eq!(ctx.clearance(), QuerySensitivity::S3);
        assert_eq!(ctx.origin(), QueryOrigin::Local);
    }
}
