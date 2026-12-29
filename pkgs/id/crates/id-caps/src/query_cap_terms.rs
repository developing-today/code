//! The read terms of a query capability (IDEA-0500, slice 3).
//!
//! Beyond its one named read, a capability states the namespace
//! freshness contract the read must meet and whether the holder may
//! keep the read live or only run it once.
//!
//! A [`QueryCap`] already names the graph, the query digest, the
//! frontier pin and the expiry. [`QueryCapTerms`] wraps it with the two
//! remaining fields of the IDEA-0500 statement:
//!
//! - a [`FreshnessContract`] (from `id_core::graph::read_freshness`),
//!   checked against the host's [`PolicyView`] of the namespace and any
//!   [`PositionToken`] the caller presents, so a holder who has seen a
//!   revocation is never served from a view that predates it;
//! - a [`ReadMode`]: [`ReadMode::OneShot`] or [`ReadMode::Live`]. A live
//!   request under a one-shot grant is refused.
//!
//! Every answer names the journal position it was served at and whether
//! the result is complete ([`ServedRead`]), so a caller can hand the
//! position back on its next read.
//!
//! Attenuation only narrows: an earlier expiry, a stricter freshness
//! contract, and live to one-shot. Anything wider is refused, so a
//! delegated copy never serves more than its parent.

use std::fmt;

use id_core::graph::query::{Profile, Query, QueryPage, Snapshot};
use id_core::graph::read_freshness::{
    FreshnessContract, FreshnessRefusal, FreshnessVerdict, PolicyView, PositionToken, check_read,
};

use crate::query_cap::{AttenuateError, QueryCap, ServeError, serve};

/// Whether a capability's read may be kept live or only run once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMode {
    /// One read; no subscription.
    OneShot,
    /// The read may be kept live.
    Live,
}

impl ReadMode {
    /// Whether a grant of `self` covers a request for `requested`.
    #[must_use]
    pub const fn covers(self, requested: Self) -> bool {
        matches!(
            (self, requested),
            (Self::Live, _) | (Self::OneShot, Self::OneShot)
        )
    }
}

/// Whether `narrower` is at least as strict as `wider`.
#[must_use]
pub const fn freshness_narrows(narrower: FreshnessContract, wider: FreshnessContract) -> bool {
    match (narrower, wider) {
        (_, FreshnessContract::ServeAndName) => true,
        (FreshnessContract::ServeAndName, FreshnessContract::RequireFreshProof { .. }) => false,
        (
            FreshnessContract::RequireFreshProof { max_age_ms: narrow },
            FreshnessContract::RequireFreshProof { max_age_ms: wide },
        ) => narrow <= wide,
    }
}

/// A query capability with its read terms: the namespace it reads,
/// the freshness contract the read must meet, and its read mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueryCapTerms {
    /// The one named read.
    pub cap: QueryCap,
    /// The namespace whose policy governs the read.
    pub namespace: String,
    /// How fresh the namespace's policy view must be.
    pub freshness: FreshnessContract,
    /// Whether the read may be kept live.
    pub mode: ReadMode,
}

/// What an attenuated copy changes. A `None` field keeps the parent's
/// value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Narrowing {
    /// An expiry no later than the parent's.
    pub expires_at: Option<u64>,
    /// A contract at least as strict as the parent's.
    pub freshness: Option<FreshnessContract>,
    /// A mode the parent's covers.
    pub mode: Option<ReadMode>,
}

/// Why an attenuation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermsAttenuateError {
    /// The expiry would move later.
    Expiry(AttenuateError),
    /// The contract would be looser than the parent's.
    LooserFreshness {
        /// The parent's contract.
        parent: FreshnessContract,
        /// The requested contract.
        requested: FreshnessContract,
    },
    /// One-shot would become live.
    WiderMode,
}

impl fmt::Display for TermsAttenuateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expiry(error) => write!(f, "{error}"),
            Self::LooserFreshness { parent, requested } => write!(
                f,
                "attenuation may not loosen the freshness contract ({parent:?} to {requested:?})"
            ),
            Self::WiderMode => write!(f, "attenuation may not turn a one-shot read live"),
        }
    }
}

impl std::error::Error for TermsAttenuateError {}

impl QueryCapTerms {
    /// Wrap `cap` with its read terms.
    #[must_use]
    pub fn new(
        cap: QueryCap,
        namespace: impl Into<String>,
        freshness: FreshnessContract,
        mode: ReadMode,
    ) -> Self {
        Self {
            cap,
            namespace: namespace.into(),
            freshness,
            mode,
        }
    }

    /// An attenuated copy under `narrowing`.
    ///
    /// # Errors
    ///
    /// [`TermsAttenuateError`] when any requested field is wider than
    /// this capability's own.
    pub fn attenuate(&self, narrowing: Narrowing) -> Result<Self, TermsAttenuateError> {
        let cap = match narrowing.expires_at {
            Some(expires_at) => self
                .cap
                .attenuate(expires_at)
                .map_err(TermsAttenuateError::Expiry)?,
            None => self.cap,
        };
        let freshness = narrowing.freshness.unwrap_or(self.freshness);
        if !freshness_narrows(freshness, self.freshness) {
            return Err(TermsAttenuateError::LooserFreshness {
                parent: self.freshness,
                requested: freshness,
            });
        }
        let mode = narrowing.mode.unwrap_or(self.mode);
        if !self.mode.covers(mode) {
            return Err(TermsAttenuateError::WiderMode);
        }
        Ok(Self {
            cap,
            namespace: self.namespace.clone(),
            freshness,
            mode,
        })
    }
}

/// A served read: the page, the position it was served at, and whether
/// the result is complete.
#[derive(Debug)]
pub struct ServedRead {
    /// The page the engine returned.
    pub page: QueryPage,
    /// The namespace position the page was served at.
    pub position: PositionToken,
    /// True only on the last page of a fully evaluated result.
    pub complete: bool,
}

/// Why a read under terms was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermsServeError {
    /// The cap itself refused: expired, another query, another frontier
    /// or an engine error.
    Cap(ServeError),
    /// A live read was requested under a one-shot grant.
    LiveNotGranted,
    /// The policy view is for another namespace than the cap's.
    ViewNamespace {
        /// The namespace the cap reads.
        cap: String,
        /// The namespace the view describes.
        view: String,
    },
    /// The freshness contract refused the read.
    Freshness(FreshnessRefusal),
}

impl fmt::Display for TermsServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cap(error) => write!(f, "{error}"),
            Self::LiveNotGranted => write!(f, "this capability grants a one-shot read only"),
            Self::ViewNamespace { cap, view } => write!(
                f,
                "the capability reads namespace {cap} but the policy view is for {view}"
            ),
            Self::Freshness(refusal) => write!(f, "read refused for freshness: {refusal:?}"),
        }
    }
}

impl std::error::Error for TermsServeError {}

/// What a read under terms is checked against.
#[derive(Debug, Clone, Copy)]
pub struct ReadContext<'a> {
    /// The host's view of the namespace's policy.
    pub view: &'a PolicyView,
    /// The position the caller last saw, if any.
    pub presented: Option<&'a PositionToken>,
    /// The mode the caller asks for.
    pub requested: ReadMode,
    /// Now, in unix seconds, for the cap's expiry.
    pub now_secs: u64,
    /// Now, in milliseconds, for the freshness contract.
    pub now_ms: u64,
}

/// Serve `query` under `terms`. The checks run before the engine, in
/// this order: expiry, mode, namespace, freshness; then the cap's own
/// digest and frontier checks and the read.
///
/// # Errors
///
/// [`TermsServeError`] naming the first check that failed.
pub fn serve_terms(
    terms: &QueryCapTerms,
    query: &Query,
    snapshot: &Snapshot,
    profile: &Profile,
    context: ReadContext<'_>,
) -> Result<ServedRead, TermsServeError> {
    if terms.cap.is_expired(context.now_secs) {
        return Err(TermsServeError::Cap(ServeError::Expired));
    }
    if !terms.mode.covers(context.requested) {
        return Err(TermsServeError::LiveNotGranted);
    }
    if context.view.namespace != terms.namespace {
        return Err(TermsServeError::ViewNamespace {
            cap: terms.namespace.clone(),
            view: context.view.namespace.clone(),
        });
    }
    let position = match check_read(
        terms.freshness,
        context.view,
        context.presented,
        context.now_ms,
    ) {
        FreshnessVerdict::Serve(position) => position,
        FreshnessVerdict::Refuse(refusal) => return Err(TermsServeError::Freshness(refusal)),
    };
    let page = serve(&terms.cap, query, snapshot, profile, context.now_secs)
        .map_err(TermsServeError::Cap)?;
    let complete = page.complete;
    Ok(ServedRead {
        page,
        position,
        complete,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use id_core::graph::query::{StoredAssertion, TermPattern, TriplePattern, Variable};
    use id_core::graph::term::{Term, Triple};
    use id_core::id_shape::{ContentId, HashProfile};
    use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};

    use super::*;

    fn graph(n: u8) -> LogicalGraphId {
        LogicalGraphId::new([n; 32])
    }

    fn snapshot() -> Snapshot {
        let assertion = |graph_id: u8, record_id: u8| StoredAssertion {
            record: EnvelopeId::from_content_id(ContentId::new(
                HashProfile::RawBlake3_256,
                [record_id; 32],
            )),
            index: 0,
            graph: graph(graph_id),
            triple: Triple::new(
                Term::typed(1, vec![10]),
                Term::typed(2, vec![20]),
                Term::typed(3, vec![30]),
            ),
            source_record: None,
        };
        Snapshot::new(vec![assertion(7, 1), assertion(8, 2)])
    }

    fn query() -> Query {
        let s = Variable::new("s").unwrap();
        Query {
            patterns: vec![TriplePattern {
                graph: Some(graph(7)),
                subject: Some(TermPattern::Var(s.clone())),
                predicate: None,
                object: None,
            }],
            projection: vec![s],
            limit: None,
            cursor: None,
        }
    }

    fn terms(freshness: FreshnessContract, mode: ReadMode) -> (QueryCapTerms, Snapshot, Query) {
        let snapshot = snapshot();
        let query = query();
        let cap = QueryCap::issue_for_snapshot(graph(7), &query, &snapshot, 1_000);
        (
            QueryCapTerms::new(cap, "notes", freshness, mode),
            snapshot,
            query,
        )
    }

    fn view(revision: u64, seq: u64, confirmed_at_ms: Option<u64>) -> PolicyView {
        PolicyView {
            namespace: "notes".into(),
            policy_revision: revision,
            journal_seq: seq,
            confirmed_at_ms,
        }
    }

    fn context<'a>(
        view: &'a PolicyView,
        presented: Option<&'a PositionToken>,
        requested: ReadMode,
    ) -> ReadContext<'a> {
        ReadContext {
            view,
            presented,
            requested,
            now_secs: 500,
            now_ms: 10_000,
        }
    }

    #[test]
    fn a_served_read_names_its_position_and_completeness() {
        let (terms, snapshot, query) = terms(FreshnessContract::ServeAndName, ReadMode::OneShot);
        let view = view(4, 40, None);
        let served = serve_terms(
            &terms,
            &query,
            &snapshot,
            &Profile::INITIAL,
            context(&view, None, ReadMode::OneShot),
        )
        .unwrap();
        assert_eq!(served.page.rows.len(), 1);
        assert!(served.complete);
        assert_eq!(served.position, view.position());
    }

    #[test]
    fn a_holder_who_saw_a_revocation_is_not_served_from_an_older_view() {
        let (terms, snapshot, query) = terms(FreshnessContract::ServeAndName, ReadMode::OneShot);
        let seen = PositionToken {
            namespace: "notes".into(),
            policy_revision: 5,
            journal_seq: 41,
        };
        let stale = view(4, 40, None);
        let refused = serve_terms(
            &terms,
            &query,
            &snapshot,
            &Profile::INITIAL,
            context(&stale, Some(&seen), ReadMode::OneShot),
        )
        .unwrap_err();
        assert!(matches!(
            refused,
            TermsServeError::Freshness(FreshnessRefusal::BehindToken { .. })
        ));
        let current = view(5, 41, None);
        serve_terms(
            &terms,
            &query,
            &snapshot,
            &Profile::INITIAL,
            context(&current, Some(&seen), ReadMode::OneShot),
        )
        .unwrap();
    }

    #[test]
    fn a_fresh_proof_contract_refuses_an_old_confirmation() {
        let contract = FreshnessContract::RequireFreshProof { max_age_ms: 1_000 };
        let (terms, snapshot, query) = terms(contract, ReadMode::OneShot);
        let old = view(4, 40, Some(8_000));
        assert_eq!(
            serve_terms(
                &terms,
                &query,
                &snapshot,
                &Profile::INITIAL,
                context(&old, None, ReadMode::OneShot),
            )
            .unwrap_err(),
            TermsServeError::Freshness(FreshnessRefusal::StaleProof {
                age_ms: Some(2_000),
                max_age_ms: 1_000,
            })
        );
        let fresh = view(4, 40, Some(9_500));
        serve_terms(
            &terms,
            &query,
            &snapshot,
            &Profile::INITIAL,
            context(&fresh, None, ReadMode::OneShot),
        )
        .unwrap();
    }

    #[test]
    fn mode_namespace_and_expiry_are_checked_before_the_read() {
        let (terms, snapshot, query) = terms(FreshnessContract::ServeAndName, ReadMode::OneShot);
        let view = view(1, 1, None);
        assert_eq!(
            serve_terms(
                &terms,
                &query,
                &snapshot,
                &Profile::INITIAL,
                context(&view, None, ReadMode::Live),
            )
            .unwrap_err(),
            TermsServeError::LiveNotGranted
        );
        let other = PolicyView {
            namespace: "mail".into(),
            ..view
        };
        assert_eq!(
            serve_terms(
                &terms,
                &query,
                &snapshot,
                &Profile::INITIAL,
                context(&other, None, ReadMode::OneShot),
            )
            .unwrap_err(),
            TermsServeError::ViewNamespace {
                cap: "notes".into(),
                view: "mail".into(),
            }
        );
        let mut late = context(&other, None, ReadMode::Live);
        late.now_secs = 1_000;
        assert_eq!(
            serve_terms(&terms, &query, &snapshot, &Profile::INITIAL, late).unwrap_err(),
            TermsServeError::Cap(ServeError::Expired)
        );
    }

    #[test]
    fn attenuation_only_narrows() {
        let (live, _, _) = terms(
            FreshnessContract::RequireFreshProof { max_age_ms: 5_000 },
            ReadMode::Live,
        );
        let narrow = live
            .attenuate(Narrowing {
                expires_at: Some(900),
                freshness: Some(FreshnessContract::RequireFreshProof { max_age_ms: 1_000 }),
                mode: Some(ReadMode::OneShot),
            })
            .unwrap();
        assert_eq!(narrow.cap.expires_at, 900);
        assert_eq!(narrow.mode, ReadMode::OneShot);
        assert_eq!(
            narrow
                .attenuate(Narrowing {
                    mode: Some(ReadMode::Live),
                    ..Narrowing::default()
                })
                .unwrap_err(),
            TermsAttenuateError::WiderMode
        );
        assert!(matches!(
            narrow
                .attenuate(Narrowing {
                    freshness: Some(FreshnessContract::ServeAndName),
                    ..Narrowing::default()
                })
                .unwrap_err(),
            TermsAttenuateError::LooserFreshness { .. }
        ));
        assert!(matches!(
            narrow
                .attenuate(Narrowing {
                    expires_at: Some(950),
                    ..Narrowing::default()
                })
                .unwrap_err(),
            TermsAttenuateError::Expiry(_)
        ));
        assert_eq!(live.attenuate(Narrowing::default()).unwrap(), live);
    }

    #[test]
    fn freshness_order_is_a_partial_order_on_strictness() {
        let serve = FreshnessContract::ServeAndName;
        let tight = FreshnessContract::RequireFreshProof { max_age_ms: 10 };
        let loose = FreshnessContract::RequireFreshProof { max_age_ms: 100 };
        assert!(freshness_narrows(serve, serve));
        assert!(freshness_narrows(tight, serve));
        assert!(freshness_narrows(tight, loose));
        assert!(!freshness_narrows(loose, tight));
        assert!(!freshness_narrows(serve, tight));
    }
}
