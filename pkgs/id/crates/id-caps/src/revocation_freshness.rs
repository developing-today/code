//! Per-namespace revocation-freshness contracts for graph reads
//! (#23396, `IDEA-0503`; research: `book/research/research-graph-access.md`,
//! Track C).
//!
//! Zanzibar lets a read say which policy view it was checked against
//! (a "zookie"), but it assumes one global sequencer. An `id` peer that
//! is offline, or that only syncs with some peers, cannot attest to
//! global revocation freshness. So each namespace declares how stale a
//! policy view may be when a read is served:
//!
//! - **Serve and name** (the default): serve with the policy view the
//!   peer has, and return a [`ReadPosition`] that names it. This is the
//!   honest offline read: the caller sees exactly which revocations the
//!   answer accounts for.
//! - **Fail closed**: a namespace whose profile demands a newer policy
//!   proof sets a maximum age for the last confirmation of the policy
//!   view, a required policy frontier (for example the position of a
//!   revocation the namespace knows was issued), or both. A read whose
//!   policy view does not meet the contract is refused with a
//!   [`FreshnessRefusal`] that says what is missing.
//!
//! The policy view's position is a [`Frontier`] from
//! [`id_core::freshness`] over the policy inputs the peer has applied
//! (revocation journals, role configuration lists). Frontiers form a
//! partial order: a required mark that the peer's mark cannot be
//! compared with (diverged history, a changed input kind) is refused,
//! never guessed.
//!
//! This module is pure logic: no clock, no store, no I/O. The caller
//! supplies `now` and the position it has.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fmt;

use id_core::freshness::{Frontier, InputFrontier, InputId};

/// What a namespace demands of the policy view before a read is served.
///
/// The default contract demands nothing: serve and name the position.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FreshnessContract {
    max_age_secs: Option<u64>,
    required: Option<Frontier>,
}

impl FreshnessContract {
    /// Serve with whatever policy view the peer has and name it.
    #[must_use]
    pub fn serve_and_name() -> Self {
        Self::default()
    }

    /// Fail closed unless the policy view was confirmed against its
    /// source within `max_age_secs` of the read.
    #[must_use]
    pub fn max_age(max_age_secs: u64) -> Self {
        Self {
            max_age_secs: Some(max_age_secs),
            required: None,
        }
    }

    /// Fail closed unless the policy view has applied every input of
    /// `required` at or beyond its mark.
    #[must_use]
    pub fn at_least(required: Frontier) -> Self {
        Self {
            max_age_secs: None,
            required: Some(required),
        }
    }

    /// This contract with a maximum confirmation age added (or
    /// replaced).
    #[must_use]
    pub fn with_max_age(mut self, max_age_secs: u64) -> Self {
        self.max_age_secs = Some(max_age_secs);
        self
    }

    /// This contract with a required policy frontier added (or
    /// replaced).
    #[must_use]
    pub fn with_required(mut self, required: Frontier) -> Self {
        self.required = Some(required);
        self
    }

    /// The maximum confirmation age, if the contract sets one.
    #[must_use]
    pub const fn max_age_secs(&self) -> Option<u64> {
        self.max_age_secs
    }

    /// The required policy frontier, if the contract sets one.
    #[must_use]
    pub const fn required(&self) -> Option<&Frontier> {
        self.required.as_ref()
    }

    /// Whether the contract can refuse a read (it demands an age or a
    /// frontier). A serve-and-name contract never refuses.
    #[must_use]
    pub const fn is_fail_closed(&self) -> bool {
        self.max_age_secs.is_some() || self.required.is_some()
    }

    /// A stable label for the contract kind: `serve-and-name`,
    /// `max-age`, `at-least` or `max-age+at-least`.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match (self.max_age_secs.is_some(), self.required.is_some()) {
            (false, false) => "serve-and-name",
            (true, false) => "max-age",
            (false, true) => "at-least",
            (true, true) => "max-age+at-least",
        }
    }

    /// The stricter of two contracts: the smaller maximum age, and the
    /// union of required frontiers with the greater mark per input.
    /// A namespace declaration composed with a high-assurance profile
    /// uses this so neither can loosen the other.
    ///
    /// # Errors
    ///
    /// [`ContractConflict`] when both contracts require the same input
    /// at marks that cannot be compared, so no single mark satisfies
    /// both.
    pub fn stricter_of(&self, other: &Self) -> Result<Self, ContractConflict> {
        let max_age_secs = match (self.max_age_secs, other.max_age_secs) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let required = match (&self.required, &other.required) {
            (Some(a), Some(b)) => Some(join_required(a, b)?),
            (a, b) => a.clone().or_else(|| b.clone()),
        };
        Ok(Self {
            max_age_secs,
            required,
        })
    }
}

/// Merge two required frontiers, keeping the greater mark per input.
fn join_required(a: &Frontier, b: &Frontier) -> Result<Frontier, ContractConflict> {
    let mut joined = a.clone();
    for (input, mark) in b.iter() {
        match joined.get(input) {
            None => {
                joined.insert(input.clone(), *mark);
            }
            Some(existing) => match existing.compare(mark) {
                Some(Ordering::Less) => {
                    joined.insert(input.clone(), *mark);
                }
                Some(Ordering::Equal | Ordering::Greater) => {}
                None => {
                    return Err(ContractConflict {
                        input: input.clone(),
                    });
                }
            },
        }
    }
    Ok(joined)
}

/// Two contracts require one input at incomparable marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContractConflict {
    /// The input whose required marks cannot be compared.
    pub input: InputId,
}

impl fmt::Display for ContractConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "contracts require policy input {} at incomparable marks",
            self.input
        )
    }
}

impl std::error::Error for ContractConflict {}

/// The contracts of every namespace a peer serves. A namespace with no
/// declaration gets the default contract, which is serve-and-name
/// unless the peer sets a stricter default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamespaceContracts {
    default: FreshnessContract,
    by_namespace: BTreeMap<String, FreshnessContract>,
}

impl NamespaceContracts {
    /// Contracts with the serve-and-name default and no declarations.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Contracts whose undeclared namespaces get `default`.
    #[must_use]
    pub fn with_default(default: FreshnessContract) -> Self {
        Self {
            default,
            by_namespace: BTreeMap::new(),
        }
    }

    /// Declare `namespace`'s contract, replacing any earlier one;
    /// returns the replaced contract.
    pub fn declare(
        &mut self,
        namespace: impl Into<String>,
        contract: FreshnessContract,
    ) -> Option<FreshnessContract> {
        self.by_namespace.insert(namespace.into(), contract)
    }

    /// The contract that governs reads in `namespace`.
    #[must_use]
    pub fn contract_for(&self, namespace: &str) -> &FreshnessContract {
        self.by_namespace.get(namespace).unwrap_or(&self.default)
    }

    /// The default contract applied to undeclared namespaces.
    #[must_use]
    pub const fn default_contract(&self) -> &FreshnessContract {
        &self.default
    }

    /// Number of namespaces with an explicit contract declaration.
    #[must_use]
    pub fn declared_count(&self) -> usize {
        self.by_namespace.len()
    }

    /// Whether `namespace` has an explicit contract declaration.
    #[must_use]
    pub fn is_declared(&self, namespace: &str) -> bool {
        self.by_namespace.contains_key(namespace)
    }

    /// Remove an explicit declaration so `namespace` falls back to the default.
    pub fn undeclare(&mut self, namespace: &str) -> Option<FreshnessContract> {
        self.by_namespace.remove(namespace)
    }

    /// Decide whether a read in `namespace` may be served with the
    /// policy view at `position`, at time `now` (unix seconds).
    #[must_use]
    pub fn decide(
        &self,
        namespace: &str,
        position: &PolicyPosition,
        now: u64,
    ) -> FreshnessDecision {
        decide(namespace, self.contract_for(namespace), position, now)
    }
}

/// Where the reader's policy view stands: the policy inputs it has
/// applied, and when it last confirmed that view against the source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PolicyPosition {
    frontier: Frontier,
    confirmed_at: Option<u64>,
}

impl PolicyPosition {
    /// A position at `frontier` that has never been confirmed against
    /// the source (for example, a view that only arrived by sync).
    #[must_use]
    pub const fn unconfirmed(frontier: Frontier) -> Self {
        Self {
            frontier,
            confirmed_at: None,
        }
    }

    /// A position at `frontier` last confirmed at `confirmed_at`
    /// (unix seconds).
    #[must_use]
    pub const fn confirmed(frontier: Frontier, confirmed_at: u64) -> Self {
        Self {
            frontier,
            confirmed_at: Some(confirmed_at),
        }
    }

    /// The applied policy frontier.
    #[must_use]
    pub const fn frontier(&self) -> &Frontier {
        &self.frontier
    }

    /// When the view was last confirmed, if ever.
    #[must_use]
    pub const fn confirmed_at(&self) -> Option<u64> {
        self.confirmed_at
    }
}

/// The position token returned with a served read: which namespace,
/// which contract, and which policy view the answer was checked
/// against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadPosition {
    /// The namespace the read was in.
    pub namespace: String,
    /// The contract label the read was served under.
    pub contract: &'static str,
    /// The policy frontier the read was checked against.
    pub policy_frontier: Frontier,
    /// When that view was last confirmed, if ever.
    pub confirmed_at: Option<u64>,
    /// Seconds between that confirmation and the read, if confirmed.
    pub age_secs: Option<u64>,
}

impl ReadPosition {
    /// A one-line statement of the position for a user-visible read,
    /// such as `policy view revocations=relation:42, confirmed 30s
    /// before the read (serve-and-name)`.
    #[must_use]
    pub fn describe(&self) -> String {
        let marks = describe_frontier(&self.policy_frontier);
        let when = self.age_secs.map_or_else(
            || "never confirmed".to_owned(),
            |age| format!("confirmed {age}s before the read"),
        );
        format!("policy view {marks}, {when} ({})", self.contract)
    }
}

fn describe_frontier(frontier: &Frontier) -> String {
    if frontier.is_empty() {
        return "with no policy inputs".to_owned();
    }
    frontier
        .iter()
        .map(|(input, mark)| match mark {
            InputFrontier::List {
                head_seq,
                tombstone_revision,
            } => format!("{input}=list:{head_seq}/{tombstone_revision}"),
            InputFrontier::Relation { checkpoint } => format!("{input}=relation:{checkpoint}"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Why a read was refused under a fail-closed contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreshnessRefusal {
    /// The contract sets a maximum age, but the policy view was never
    /// confirmed against its source.
    NeverConfirmed,
    /// The policy view was confirmed too long ago.
    Stale {
        /// Seconds since the last confirmation.
        age_secs: u64,
        /// The contract's maximum.
        max_age_secs: u64,
    },
    /// The recorded confirmation is later than the read's own clock, so
    /// its age cannot be trusted.
    ConfirmedInFuture {
        /// The recorded confirmation time.
        confirmed_at: u64,
        /// The read's clock.
        now: u64,
    },
    /// The policy view has not applied every required input up to its
    /// required mark.
    Behind {
        /// Required inputs the view does not cover at all.
        missing: Vec<InputId>,
        /// Required inputs the view covers below the required mark.
        lagging: Vec<InputId>,
    },
    /// A required input's mark cannot be compared with the view's mark
    /// (diverged history, or the input changed kind).
    Diverged {
        /// The inputs that cannot be compared.
        inputs: Vec<InputId>,
    },
}

impl FreshnessRefusal {
    /// A stable machine code for the refusal.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NeverConfirmed => "policy_view_never_confirmed",
            Self::Stale { .. } => "policy_view_stale",
            Self::ConfirmedInFuture { .. } => "policy_view_confirmed_in_future",
            Self::Behind { .. } => "policy_view_behind_required",
            Self::Diverged { .. } => "policy_view_diverged",
        }
    }

    /// Whether the refusal is due to confirmation age or clock skew.
    #[must_use]
    pub const fn is_temporal(&self) -> bool {
        matches!(
            self,
            Self::NeverConfirmed | Self::Stale { .. } | Self::ConfirmedInFuture { .. }
        )
    }

    /// Whether the refusal is due to a lagging, missing, or diverged frontier.
    #[must_use]
    pub const fn is_frontier_mismatch(&self) -> bool {
        matches!(self, Self::Behind { .. } | Self::Diverged { .. })
    }
}

fn join_inputs(inputs: &[InputId]) -> String {
    inputs
        .iter()
        .map(InputId::as_str)
        .collect::<Vec<_>>()
        .join(", ")
}

impl fmt::Display for FreshnessRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeverConfirmed => write!(
                f,
                "this namespace needs a confirmed policy view, and this one was never confirmed"
            ),
            Self::Stale {
                age_secs,
                max_age_secs,
            } => write!(
                f,
                "the policy view was confirmed {age_secs}s ago; this namespace allows at most {max_age_secs}s"
            ),
            Self::ConfirmedInFuture { confirmed_at, now } => write!(
                f,
                "the policy view's confirmation time {confirmed_at} is after the read's clock {now}"
            ),
            Self::Behind { missing, lagging } => {
                let mut parts = Vec::new();
                if !missing.is_empty() {
                    parts.push(format!("missing {}", join_inputs(missing)));
                }
                if !lagging.is_empty() {
                    parts.push(format!("behind on {}", join_inputs(lagging)));
                }
                write!(
                    f,
                    "the policy view is older than this namespace requires: {}",
                    parts.join("; ")
                )
            }
            Self::Diverged { inputs } => write!(
                f,
                "the policy view cannot be compared with the required position on {}",
                join_inputs(inputs)
            ),
        }
    }
}

impl std::error::Error for FreshnessRefusal {}

/// The outcome of checking a read against its namespace's contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FreshnessDecision {
    /// Serve the read and return this position with it.
    Serve(ReadPosition),
    /// Refuse the read.
    Refuse(FreshnessRefusal),
}

impl FreshnessDecision {
    /// Whether the read is served.
    #[must_use]
    pub const fn is_served(&self) -> bool {
        matches!(self, Self::Serve(_))
    }

    /// Whether the read is refused.
    #[must_use]
    pub const fn is_refused(&self) -> bool {
        matches!(self, Self::Refuse(_))
    }

    /// The served [`ReadPosition`], if the read was allowed.
    #[must_use]
    pub const fn position(&self) -> Option<&ReadPosition> {
        match self {
            Self::Serve(position) => Some(position),
            Self::Refuse(_) => None,
        }
    }

    /// The [`FreshnessRefusal`], if the read was refused.
    #[must_use]
    pub const fn refusal(&self) -> Option<&FreshnessRefusal> {
        match self {
            Self::Serve(_) => None,
            Self::Refuse(refusal) => Some(refusal),
        }
    }
}

/// Check a read in `namespace` under `contract`, with the policy view
/// at `position` and the read's clock at `now` (unix seconds).
///
/// Order of checks: the required frontier first (a view that has not
/// applied a known revocation is refused however recently it was
/// confirmed), then the confirmation age.
#[must_use]
pub fn decide(
    namespace: &str,
    contract: &FreshnessContract,
    position: &PolicyPosition,
    now: u64,
) -> FreshnessDecision {
    if let Some(required) = contract.required()
        && let Err(refusal) = check_required(required, position.frontier())
    {
        return FreshnessDecision::Refuse(refusal);
    }
    let age_secs = match position.confirmed_at() {
        Some(at) if at > now => {
            if contract.max_age_secs().is_some() {
                return FreshnessDecision::Refuse(FreshnessRefusal::ConfirmedInFuture {
                    confirmed_at: at,
                    now,
                });
            }
            None
        }
        Some(at) => Some(now - at),
        None => None,
    };
    if let Some(max_age_secs) = contract.max_age_secs() {
        match age_secs {
            None => return FreshnessDecision::Refuse(FreshnessRefusal::NeverConfirmed),
            Some(age) if age > max_age_secs => {
                return FreshnessDecision::Refuse(FreshnessRefusal::Stale {
                    age_secs: age,
                    max_age_secs,
                });
            }
            Some(_) => {}
        }
    }
    FreshnessDecision::Serve(ReadPosition {
        namespace: namespace.to_owned(),
        contract: contract.label(),
        policy_frontier: position.frontier().clone(),
        confirmed_at: position.confirmed_at(),
        age_secs,
    })
}

/// Whether `have` meets `required` on every required input. Inputs
/// that `have` covers beyond `required` do not matter.
fn check_required(required: &Frontier, have: &Frontier) -> Result<(), FreshnessRefusal> {
    let mut missing = Vec::new();
    let mut lagging = Vec::new();
    let mut diverged = Vec::new();
    for (input, need) in required.iter() {
        match have.get(input) {
            None => missing.push(input.clone()),
            Some(mark) => match mark.compare(need) {
                Some(Ordering::Equal | Ordering::Greater) => {}
                Some(Ordering::Less) => lagging.push(input.clone()),
                None => diverged.push(input.clone()),
            },
        }
    }
    if !diverged.is_empty() {
        return Err(FreshnessRefusal::Diverged { inputs: diverged });
    }
    if !missing.is_empty() || !lagging.is_empty() {
        return Err(FreshnessRefusal::Behind { missing, lagging });
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn rel(name: &str, checkpoint: u64) -> (InputId, InputFrontier) {
        (InputId::new(name), InputFrontier::relation(checkpoint))
    }

    fn list(name: &str, head: u64, tomb: u64) -> (InputId, InputFrontier) {
        (InputId::new(name), InputFrontier::list(head, tomb))
    }

    fn frontier(pairs: Vec<(InputId, InputFrontier)>) -> Frontier {
        Frontier::from_inputs(pairs)
    }

    fn served(decision: FreshnessDecision) -> ReadPosition {
        match decision {
            FreshnessDecision::Serve(position) => position,
            FreshnessDecision::Refuse(refusal) => panic!("refused: {refusal}"),
        }
    }

    fn refused(decision: FreshnessDecision) -> FreshnessRefusal {
        match decision {
            FreshnessDecision::Refuse(refusal) => refusal,
            FreshnessDecision::Serve(position) => panic!("served: {}", position.describe()),
        }
    }

    #[test]
    fn undeclared_namespace_serves_and_names_an_unconfirmed_offline_view() {
        let contracts = NamespaceContracts::new();
        let position = PolicyPosition::unconfirmed(frontier(vec![rel("revocations", 7)]));
        let read = served(contracts.decide("notes", &position, 1_000));
        assert_eq!(read.namespace, "notes");
        assert_eq!(read.contract, "serve-and-name");
        assert_eq!(read.policy_frontier, *position.frontier());
        assert_eq!(read.age_secs, None);
        assert_eq!(
            read.describe(),
            "policy view revocations=relation:7, never confirmed (serve-and-name)"
        );
    }

    #[test]
    fn max_age_serves_a_recent_view_and_refuses_an_old_one() {
        let mut contracts = NamespaceContracts::new();
        contracts.declare("payroll", FreshnessContract::max_age(60));
        let view = frontier(vec![rel("revocations", 3)]);

        let fresh = PolicyPosition::confirmed(view.clone(), 1_000);
        let read = served(contracts.decide("payroll", &fresh, 1_060));
        assert_eq!(read.age_secs, Some(60));
        assert_eq!(read.contract, "max-age");

        let refusal = refused(contracts.decide("payroll", &fresh, 1_061));
        assert_eq!(
            refusal,
            FreshnessRefusal::Stale {
                age_secs: 61,
                max_age_secs: 60
            }
        );
        assert_eq!(refusal.code(), "policy_view_stale");

        let never = PolicyPosition::unconfirmed(view);
        assert_eq!(
            refused(contracts.decide("payroll", &never, 1_000)),
            FreshnessRefusal::NeverConfirmed
        );
    }

    #[test]
    fn a_confirmation_from_the_future_fails_closed_only_under_max_age() {
        let position = PolicyPosition::confirmed(frontier(vec![rel("r", 1)]), 2_000);
        let refusal = refused(decide(
            "hr",
            &FreshnessContract::max_age(600),
            &position,
            1_000,
        ));
        assert_eq!(refusal.code(), "policy_view_confirmed_in_future");

        let read = served(decide(
            "hr",
            &FreshnessContract::serve_and_name(),
            &position,
            1_000,
        ));
        assert_eq!(read.age_secs, None);
        assert_eq!(read.confirmed_at, Some(2_000));
    }

    #[test]
    fn at_least_refuses_a_view_that_has_not_applied_a_known_revocation() {
        let required = frontier(vec![rel("revocations", 10), list("roles", 4, 1)]);
        let contract = FreshnessContract::at_least(required);

        let behind = PolicyPosition::confirmed(frontier(vec![rel("revocations", 9)]), 1_000);
        let refusal = refused(decide("vault", &contract, &behind, 1_000));
        assert_eq!(
            refusal,
            FreshnessRefusal::Behind {
                missing: vec![InputId::new("roles")],
                lagging: vec![InputId::new("revocations")],
            }
        );
        assert_eq!(
            refusal.to_string(),
            "the policy view is older than this namespace requires: missing roles; behind on revocations"
        );

        let caught_up = PolicyPosition::unconfirmed(frontier(vec![
            rel("revocations", 12),
            list("roles", 4, 1),
            rel("extra", 1),
        ]));
        let read = served(decide("vault", &contract, &caught_up, 1_000));
        assert_eq!(read.contract, "at-least");
    }

    #[test]
    fn incomparable_required_marks_are_refused_not_guessed() {
        let contract = FreshnessContract::at_least(frontier(vec![list("roles", 5, 1)]));
        // Head advanced but the tombstone revision is behind: the
        // product order cannot compare the two marks.
        let diverged = PolicyPosition::unconfirmed(frontier(vec![list("roles", 9, 0)]));
        assert_eq!(
            refused(decide("vault", &contract, &diverged, 0)),
            FreshnessRefusal::Diverged {
                inputs: vec![InputId::new("roles")]
            }
        );
        // An input that changed kind is not comparable either.
        let changed = PolicyPosition::unconfirmed(frontier(vec![rel("roles", 99)]));
        assert_eq!(
            refused(decide("vault", &contract, &changed, 0)).code(),
            "policy_view_diverged"
        );
    }

    #[test]
    fn the_required_frontier_is_checked_before_the_age() {
        let contract =
            FreshnessContract::max_age(10).with_required(frontier(vec![rel("revocations", 5)]));
        let position = PolicyPosition::confirmed(frontier(vec![rel("revocations", 4)]), 0);
        assert_eq!(
            refused(decide("vault", &contract, &position, 1_000)).code(),
            "policy_view_behind_required"
        );
        assert_eq!(contract.label(), "max-age+at-least");
    }

    #[test]
    fn stricter_of_takes_the_smaller_age_and_the_greater_marks() {
        let namespace = FreshnessContract::max_age(300)
            .with_required(frontier(vec![rel("revocations", 4), rel("a", 1)]));
        let profile = FreshnessContract::max_age(60)
            .with_required(frontier(vec![rel("revocations", 9), rel("b", 2)]));
        let joined = namespace.stricter_of(&profile).unwrap();
        assert_eq!(joined.max_age_secs(), Some(60));
        assert_eq!(
            joined.required(),
            Some(&frontier(vec![
                rel("revocations", 9),
                rel("a", 1),
                rel("b", 2)
            ]))
        );
        assert_eq!(joined, profile.stricter_of(&namespace).unwrap());

        let open = FreshnessContract::serve_and_name();
        assert_eq!(open.stricter_of(&namespace).unwrap(), namespace);
        assert!(!open.is_fail_closed());
        assert!(namespace.is_fail_closed());
    }

    #[test]
    fn stricter_of_reports_incomparable_requirements() {
        let a = FreshnessContract::at_least(frontier(vec![list("roles", 5, 1)]));
        let b = FreshnessContract::at_least(frontier(vec![list("roles", 3, 2)]));
        let conflict = a.stricter_of(&b).unwrap_err();
        assert_eq!(conflict.input, InputId::new("roles"));
    }

    #[test]
    fn a_stricter_peer_default_governs_undeclared_namespaces_only() {
        let mut contracts = NamespaceContracts::with_default(FreshnessContract::max_age(30));
        contracts.declare("public", FreshnessContract::serve_and_name());
        let position = PolicyPosition::unconfirmed(Frontier::new());
        assert_eq!(
            refused(contracts.decide("anything", &position, 0)),
            FreshnessRefusal::NeverConfirmed
        );
        let read = served(contracts.decide("public", &position, 0));
        assert_eq!(
            read.describe(),
            "policy view with no policy inputs, never confirmed (serve-and-name)"
        );
        assert_eq!(
            contracts.declare("public", FreshnessContract::max_age(5)),
            Some(FreshnessContract::serve_and_name())
        );
    }

    #[test]
    fn decision_refusal_and_namespace_introspection_helpers() {
        let mut contracts = NamespaceContracts::with_default(FreshnessContract::max_age(30));
        assert_eq!(
            contracts.default_contract(),
            &FreshnessContract::max_age(30)
        );
        assert_eq!(contracts.declared_count(), 0);
        assert!(!contracts.is_declared("public"));

        contracts.declare("public", FreshnessContract::serve_and_name());
        assert_eq!(contracts.declared_count(), 1);
        assert!(contracts.is_declared("public"));

        let pos = PolicyPosition::unconfirmed(Frontier::new());
        let ok = contracts.decide("public", &pos, 100);
        assert!(ok.is_served());
        assert!(!ok.is_refused());
        assert!(ok.position().is_some());
        assert!(ok.refusal().is_none());

        let removed = contracts.undeclare("public");
        assert_eq!(removed, Some(FreshnessContract::serve_and_name()));
        assert_eq!(contracts.declared_count(), 0);
        assert!(!contracts.is_declared("public"));

        let err = contracts.decide("public", &pos, 100);
        assert!(!err.is_served());
        assert!(err.is_refused());
        assert!(err.position().is_none());
        let refusal = err.refusal().unwrap();
        assert!(refusal.is_temporal());
        assert!(!refusal.is_frontier_mismatch());

        let behind = FreshnessRefusal::Behind {
            missing: vec![InputId::new("roles")],
            lagging: Vec::new(),
        };
        assert!(!behind.is_temporal());
        assert!(behind.is_frontier_mismatch());
    }
}
