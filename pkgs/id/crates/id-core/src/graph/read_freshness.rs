//! Per-namespace revocation-freshness contracts for graph reads (IDEA-0503).
//!
//! A host serves graph reads from its own view of a namespace's policy, and that view can lag:
//! a removal may have happened somewhere the host has not heard from yet. How much lag a read may
//! tolerate is a property of the namespace, not of the caller, so each namespace declares a
//! [`FreshnessContract`]:
//!
//! - **Serve and name the position** (the default). The read is served from whatever policy the
//!   host holds, and the answer carries a [`PositionToken`] naming that policy revision and
//!   journal sequence. An offline host keeps answering, and the caller can see how old the
//!   answer's policy was.
//! - **Require a fresh proof.** The host serves only while its policy view was confirmed within
//!   `max_age_ms`. Past that it refuses rather than serving a possibly revoked read. This is for
//!   high-assurance namespaces.
//!
//! Either way, a caller can present a token from an earlier answer or write. The host then
//! refuses to serve from a view older than that token, so a client never reads behind what it
//! has already seen. That is Zanzibar's "at least as fresh as" rule, with a per-namespace token
//! instead of a global sequencer.
//!
//! Tokens are compared only within their own namespace. A token from another namespace is
//! refused, never silently ignored.

use std::collections::BTreeMap;

/// How stale a namespace's policy view may be for reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FreshnessContract {
    /// Serve from the held view, and name its position.
    #[default]
    ServeAndName,
    /// Serve only while the view was confirmed within `max_age_ms`.
    RequireFreshProof {
        /// How old the last confirmation may be, in milliseconds.
        max_age_ms: u64,
    },
}

/// A position in one namespace: a policy revision and a journal sequence.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PositionToken {
    /// The namespace.
    pub namespace: String,
    /// The policy revision the answer or write was made under.
    pub policy_revision: u64,
    /// The journal sequence it was made at.
    pub journal_seq: u64,
}

impl PositionToken {
    /// Whether this position is at or after `other`, in both policy and journal.
    #[must_use]
    pub fn covers(&self, other: &Self) -> bool {
        self.namespace == other.namespace
            && self.policy_revision >= other.policy_revision
            && self.journal_seq >= other.journal_seq
    }
}

/// The host's current view of one namespace's policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyView {
    /// The namespace.
    pub namespace: String,
    /// The policy revision held.
    pub policy_revision: u64,
    /// The journal sequence the store reflects.
    pub journal_seq: u64,
    /// When the policy revision was last confirmed current, in milliseconds, if ever.
    pub confirmed_at_ms: Option<u64>,
}

impl PolicyView {
    /// The position this view would name.
    #[must_use]
    pub fn position(&self) -> PositionToken {
        PositionToken {
            namespace: self.namespace.clone(),
            policy_revision: self.policy_revision,
            journal_seq: self.journal_seq,
        }
    }
}

/// Why a read was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreshnessRefusal {
    /// The contract requires a fresh proof and the view's is too old, or there is none.
    StaleProof {
        /// How old the confirmation is, or `None` if the view was never confirmed.
        age_ms: Option<u64>,
        /// The contract's limit.
        max_age_ms: u64,
    },
    /// The caller has seen a later position than this view.
    BehindToken {
        /// The position this host could serve.
        have: PositionToken,
        /// The position the caller presented.
        need: PositionToken,
    },
    /// The presented token names another namespace.
    WrongNamespace {
        /// The namespace being read.
        reading: String,
        /// The namespace the token names.
        token: String,
    },
}

/// The outcome of a freshness check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreshnessVerdict {
    /// Serve the read. The answer carries this position.
    Serve(PositionToken),
    /// Do not serve the read.
    Refuse(FreshnessRefusal),
}

/// Decides whether a read in `view`'s namespace may be served under `contract` at `now`, given
/// the token the caller presented, if any.
#[must_use]
pub fn check_read(
    contract: FreshnessContract,
    view: &PolicyView,
    presented: Option<&PositionToken>,
    now_ms: u64,
) -> FreshnessVerdict {
    let have = view.position();
    if let Some(need) = presented {
        if need.namespace != view.namespace {
            return FreshnessVerdict::Refuse(FreshnessRefusal::WrongNamespace {
                reading: view.namespace.clone(),
                token: need.namespace.clone(),
            });
        }
        if !have.covers(need) {
            return FreshnessVerdict::Refuse(FreshnessRefusal::BehindToken {
                have,
                need: need.clone(),
            });
        }
    }
    if let FreshnessContract::RequireFreshProof { max_age_ms } = contract {
        let age_ms = view.confirmed_at_ms.map(|at| now_ms.saturating_sub(at));
        if age_ms.is_none_or(|age| age > max_age_ms) {
            return FreshnessVerdict::Refuse(FreshnessRefusal::StaleProof { age_ms, max_age_ms });
        }
    }
    FreshnessVerdict::Serve(have)
}

/// The freshness contract of each namespace. A namespace with no entry uses the default,
/// [`FreshnessContract::ServeAndName`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContractTable {
    contracts: BTreeMap<String, FreshnessContract>,
}

impl ContractTable {
    /// An empty table: every namespace serves and names its position.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Declares `namespace`'s contract.
    pub fn declare(&mut self, namespace: impl Into<String>, contract: FreshnessContract) {
        self.contracts.insert(namespace.into(), contract);
    }

    /// `namespace`'s contract.
    #[must_use]
    pub fn contract(&self, namespace: &str) -> FreshnessContract {
        self.contracts.get(namespace).copied().unwrap_or_default()
    }

    /// [`check_read`] under `view`'s namespace contract.
    #[must_use]
    pub fn check(
        &self,
        view: &PolicyView,
        presented: Option<&PositionToken>,
        now_ms: u64,
    ) -> FreshnessVerdict {
        check_read(self.contract(&view.namespace), view, presented, now_ms)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn view(revision: u64, seq: u64, confirmed: Option<u64>) -> PolicyView {
        PolicyView {
            namespace: "notes".to_owned(),
            policy_revision: revision,
            journal_seq: seq,
            confirmed_at_ms: confirmed,
        }
    }

    fn token(namespace: &str, revision: u64, seq: u64) -> PositionToken {
        PositionToken {
            namespace: namespace.to_owned(),
            policy_revision: revision,
            journal_seq: seq,
        }
    }

    #[test]
    fn the_default_serves_offline_and_names_the_position() {
        let table = ContractTable::new();
        let never_confirmed = view(3, 40, None);
        assert_eq!(
            table.check(&never_confirmed, None, 1_000_000),
            FreshnessVerdict::Serve(token("notes", 3, 40))
        );
    }

    #[test]
    fn a_fresh_proof_contract_refuses_a_stale_or_missing_confirmation() {
        let mut table = ContractTable::new();
        table.declare(
            "notes",
            FreshnessContract::RequireFreshProof { max_age_ms: 5_000 },
        );
        assert!(matches!(
            table.check(&view(3, 40, Some(10_000)), None, 15_000),
            FreshnessVerdict::Serve(_)
        ));
        assert_eq!(
            table.check(&view(3, 40, Some(10_000)), None, 15_001),
            FreshnessVerdict::Refuse(FreshnessRefusal::StaleProof {
                age_ms: Some(5_001),
                max_age_ms: 5_000
            })
        );
        assert_eq!(
            table.check(&view(3, 40, None), None, 0),
            FreshnessVerdict::Refuse(FreshnessRefusal::StaleProof {
                age_ms: None,
                max_age_ms: 5_000
            })
        );
        assert_eq!(table.contract("other"), FreshnessContract::ServeAndName);
    }

    #[test]
    fn a_caller_never_reads_behind_a_position_it_has_seen() {
        let table = ContractTable::new();
        let current = view(3, 40, None);
        for (revision, seq) in [(3, 40), (2, 40), (3, 12)] {
            assert!(
                matches!(
                    table.check(&current, Some(&token("notes", revision, seq)), 0),
                    FreshnessVerdict::Serve(_)
                ),
                "{revision}/{seq}"
            );
        }
        for (revision, seq) in [(4, 40), (3, 41)] {
            assert_eq!(
                table.check(&current, Some(&token("notes", revision, seq)), 0),
                FreshnessVerdict::Refuse(FreshnessRefusal::BehindToken {
                    have: token("notes", 3, 40),
                    need: token("notes", revision, seq),
                })
            );
        }
    }

    #[test]
    fn a_token_from_another_namespace_is_refused() {
        let verdict = ContractTable::new().check(&view(3, 40, None), Some(&token("chat", 1, 1)), 0);
        assert_eq!(
            verdict,
            FreshnessVerdict::Refuse(FreshnessRefusal::WrongNamespace {
                reading: "notes".to_owned(),
                token: "chat".to_owned(),
            })
        );
        assert!(!token("chat", 9, 9).covers(&token("notes", 1, 1)));
    }
}
