//! The five graph-manipulating app kinds (#21458, IDEA-0486, first
//! slice).
//!
//! The Roc implementations of these Level 4 apps are future work. What
//! they all share, and what a host must be able to check before any of
//! them is admitted, is a kind declaration: what the app subscribes to,
//! which capabilities it needs, and how much of the graph it may write.
//! This module is that registry.
//!
//! Every kind subscribes the same way, per the issue: not to a static
//! session snapshot, but to a capability-filtered live graph delta
//! stream — a bounded initial page, then the delta operations of
//! [`super::live_sub`] (`Insert`, `Update`, `Retract`) as the graph
//! changes under the app's read policy. The kinds differ in what they
//! do with the deltas:
//!
//! - **Live Dashboard** renders them; it never writes.
//! - **External Creator** authors new objects from outside the world;
//!   its writes arrive as append admissions, never as edits in place.
//! - **Namespace Curator** maintains bindings inside a namespace; it is
//!   the one kind allowed graph writes, and only there.
//! - **External Bridge** mirrors deltas to and from an external system;
//!   inbound writes arrive as append admissions.
//! - **L6 Tournament Gatherer** observes competitive play for
//!   tournament records; it never writes.
//!
//! A kind's initial page is bounded twice: by the kind's own ceiling in
//! its spec and by the operator ceiling a host passes to
//! [`validate_subscription`]. Neither the app nor the request can raise
//! either.

use std::fmt;

/// One delta operation of a live graph subscription, mirroring
/// [`super::live_sub::DeltaOp`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeltaKind {
    /// A row entered the subscription's result.
    Insert,
    /// A row stayed, with a changed support set.
    Update,
    /// A row left the subscription's result.
    Retract,
}

/// How a kind receives the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubscriptionSpec {
    /// The initial page is bounded by the kind's ceiling and the
    /// operator's, whichever is lower.
    pub initial_page_ceiling: u32,
    /// The delta operations the kind consumes, in stream order.
    pub ops: &'static [DeltaKind],
}

/// Every kind consumes the full delta vocabulary: a kind that dropped
/// `Retract` would keep rendering objects its policy no longer admits.
const ALL_OPS: &[DeltaKind] = &[DeltaKind::Insert, DeltaKind::Update, DeltaKind::Retract];

/// How much of the graph a kind may write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteLevel {
    /// Never writes.
    ReadOnly,
    /// Writes only as new append admissions.
    AppendOnly,
    /// May write graph state inside its declared scope.
    GraphWrite,
}

/// The five graph-manipulating app kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GraphAppKind {
    /// Live rendering of graph deltas.
    LiveDashboard,
    /// Authoring new objects from outside the world.
    ExternalCreator,
    /// Maintaining namespace bindings.
    NamespaceCurator,
    /// Mirroring deltas to and from an external system.
    ExternalBridge,
    /// Observing tournament play.
    TournamentGatherer,
}

/// One kind's full declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppKindSpec {
    /// The kind.
    pub kind: GraphAppKind,
    /// Its stable registry id.
    pub id: &'static str,
    /// Its human name.
    pub name: &'static str,
    /// How it receives the graph.
    pub subscription: SubscriptionSpec,
    /// Capability names the host must hold for the app.
    pub required_capabilities: &'static [&'static str],
    /// How much of the graph it may write.
    pub write_level: WriteLevel,
}

impl GraphAppKind {
    /// All five kinds, in registry order.
    pub const ALL: [Self; 5] = [
        Self::LiveDashboard,
        Self::ExternalCreator,
        Self::NamespaceCurator,
        Self::ExternalBridge,
        Self::TournamentGatherer,
    ];

    /// The kind's declaration.
    #[must_use]
    pub const fn spec(self) -> AppKindSpec {
        match self {
            Self::LiveDashboard => AppKindSpec {
                kind: self,
                id: "live-dashboard",
                name: "Live Dashboard",
                subscription: SubscriptionSpec {
                    initial_page_ceiling: 500,
                    ops: ALL_OPS,
                },
                required_capabilities: &["graph.read", "graph.subscribe"],
                write_level: WriteLevel::ReadOnly,
            },
            Self::ExternalCreator => AppKindSpec {
                kind: self,
                id: "external-creator",
                name: "External Creator",
                subscription: SubscriptionSpec {
                    initial_page_ceiling: 200,
                    ops: ALL_OPS,
                },
                required_capabilities: &["graph.read", "graph.subscribe", "graph.append"],
                write_level: WriteLevel::AppendOnly,
            },
            Self::NamespaceCurator => AppKindSpec {
                kind: self,
                id: "namespace-curator",
                name: "Namespace Curator",
                subscription: SubscriptionSpec {
                    initial_page_ceiling: 500,
                    ops: ALL_OPS,
                },
                required_capabilities: &[
                    "graph.read",
                    "graph.subscribe",
                    "namespace.bind",
                    "namespace.write",
                ],
                write_level: WriteLevel::GraphWrite,
            },
            Self::ExternalBridge => AppKindSpec {
                kind: self,
                id: "external-bridge",
                name: "External Bridge",
                subscription: SubscriptionSpec {
                    initial_page_ceiling: 200,
                    ops: ALL_OPS,
                },
                required_capabilities: &["graph.read", "graph.subscribe", "graph.append"],
                write_level: WriteLevel::AppendOnly,
            },
            Self::TournamentGatherer => AppKindSpec {
                kind: self,
                id: "l6-tournament-gatherer",
                name: "L6 Tournament Gatherer",
                subscription: SubscriptionSpec {
                    initial_page_ceiling: 1_000,
                    ops: ALL_OPS,
                },
                required_capabilities: &["graph.read", "graph.subscribe"],
                write_level: WriteLevel::ReadOnly,
            },
        }
    }

    /// A kind from its registry id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|kind| kind.spec().id == id)
    }
}

/// Why a subscription request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppKindError {
    /// The requested initial page is zero or over a ceiling.
    PageOutOfRange {
        /// The requested page size.
        requested: u32,
        /// The effective ceiling (the lower of kind and operator).
        ceiling: u32,
    },
    /// A required capability is not held.
    MissingCapability(&'static str),
}

impl AppKindError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::PageOutOfRange { .. } => "page_out_of_range",
            Self::MissingCapability(_) => "missing_capability",
        }
    }
}

impl fmt::Display for AppKindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PageOutOfRange { requested, ceiling } => {
                write!(
                    f,
                    "initial page {requested} outside 1 to the ceiling {ceiling}"
                )
            }
            Self::MissingCapability(cap) => {
                write!(f, "app kind requires capability {cap}, which is not held")
            }
        }
    }
}

impl std::error::Error for AppKindError {}

/// Validates one admission request: an initial page within both
/// ceilings, and every required capability held (the `held` predicate
/// answers per capability name).
///
/// # Errors
///
/// [`AppKindError`] for an out-of-range page or a missing capability.
pub fn validate_subscription(
    kind: GraphAppKind,
    requested_page: u32,
    operator_ceiling: u32,
    held: &dyn Fn(&str) -> bool,
) -> Result<AppKindSpec, AppKindError> {
    let spec = kind.spec();
    let ceiling = spec.subscription.initial_page_ceiling.min(operator_ceiling);
    if requested_page == 0 || requested_page > ceiling {
        return Err(AppKindError::PageOutOfRange {
            requested: requested_page,
            ceiling,
        });
    }
    for cap in spec.required_capabilities {
        if !held(cap) {
            return Err(AppKindError::MissingCapability(cap));
        }
    }
    Ok(spec)
}
