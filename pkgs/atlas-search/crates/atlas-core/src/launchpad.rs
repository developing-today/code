//! The Launchpad per-user ceiling (#30921): a policy over Atlas's
//! built-in classification that restricts one signed-in user's
//! search to public GitHub data, ID-graph internal data, and the
//! user's own data — and nothing else.
//!
//! Design: `doc/2026-12-24T17-33-20Z_design_pm-unified-search/
//! supplements/launchpad-atlas-ceiling.md`. Drew's ruling
//! (2026-12-24): the filter is built ON the built-in
//! classification (the sensitivity ladder, the exclusion
//! disposition, the store/tier model, the manifest dimension
//! system), expanded where it has a gap — it invents no parallel
//! tagging scheme. The one gap is ownership, filled by the
//! `owner` manifest dimension below (#30923).
//!
//! Enforcement lives in [`crate::search`]'s output boundary (the
//! disclosure pass, #12404): when a search carries a
//! [`LaunchpadScope`], every candidate must satisfy
//! [`LaunchpadScope::admits`] before it may render, be cached, or
//! be paged — the same boundary every disclosure context already
//! enforces at, so cached payloads inherit the filter.

use crate::classification::EffectiveClassification;
use crate::disclosure::chunk_classification;
use crate::filters::Sensitivity;
use crate::manifest::{Dimension, Semantics, Shape};
use crate::types::ChunkDetail;

/// The ownership dimension's name (#30923): a manifest
/// `generic_list` dimension, `exact` semantics, stamped per
/// session into `generic_labels` at ingest (the ID leg stamps the
/// event author's graph key; the GitHub legs stamp the author's
/// login; a leg that cannot attribute an owner stamps nothing).
///
/// The name is reserved here, in code, so no store manifest can
/// give it a second meaning — the same reason shapes are a code
/// change (see [`crate::manifest::Shape`]). A session with no
/// `owner` stamp is ownerless: it is never any user's own data.
pub const OWNER_DIMENSION: &str = "owner";

/// The `owner` dimension's declaration, for store manifests and
/// validators: `generic_list` shape (its binding is the generic
/// label store), `exact` match semantics.
pub fn owner_dimension() -> Dimension {
    Dimension {
        name: OWNER_DIMENSION.to_string(),
        shape: Shape::GenericList,
        semantics: Semantics::Exact,
        label_column: None,
    }
}

/// Where a chunk's content came from, as a classification class —
/// derived only from built-in signals (the shard's `source_unit`
/// provenance, the session's stamped `client` / `kind` labels).
/// An unrecognized source is [`SourceClass::Other`], which admits
/// nothing on its own: unknown is not public, and untiered is not
/// a class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceClass {
    /// Public GitHub data (the GitHub ingest legs' stores).
    Github,
    /// Internal data from the ID graph (the ID leg's stores).
    Graph,
    /// Anything else, including unattributed and conflicting
    /// signals. Fail closed.
    Other,
}

/// One signal's class claim: `github…` names the GitHub legs and
/// their units (`github`, `github-comments`, `github_objects`,
/// the `atlas-github-comments` writer's units); `id` / `id-…` /
/// `id_…` names the ID leg and its projection. Anything else
/// claims nothing.
fn signal_class(signal: &str) -> Option<SourceClass> {
    let s = signal.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if s == "github" || s.starts_with("github-") || s.starts_with("github_") {
        return Some(SourceClass::Github);
    }
    if s == "id" || s.starts_with("id-") || s.starts_with("id_") {
        return Some(SourceClass::Graph);
    }
    None
}

/// Derive a candidate's source class from its built-in signals:
/// the shard provenance (`source_unit`) first, then the session's
/// `client`, then its label `kind`. Conflicting claims resolve to
/// [`SourceClass::Other`] — a chunk two sources claim is
/// attributed to neither.
pub fn source_class(
    source_unit: Option<&str>,
    client: Option<&str>,
    kind: Option<&str>,
) -> SourceClass {
    let mut claimed: Option<SourceClass> = None;
    for signal in [source_unit, client, kind].into_iter().flatten() {
        if let Some(class) = signal_class(signal) {
            match claimed {
                None => claimed = Some(class),
                Some(existing) if existing == class => {}
                Some(_) => return SourceClass::Other,
            }
        }
    }
    claimed.unwrap_or(SourceClass::Other)
}

/// A graph identity's shape: the ID author key (lowercase hex) or
/// a GitHub login — bounded, no whitespace or separators that
/// could smuggle structure into keys, logs, or SQL. The same
/// defensive shape as a corpus id, widened with `:` for namespaced
/// identities.
fn valid_identity(user: &str) -> bool {
    !user.is_empty()
        && user.len() <= 128
        && user
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

/// One Launchpad search's scope: the signed-in user whose ceiling
/// the search runs under. Constructed only from a validated
/// identity; a request that cannot name its user cannot be
/// scoped, and an unscoped Launchpad search does not exist.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LaunchpadScope {
    user: String,
}

impl LaunchpadScope {
    /// Build a scope for a graph identity, or `None` when the
    /// identity is not well-formed (callers refuse the request —
    /// never search unscoped, never guess).
    pub fn new(user: impl Into<String>) -> Option<LaunchpadScope> {
        let user = user.into();
        if valid_identity(&user) {
            Some(LaunchpadScope { user })
        } else {
            None
        }
    }

    /// The scoped user's graph identity.
    pub fn user(&self) -> &str {
        &self.user
    }

    /// Whether this scope admits a chunk with these classification
    /// facts. The whole policy, in one place:
    ///
    /// - excluded content is never admitted (every context's rule);
    /// - `sensitive` is never admitted (the secret tier, however
    ///   it reached the pool — mis-tiered or stale alike);
    /// - public-github: GitHub source at `public`;
    /// - graph-internal: graph source at `internal` or below;
    /// - own: the requester is a stamped owner, at `private` or
    ///   below.
    ///
    /// Anything else — another user's private content, an
    /// unstamped chunk claimed as own data, an unknown source at
    /// any sensitivity above the own rule — is not admitted.
    pub fn admits(&self, facts: &CandidateFacts) -> bool {
        if facts.excluded || facts.sensitivity == Sensitivity::Sensitive {
            return false;
        }
        let by_source = match facts.source {
            SourceClass::Github => facts.sensitivity == Sensitivity::Public,
            SourceClass::Graph => facts.sensitivity <= Sensitivity::Internal,
            SourceClass::Other => false,
        };
        let by_owner = facts.sensitivity <= Sensitivity::Private
            && facts.owners.iter().any(|o| o == &self.user);
        by_source || by_owner
    }

    /// The envelope's filter summary for a scoped search: the
    /// scope is always stated on its answer, never silent.
    pub fn describe(&self) -> serde_json::Value {
        serde_json::json!({
            "user": self.user,
            "classes": ["public-github", "graph-internal", "own"],
            "owner_dimension": OWNER_DIMENSION,
        })
    }
}

/// The classification facts the boundary holds for one candidate:
/// its effective classification (sensitivity + exclusion, resolved
/// fail-closed by [`chunk_classification`]), its source class, and
/// its stamped owners.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateFacts {
    pub sensitivity: Sensitivity,
    pub excluded: bool,
    pub source: SourceClass,
    pub owners: Vec<String>,
}

impl CandidateFacts {
    /// Build the facts for one detail row: classification from
    /// the row's effective sensitivity label (missing/unknown →
    /// `sensitive`, via [`chunk_classification`]), source class
    /// from the row's provenance signals, owners as read from the
    /// generic label store (empty when the store is unstamped or
    /// the backend cannot read it — ownerless, fail closed).
    pub fn from_detail(
        detail: &ChunkDetail,
        source_unit: Option<&str>,
        owners: Vec<String>,
    ) -> CandidateFacts {
        let class: EffectiveClassification =
            chunk_classification(detail.eff_sensitivity.as_deref());
        CandidateFacts {
            sensitivity: class.sensitivity,
            excluded: class.is_excluded(),
            source: source_class(
                source_unit,
                detail.s_client.as_deref(),
                detail.l_kind.as_deref(),
            ),
            owners,
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{CandidateFacts, LaunchpadScope, SourceClass, source_class};
    use crate::filters::Sensitivity;

    const ALICE: &str = "a11ce000000000000000000000000000000000000000000000000000000000";
    const BOB: &str = "b0b0000000000000000000000000000000000000000000000000000000000000";

    fn scope() -> LaunchpadScope {
        LaunchpadScope::new(ALICE).expect("alice is a well-formed identity")
    }

    fn facts(sensitivity: Sensitivity, source: SourceClass, owners: &[&str]) -> CandidateFacts {
        CandidateFacts {
            sensitivity,
            excluded: false,
            source: source,
            owners: owners.iter().map(|s| s.to_string()).collect(),
        }
    }

    #[test]
    fn identity_shape_is_bounded() {
        assert!(LaunchpadScope::new(ALICE).is_some());
        assert!(LaunchpadScope::new("dezren39").is_some());
        assert!(LaunchpadScope::new("").is_none());
        assert!(LaunchpadScope::new("a b").is_none());
        assert!(LaunchpadScope::new("a/b").is_none());
        assert!(LaunchpadScope::new("x".repeat(129)).is_none());
    }

    #[test]
    fn source_class_derivation() {
        // Oracle: the design supplement's derivation table —
        // provenance first, then client, then kind; conflicts and
        // unknowns are no class.
        assert_eq!(
            source_class(Some("github-comments"), None, None),
            SourceClass::Github
        );
        assert_eq!(source_class(Some("id"), None, None), SourceClass::Graph);
        assert_eq!(
            source_class(None, Some("github_objects"), None),
            SourceClass::Github
        );
        assert_eq!(source_class(None, None, Some("id-leg")), SourceClass::Graph);
        assert_eq!(
            source_class(Some("github"), Some("id"), None),
            SourceClass::Other
        );
        assert_eq!(
            source_class(Some("work-engineering"), None, None),
            SourceClass::Other
        );
        assert_eq!(source_class(None, None, None), SourceClass::Other);
        assert_eq!(source_class(Some(""), Some("  "), None), SourceClass::Other);
    }

    #[test]
    fn the_three_classes_admit() {
        let s = scope();
        // (a) public GitHub data.
        assert!(s.admits(&facts(Sensitivity::Public, SourceClass::Github, &[])));
        // (b) internal data from the graph (any author's — the
        // class is the graph's internal data, not the user's).
        assert!(s.admits(&facts(Sensitivity::Internal, SourceClass::Graph, &[BOB])));
        assert!(s.admits(&facts(Sensitivity::Public, SourceClass::Graph, &[])));
        // (c) the user's own data, up to private.
        assert!(s.admits(&facts(Sensitivity::Private, SourceClass::Other, &[ALICE])));
        assert!(s.admits(&facts(
            Sensitivity::Internal,
            SourceClass::Other,
            &[ALICE, BOB]
        )));
    }

    #[test]
    fn negative_cases_withhold() {
        let s = scope();
        // Another user's private content, in any source.
        assert!(!s.admits(&facts(Sensitivity::Private, SourceClass::Graph, &[BOB])));
        assert!(!s.admits(&facts(Sensitivity::Private, SourceClass::Other, &[BOB])));
        assert!(!s.admits(&facts(Sensitivity::Private, SourceClass::Other, &[])));
        // The secret tier, however it is dressed.
        assert!(!s.admits(&facts(
            Sensitivity::Sensitive,
            SourceClass::Github,
            &[ALICE]
        )));
        assert!(!s.admits(&facts(Sensitivity::Sensitive, SourceClass::Other, &[ALICE])));
        // GitHub data that is not public is not public data.
        assert!(!s.admits(&facts(Sensitivity::Internal, SourceClass::Github, &[])));
        assert!(!s.admits(&facts(Sensitivity::Private, SourceClass::Github, &[])));
        // Graph data above internal is not graph-internal.
        assert!(!s.admits(&facts(Sensitivity::Private, SourceClass::Graph, &[])));
        // Unknown source, no owner stamp: nothing admits it.
        assert!(!s.admits(&facts(Sensitivity::Public, SourceClass::Other, &[])));
        assert!(!s.admits(&facts(Sensitivity::Internal, SourceClass::Other, &[])));
        // Excluded content is ineligible even for its owner.
        let mut excluded = facts(Sensitivity::Public, SourceClass::Github, &[ALICE]);
        excluded.excluded = true;
        assert!(!s.admits(&excluded));
    }

    fn sensitivity_strategy() -> impl Strategy<Value = Sensitivity> {
        prop_oneof![
            Just(Sensitivity::Public),
            Just(Sensitivity::Internal),
            Just(Sensitivity::Private),
            Just(Sensitivity::Sensitive),
        ]
    }

    fn source_strategy() -> impl Strategy<Value = SourceClass> {
        prop_oneof![
            Just(SourceClass::Github),
            Just(SourceClass::Graph),
            Just(SourceClass::Other),
        ]
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// Oracle: the design supplement's predicate, restated —
        /// admission is exactly the union of the three classes,
        /// minus exclusion and the secret tier.
        #[test]
        fn admits_is_exactly_the_spec_union(
            sensitivity in sensitivity_strategy(),
            source in source_strategy(),
            excluded in any::<bool>(),
            owner_flags in prop::collection::vec(any::<bool>(), 0..3),
        ) {
            let owners: Vec<String> = owner_flags
                .iter()
                .map(|mine| if *mine { ALICE.to_string() } else { BOB.to_string() })
                .collect();
            let f = CandidateFacts { sensitivity, excluded, source, owners };
            let by_source = match source {
                SourceClass::Github => sensitivity == Sensitivity::Public,
                SourceClass::Graph => sensitivity <= Sensitivity::Internal,
                SourceClass::Other => false,
            };
            let by_owner = sensitivity <= Sensitivity::Private
                && f.owners.iter().any(|o| o == ALICE);
            let expected = !excluded && sensitivity != Sensitivity::Sensitive && (by_source || by_owner);
            prop_assert_eq!(scope().admits(&f), expected);
        }

        /// The spec's hard edges, as invariants over all inputs:
        /// never sensitive, never excluded, never another user's
        /// private content.
        #[test]
        fn hard_edges_hold_for_all_inputs(
            sensitivity in sensitivity_strategy(),
            source in source_strategy(),
            excluded in any::<bool>(),
            owners in prop::collection::vec(prop_oneof![Just(ALICE.to_string()), Just(BOB.to_string())], 0..3),
        ) {
            let f = CandidateFacts { sensitivity, excluded, source, owners: owners.clone() };
            let admitted = scope().admits(&f);
            if admitted {
                prop_assert!(!excluded);
                prop_assert_ne!(sensitivity, Sensitivity::Sensitive);
                if sensitivity == Sensitivity::Private {
                    prop_assert!(owners.iter().any(|o| o == ALICE));
                }
            }
        }
    }
}
