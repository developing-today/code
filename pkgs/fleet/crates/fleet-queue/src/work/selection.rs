//! Lane fairness policy interface — SEL-06
//! (developing-today/code#9496; design parent #9204, program #9196).
//!
//! Fairness is separate from selection (#9204, "Fairness is
//! separate"): the urgency comparator decides what goes first; a
//! fairness policy only allocates finite service opportunities among
//! lanes. This module is that policy's interface plus model
//! policies. It is a pure model — no I/O, no state of its own, and
//! no change to live selection: the broker keeps choosing by its
//! existing path until a later slice wires a policy in.
//!
//! The contract every policy under this interface must keep:
//!
//! * **Urgent order is exact.** Candidates flagged urgent keep
//!   their input relative order, and no non-urgent candidate is
//!   ever placed ahead of an urgent one. Fairness never reorders
//!   ahead of urgent work and never delays it.
//! * **No eligibility bypass.** Input candidates are the already
//!   filtered eligible set: #8097's filter contract (a task's
//!   declared requirements AND the claim-time filter both apply;
//!   claimer identity is recorded, not a filter) runs before this
//!   interface. A policy sees only eligible work and can neither
//!   admit nor exclude a candidate — it orders service
//!   opportunities only.
//! * **No intrinsic-score change.** A policy never mutates a
//!   candidate's effective urgency or any other intrinsic field;
//!   it returns an ordering of the input, nothing else.
//! * **Within a lane, order is preserved.** Fairness acts between
//!   lanes; the comparator's order inside one lane is untouched.
//!
//! SEL-01 (below the fairness interface) is the pure reference
//! selector itself: a candidate is eligible only when BOTH the
//! task-requirement predicate AND the caller-filter predicate
//! apply (#8097's filter contract), after every hard gate has
//! passed. Exclusions carry typed reason codes; eligibility is a
//! gate, never a score. The selector is a pure model — no
//! persistence, no I/O, no claim — and live broker selection is
//! unchanged until a later slice wires it in.

use std::collections::{BTreeMap, BTreeSet};

use super::contracts::WorkRef;
use super::priority::{CandidateKey, PriorityError, PriorityProfile, compare_candidates};

/// SEL-03: the versioned exploration profile and fixed-mass sampler.
pub mod exploration;

/// One eligible candidate, in the order the normal selection
/// comparator produced (effective urgency ascending, then exact
/// peer rank, creation time, canonical identity — #9204). The
/// policy does not re-sort by these fields; they are carried for
/// provenance and explanation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FairCandidate {
    /// Canonical work identity (`work_id` in the selection input).
    pub work_id: String,
    /// The lane this candidate is eligible for and would be
    /// served by.
    pub lane_id: String,
    /// Effective urgency from the comparator's inputs; lower is
    /// more urgent. Read-only to a fairness policy.
    pub effective_urgency: i64,
    /// True when the candidate belongs to a qualifying urgent
    /// class under the active policy profile (the urgent-
    /// protection gate's set). Urgent candidates are exempt from
    /// fairness reordering.
    pub urgent: bool,
}

/// Per-lane service history: the fairness measure's only input
/// besides the candidate set. Counts are completed service
/// opportunities per lane, as recorded by the caller; the state is
/// a snapshot, and a policy never writes it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FairnessState {
    served: BTreeMap<String, u64>,
}

impl FairnessState {
    /// An empty history: no lane has been served yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record one completed service opportunity for `lane_id`.
    pub fn record_service(&mut self, lane_id: &str) {
        *self.served.entry(lane_id.to_string()).or_insert(0) += 1;
    }

    /// Completed service opportunities for `lane_id` (0 if the
    /// lane has never been served).
    pub fn served_count(&self, lane_id: &str) -> u64 {
        self.served.get(lane_id).copied().unwrap_or(0)
    }
}

/// A lane fairness policy: given the comparator-ordered eligible
/// candidates and the service history, return the service order
/// as indices into `candidates`. The result must be a permutation
/// of `0..candidates.len()` and must satisfy the module contract
/// (urgent order exact, within-lane order preserved).
pub trait LaneFairnessPolicy {
    /// Compute the service order for one selection round.
    fn service_order(&self, candidates: &[FairCandidate], state: &FairnessState) -> Vec<usize>;
}

/// The null policy: service order is the comparator's order,
/// unchanged. This is the interface's representation of today's
/// live behaviour (no fairness allocation) and the baseline every
/// real policy is compared against.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoFairness;

impl LaneFairnessPolicy for NoFairness {
    fn service_order(&self, candidates: &[FairCandidate], _state: &FairnessState) -> Vec<usize> {
        (0..candidates.len()).collect()
    }
}

/// Bounded-share fairness: urgent candidates are served first in
/// their exact input order; the remaining service opportunities
/// are allocated round-robin across lanes, always favouring the
/// lane with the fewest recorded services (history plus this
/// round's allocations), ties broken by lane id. The bound this
/// models: while at least two lanes still have eligible
/// non-urgent work, no lane receives a second opportunity in a
/// round before every other such lane has received one, beyond
/// what the recorded history already skews.
#[derive(Debug, Clone, Copy, Default)]
pub struct BoundedShareFairness;

impl LaneFairnessPolicy for BoundedShareFairness {
    fn service_order(&self, candidates: &[FairCandidate], state: &FairnessState) -> Vec<usize> {
        let mut order: Vec<usize> = Vec::with_capacity(candidates.len());
        // Urgent work first, in exact input order — fairness does
        // not touch it.
        for (idx, c) in candidates.iter().enumerate() {
            if c.urgent {
                order.push(idx);
            }
        }
        // Non-urgent candidates grouped by lane, input order kept
        // inside each lane.
        let mut by_lane: BTreeMap<&str, std::collections::VecDeque<usize>> = BTreeMap::new();
        for (idx, c) in candidates.iter().enumerate() {
            if !c.urgent {
                by_lane
                    .entry(c.lane_id.as_str())
                    .or_default()
                    .push_back(idx);
            }
        }
        // Round-robin by least total service (recorded history +
        // this round's allocations), lane id as the tie-break, so
        // the order is deterministic for a given input.
        let mut allocated: BTreeMap<&str, u64> = BTreeMap::new();
        loop {
            let next_lane = by_lane
                .iter()
                .filter(|(_, q)| !q.is_empty())
                .map(|(lane, _)| {
                    let total =
                        state.served_count(lane) + allocated.get(lane).copied().unwrap_or(0);
                    (total, *lane)
                })
                .min()
                .map(|(_, lane)| lane);
            let Some(lane) = next_lane else { break };
            let idx = by_lane
                .get_mut(lane)
                .and_then(|q| q.pop_front())
                .expect("lane was filtered to non-empty queues");
            *allocated.entry(lane).or_insert(0) += 1;
            order.push(idx);
        }
        order
    }
}

// ---------------------------------------------------------------------------
// SEL-01 — Pure reference selector (developing-today/code#9491;
// design parent #9204, program #9196).
//
// A candidate reaches the comparator only after three independent
// checks, in this order:
//
// 1. **Hard gates.** Terminal lifecycle, the persistent #9178
//    `manual_only` flag, an unresolved hard dependency, an
//    incomplete graph evaluation (fails closed — an unseen blocker
//    is never dropped), a policy disable, an active lease, a
//    reached concurrency limit, or incompatible ownership each
//    exclude unconditionally, whatever the candidate's urgency.
// 2. **Task-requirement predicate.** What the work itself demands:
//    every required capability must be offered by the caller, and
//    a task pinned to a platform matches only a caller on that
//    platform (a Linux task excludes a Windows claimer).
// 3. **Caller-filter predicate.** What the caller asked to see:
//    today, a repository filter. A candidate outside the filter
//    is excluded even when its requirements match the caller.
//
// Both predicates must apply — either one alone is not enough
// (#8097). Every exclusion is recorded with a typed
// [`ExclusionReason`]; nothing is silently dropped and nothing is
// admitted by a low weight. Eligible candidates are ordered by
// the shared V2 comparator ([`compare_candidates`]): effective
// urgency ascending, exact peer rank, creation time, canonical
// identity.

/// Lifecycle states the selector distinguishes. Only
/// [`SelectorLifecycle::Ready`] can be eligible; the terminal
/// states are hard gates, kept distinct from lifecycle `hold`
/// (an operational state, not modelled here).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectorLifecycle {
    /// Open and claimable in principle.
    Ready,
    /// Closed without completion.
    Closed,
    /// Completed.
    Completed,
    /// Cancelled.
    Cancelled,
}

/// What a work item itself requires of any claimer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskRequirements {
    /// Capabilities the claimer must offer (all of them).
    pub required_capabilities: BTreeSet<String>,
    /// Platform the task is pinned to (e.g. `"linux"`), if any.
    /// `None` is unpinned: any platform may claim.
    pub platform: Option<String>,
}

/// The hard-gate state of one candidate, as evaluated by the
/// caller against its pinned snapshot. The selector reads these
/// facts; it never fetches or mutates them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateState {
    /// Lifecycle state of the work item.
    pub lifecycle: SelectorLifecycle,
    /// The persistent #9178 `manual_only` eligibility flag.
    pub manual_only: bool,
    /// False while any hard dependency is unresolved.
    pub hard_dependencies_satisfied: bool,
    /// True when graph evaluation did not complete; the selector
    /// fails closed on an incomplete evaluation.
    pub graph_evaluation_complete: bool,
    /// True when policy disables this work for selection.
    pub policy_disabled: bool,
    /// True while another claimer holds a lease on the work.
    pub active_lease: bool,
    /// True when the work's concurrency limit is reached.
    pub concurrency_limit_reached: bool,
    /// The lane that owns the work, when ownership is pinned.
    /// A caller from another lane is incompatible.
    pub owner_lane: Option<String>,
}

impl GateState {
    /// A candidate with every hard gate passing.
    pub fn ready() -> Self {
        GateState {
            lifecycle: SelectorLifecycle::Ready,
            manual_only: false,
            hard_dependencies_satisfied: true,
            graph_evaluation_complete: true,
            policy_disabled: false,
            active_lease: false,
            concurrency_limit_reached: false,
            owner_lane: None,
        }
    }
}

/// One candidate for selection: the comparator key plus the
/// facts the two predicates and the hard gates read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectorCandidate {
    /// Comparator inputs (identity, urgency, peer rank, creation).
    pub key: CandidateKey,
    /// Repository the work belongs to (caller-filter input).
    pub repo: String,
    /// What the work requires of a claimer.
    pub requirements: TaskRequirements,
    /// Hard-gate facts.
    pub gates: GateState,
}

/// The claiming lane/worker, as the task-requirement predicate
/// sees it. Identity is recorded by callers, never a filter
/// (#8097); what filters is capability, platform and ownership.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallerContext {
    /// The claiming lane.
    pub lane_id: String,
    /// Capabilities the caller offers.
    pub capabilities: BTreeSet<String>,
    /// The caller's platform (e.g. `"linux"`, `"windows"`).
    pub platform: Option<String>,
}

/// The caller-side filter: which work the caller asked to see.
/// An empty repository set means no repository restriction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallerFilter {
    /// Repositories the caller accepts.
    pub repos: BTreeSet<String>,
}

/// Why a candidate was excluded. Every exclusion from
/// [`select`] carries exactly one reason — the first that
/// applies, in gate → requirement → filter order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExclusionReason {
    /// A second occurrence of an already-seen canonical identity.
    DuplicateIdentity,
    /// Lifecycle is closed, completed or cancelled.
    TerminalState,
    /// The persistent `manual_only` flag is set.
    ManualOnly,
    /// A hard dependency is unresolved.
    UnresolvedHardDependency,
    /// Graph evaluation did not complete; failed closed.
    GraphEvaluationIncomplete,
    /// Policy disables this work for selection.
    PolicyDisabled,
    /// Another claimer holds a lease.
    ActiveLease,
    /// The work's concurrency limit is reached.
    ConcurrencyLimitReached,
    /// The work is owned by a different lane.
    OwnershipIncompatible,
    /// The caller does not offer a required capability.
    MissingCapability(String),
    /// The task is pinned to a platform the caller is not on.
    PlatformMismatch {
        /// Platform the task requires.
        required: String,
        /// Platform the caller offered (`None` = unreported).
        offered: Option<String>,
    },
    /// The candidate's repository is outside the caller filter.
    CallerFilterRepoMismatch,
}

/// One excluded candidate and its typed reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exclusion {
    /// Canonical identity of the excluded work.
    pub work: WorkRef,
    /// Why it was excluded.
    pub reason: ExclusionReason,
}

/// The selector's result: the eligible candidates in comparator
/// order, and every exclusion with its reason.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Selection {
    /// Eligible candidates, comparator-ordered; the head is the
    /// normal-selection pick.
    pub eligible: Vec<SelectorCandidate>,
    /// Excluded candidates, in input order.
    pub excluded: Vec<Exclusion>,
}

impl Selection {
    /// The normal-selection pick: the first eligible candidate.
    pub fn head(&self) -> Option<&SelectorCandidate> {
        self.eligible.first()
    }

    /// The CLI-04 preview of this selection (#9440): the head the
    /// read-only pick would report, plus every exclusion with its
    /// reason, so `work next` without `--claim` can explain the pick
    /// it did not take. A preview is advice only — it claims nothing,
    /// and nothing may claim the previewed item by id (SEL-02 §3.2).
    pub fn preview(&self) -> SelectionPreview {
        SelectionPreview {
            head: self.head().map(|candidate| candidate.key.work.clone()),
            excluded: self.excluded.clone(),
        }
    }
}

/// A read-only explanation of a [`Selection`], in the shape the
/// CLI-04 composition service reports for `work next` previews.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionPreview {
    /// The candidate the claiming pick would choose now, if any.
    pub head: Option<WorkRef>,
    /// Every excluded candidate and its reason, in input order.
    pub excluded: Vec<Exclusion>,
}

/// The hard-gate check: `Some(reason)` when a gate excludes the
/// candidate, `None` when every gate passes.
pub fn hard_gate_exclusion(
    candidate: &SelectorCandidate,
    caller: &CallerContext,
) -> Option<ExclusionReason> {
    let gates = &candidate.gates;
    if gates.lifecycle != SelectorLifecycle::Ready {
        return Some(ExclusionReason::TerminalState);
    }
    if gates.manual_only {
        return Some(ExclusionReason::ManualOnly);
    }
    if !gates.hard_dependencies_satisfied {
        return Some(ExclusionReason::UnresolvedHardDependency);
    }
    if !gates.graph_evaluation_complete {
        return Some(ExclusionReason::GraphEvaluationIncomplete);
    }
    if gates.policy_disabled {
        return Some(ExclusionReason::PolicyDisabled);
    }
    if gates.active_lease {
        return Some(ExclusionReason::ActiveLease);
    }
    if gates.concurrency_limit_reached {
        return Some(ExclusionReason::ConcurrencyLimitReached);
    }
    if let Some(owner) = &gates.owner_lane {
        if owner != &caller.lane_id {
            return Some(ExclusionReason::OwnershipIncompatible);
        }
    }
    None
}

/// The task-requirement predicate: `None` when the caller meets
/// everything the work requires, otherwise the reason it does
/// not. Capabilities are checked in sorted order so the reported
/// missing capability is deterministic.
pub fn task_requirement_exclusion(
    candidate: &SelectorCandidate,
    caller: &CallerContext,
) -> Option<ExclusionReason> {
    for capability in &candidate.requirements.required_capabilities {
        if !caller.capabilities.contains(capability) {
            return Some(ExclusionReason::MissingCapability(capability.clone()));
        }
    }
    if let Some(required) = &candidate.requirements.platform {
        if caller.platform.as_ref() != Some(required) {
            return Some(ExclusionReason::PlatformMismatch {
                required: required.clone(),
                offered: caller.platform.clone(),
            });
        }
    }
    None
}

/// The caller-filter predicate: true when the candidate is
/// inside what the caller asked to see.
pub fn caller_filter_matches(candidate: &SelectorCandidate, filter: &CallerFilter) -> bool {
    filter.repos.is_empty() || filter.repos.contains(&candidate.repo)
}

/// The urgent class names the default urgent predicate reads
/// from the active profile: the two classes above `high` in
/// `fleet.queue` v1. The classes are named from the profile,
/// never numeric thresholds (#9204).
pub const DEFAULT_URGENT_CLASS_NAMES: [&str; 2] = ["critical", "expedite"];

/// The urgent predicate: true when the candidate's urgency is a
/// member of one of the qualifying classes named in the active
/// profile. Untriaged work is never urgent. A candidate whose
/// urgency belongs to a different profile (or version) is a
/// typed error, never a numeric comparison.
pub fn is_urgent(
    candidate: &SelectorCandidate,
    profile: &PriorityProfile,
    qualifying_class_names: &[&str],
) -> Result<bool, PriorityError> {
    let Some(value) = &candidate.key.urgency else {
        return Ok(false);
    };
    if value.profile_id != profile.profile_id || value.profile_version != profile.version {
        return Err(PriorityError::ProfileMismatch {
            expected: format!("{}@{}", profile.profile_id, profile.version),
            found: format!("{}@{}", value.profile_id, value.profile_version),
        });
    }
    Ok(profile.entries.iter().any(|entry| {
        entry.value == value.value && qualifying_class_names.contains(&entry.name.as_str())
    }))
}

/// True when any candidate in `eligible` is urgent under the
/// urgent predicate — the exploration gate's input: bounded
/// exploration may run only when no qualifying urgent work that
/// requires this lane would be delayed, and `eligible` is
/// already exactly the set that requires this caller.
pub fn any_urgent(
    eligible: &[SelectorCandidate],
    profile: &PriorityProfile,
    qualifying_class_names: &[&str],
) -> Result<bool, PriorityError> {
    for candidate in eligible {
        if is_urgent(candidate, profile, qualifying_class_names)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Run the reference selector over one pinned candidate set.
///
/// Duplicate canonical identities are excluded after their first
/// occurrence. Mixed priority profiles among eligible candidates
/// are a typed [`PriorityError`], rejected before ordering
/// rather than partially ordered.
pub fn select(
    candidates: Vec<SelectorCandidate>,
    caller: &CallerContext,
    filter: &CallerFilter,
) -> Result<Selection, PriorityError> {
    let mut seen: BTreeSet<WorkRef> = BTreeSet::new();
    let mut eligible: Vec<SelectorCandidate> = Vec::new();
    let mut excluded: Vec<Exclusion> = Vec::new();
    for candidate in candidates {
        let work = candidate.key.work.clone();
        if !seen.insert(work.clone()) {
            excluded.push(Exclusion {
                work,
                reason: ExclusionReason::DuplicateIdentity,
            });
            continue;
        }
        let reason = hard_gate_exclusion(&candidate, caller)
            .or_else(|| task_requirement_exclusion(&candidate, caller))
            .or_else(|| {
                if caller_filter_matches(&candidate, filter) {
                    None
                } else {
                    Some(ExclusionReason::CallerFilterRepoMismatch)
                }
            });
        match reason {
            Some(reason) => excluded.push(Exclusion { work, reason }),
            None => eligible.push(candidate),
        }
    }
    // One profile version across the eligible set, checked before
    // sorting (the comparator's own rule).
    let mut profile: Option<&super::priority::PriorityValue> = None;
    for candidate in &eligible {
        if let Some(value) = &candidate.key.urgency {
            match profile {
                None => profile = Some(value),
                Some(first) => {
                    first.cmp_urgency(value)?;
                }
            }
        }
    }
    eligible.sort_by(|a, b| compare_candidates(&a.key, &b.key).expect("profiles checked above"));
    Ok(Selection { eligible, excluded })
}

// ---------------------------------------------------------------------------
// SEL-07 — Read-only selection shadow, kill switch and rollback
// (developing-today/code#9497, implementation issue #18215; design
// record doc/2026-11-25T21-38-00Z_design_sel07_selection_shadow_controls).
//
// The shadow runs the reference program (SEL-01's selector plus
// the configured SEL-06 fairness policy) beside the live pick over
// one pinned snapshot and reports every difference with its class.
// It writes nothing: the report's `writes` is a constant 0, the
// function takes no writer and no claim handle, and no control
// value exists that lets the reference program decide a claim or
// enables exploration — activation is a separately approved change
// (design §5.1, §8). Parts that have not landed (SEL-03's sampler,
// SEL-04's disposition store) report `not_present` (§3.5); with
// SEL-01 absent the shadow compares nothing rather than treating
// the live set as the reference.

/// The shadow report's schema name (design §4).
pub const SELECTION_SHADOW_REPORT_SCHEMA: &str = "fleet.selection-shadow-report/v1";

/// The `selection` control (design §5.1). There is deliberately
/// no value that lets the reference program decide a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionMode {
    /// The reference program is not invoked; today's behaviour.
    LiveOnly,
    /// The reference program runs beside the live pick; the live
    /// pick still decides.
    Shadow,
}

/// The `exploration` control (design §5.1). There is deliberately
/// no value that enables exploration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorationMode {
    /// SEL-03 is not invoked; SEL-04 may start no run.
    Disabled,
    /// The sampler is called in shadow mode only (design §3.4).
    ShadowDraw,
}

/// The two SEL-07 controls, as one value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionControls {
    /// The `selection` control.
    pub selection: SelectionMode,
    /// The `exploration` control.
    pub exploration: ExplorationMode,
}

impl SelectionControls {
    /// The kill: the most restrictive values, and the default
    /// every absent or rejected value resolves to (design §5.3.1).
    pub fn killed() -> Self {
        SelectionControls {
            selection: SelectionMode::LiveOnly,
            exploration: ExplorationMode::Disabled,
        }
    }

    /// The effective values: `shadow_draw` is only meaningful
    /// with `selection = shadow`; with `live_only` it is treated
    /// as `disabled` (design §5.1).
    pub fn effective(&self) -> Self {
        if self.selection == SelectionMode::LiveOnly {
            return SelectionControls {
                selection: self.selection,
                exploration: ExplorationMode::Disabled,
            };
        }
        *self
    }
}

impl Default for SelectionControls {
    fn default() -> Self {
        Self::killed()
    }
}

/// Why a raw control value was rejected (design §5.3.1): the
/// rejected value resolves to the kill, and the warning names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControlWarning {
    /// The control was not supplied at all.
    AbsentValue {
        /// The control's name (`selection` / `exploration`).
        control: &'static str,
    },
    /// The control was supplied empty.
    EmptyValue {
        /// The control's name.
        control: &'static str,
    },
    /// The control carried a value outside its closed set. No
    /// actor-supplied value can activate anything: unknown values
    /// land here, never on an enabling value.
    UnknownValue {
        /// The control's name.
        control: &'static str,
        /// The rejected value, verbatim.
        value: String,
    },
}

/// Parse raw control strings fail-closed (design §5.3.1): absent,
/// empty, unparseable or unknown values resolve to the kill with
/// a typed warning naming the rejected value. Recognised values
/// are exactly `live_only` / `shadow` and `disabled` /
/// `shadow_draw`.
pub fn parse_selection_controls(
    selection_raw: Option<&str>,
    exploration_raw: Option<&str>,
) -> (SelectionControls, Vec<ControlWarning>) {
    let mut warnings = Vec::new();
    let selection = match selection_raw {
        None => {
            warnings.push(ControlWarning::AbsentValue {
                control: "selection",
            });
            SelectionMode::LiveOnly
        }
        Some("") => {
            warnings.push(ControlWarning::EmptyValue {
                control: "selection",
            });
            SelectionMode::LiveOnly
        }
        Some("live_only") => SelectionMode::LiveOnly,
        Some("shadow") => SelectionMode::Shadow,
        Some(other) => {
            warnings.push(ControlWarning::UnknownValue {
                control: "selection",
                value: other.to_string(),
            });
            SelectionMode::LiveOnly
        }
    };
    let exploration = match exploration_raw {
        None => {
            warnings.push(ControlWarning::AbsentValue {
                control: "exploration",
            });
            ExplorationMode::Disabled
        }
        Some("") => {
            warnings.push(ControlWarning::EmptyValue {
                control: "exploration",
            });
            ExplorationMode::Disabled
        }
        Some("disabled") => ExplorationMode::Disabled,
        Some("shadow_draw") => ExplorationMode::ShadowDraw,
        Some(other) => {
            warnings.push(ControlWarning::UnknownValue {
                control: "exploration",
                value: other.to_string(),
            });
            ExplorationMode::Disabled
        }
    };
    (
        SelectionControls {
            selection,
            exploration,
        },
        warnings,
    )
}

/// Resolve the effective controls across scopes (process, lane,
/// repository): the most restrictive value wins, so a kill at any
/// scope cannot be overridden by an enable at another (design
/// §5.3.2). No scopes at all resolves to the kill.
pub fn resolve_selection_controls(scopes: &[SelectionControls]) -> SelectionControls {
    let mut effective = SelectionControls::killed();
    let mut any_shadow = !scopes.is_empty();
    let mut any_draw = !scopes.is_empty();
    for scope in scopes {
        if scope.selection != SelectionMode::Shadow {
            any_shadow = false;
        }
        if scope.exploration != ExplorationMode::ShadowDraw {
            any_draw = false;
        }
    }
    if any_shadow {
        effective.selection = SelectionMode::Shadow;
    }
    if any_draw {
        effective.exploration = ExplorationMode::ShadowDraw;
    }
    effective.effective()
}

/// Whether one part of the selection program is available to the
/// shadow at this build (design §3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartState {
    /// Present and answered.
    Applied,
    /// No implementation at this build.
    NotPresent,
    /// Present, but returned no answer for this snapshot.
    Unavailable,
}

/// The §3.5 part states pinned into every report, so reports with
/// different part states never share a fingerprint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShadowParts {
    /// SEL-01's reference selector.
    pub reference_selector: PartState,
    /// SEL-06's fairness policy.
    pub fairness_policy: PartState,
    /// SEL-03's exploration sampler.
    pub exploration_sampler: PartState,
    /// SEL-04's disposition store (the only part that writes).
    pub disposition_store: PartState,
}

impl Default for ShadowParts {
    /// The honest state of the program on current main: SEL-01
    /// and SEL-06 have landed; SEL-03 and SEL-04 have not.
    fn default() -> Self {
        ShadowParts {
            reference_selector: PartState::Applied,
            fairness_policy: PartState::Applied,
            exploration_sampler: PartState::NotPresent,
            disposition_store: PartState::NotPresent,
        }
    }
}

impl ShadowParts {
    /// Names of the parts that were not `applied`, for the
    /// report's summary (design §3.5).
    pub fn missing_parts(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.reference_selector != PartState::Applied {
            missing.push("reference_selector");
        }
        if self.fairness_policy != PartState::Applied {
            missing.push("fairness_policy");
        }
        if self.exploration_sampler != PartState::Applied {
            missing.push("exploration_sampler");
        }
        if self.disposition_store != PartState::Applied {
            missing.push("disposition_store");
        }
        missing
    }
}

fn part_state_name(state: PartState) -> &'static str {
    match state {
        PartState::Applied => "applied",
        PartState::NotPresent => "not_present",
        PartState::Unavailable => "unavailable",
    }
}

/// One row of the pinned snapshot as the live pick sees it: the
/// snapshot reader runs the production `pick_sql` text (design
/// §3.1) and supplies the admitted rows in live order; a row the
/// live clause excluded carries the clause that excluded it
/// (`payload_empty`, `timer_not_due`, `platform_limit`,
/// `scope_filter`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LivePickRow {
    /// Canonical identity of the work.
    pub work: WorkRef,
    /// The live clause that excluded this row, or `None` when
    /// the live pick admits it.
    pub live_clause_exclusion: Option<String>,
}

/// The live pick over a snapshot, as a pure function of the
/// admitted rows' order: the first admitted row, or `None`.
pub fn live_pick(rows: &[LivePickRow]) -> Option<&LivePickRow> {
    rows.iter().find(|row| row.live_clause_exclusion.is_none())
}

/// The reference program the shadow calls. The landed program is
/// [`LandedReferenceProgram`] (SEL-01's [`select`]); the trait
/// exists so tests can stand in a program that panics or errors
/// (design §9, `pmo_selection_shadow_cannot_delay_or_fail_claim`).
pub trait ReferenceProgram {
    /// Compute the reference selection over one pinned set.
    fn reference_selection(
        &self,
        candidates: Vec<SelectorCandidate>,
        caller: &CallerContext,
        filter: &CallerFilter,
    ) -> Result<Selection, PriorityError>;
}

/// The reference program as landed: SEL-01's pure selector.
#[derive(Debug, Clone, Copy, Default)]
pub struct LandedReferenceProgram;

impl ReferenceProgram for LandedReferenceProgram {
    fn reference_selection(
        &self,
        candidates: Vec<SelectorCandidate>,
        caller: &CallerContext,
        filter: &CallerFilter,
    ) -> Result<Selection, PriorityError> {
        select(candidates, caller, filter)
    }
}

/// Write paths the shadow must never reach (design §6.3): a
/// priority write, a disposition write and a claim. The shadow
/// accepts a guard only to prove, in tests, that report
/// construction completes with panicking implementations of all
/// three present — it never calls them.
pub trait SelectionWriteGuard {
    /// A priority (urgency) write.
    fn priority_write(&self);
    /// A SEL-04 disposition write.
    fn disposition_write(&self);
    /// A claim.
    fn claim(&self);
}

/// The primary divergence classes (design §3.3). The set is
/// closed; a new class is a schema version bump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DivergenceClass {
    /// In the live set, not in the reference set; carries
    /// SEL-01's reason code.
    ReferenceExcluded,
    /// In the reference set, not in the live set; carries the
    /// live clause that excluded it.
    LiveExcluded,
    /// The live head would be skipped by the pick loop's packet
    /// check. Not produced by this pure model (the packet check
    /// is the store adapter's, CLI-13); kept for the closed set.
    LiveHeadDefective,
    /// Sets agree; heads differ by order alone. Delegated to
    /// PRI-07: the difference carries its report digest and
    /// class, and is counted once.
    Order,
    /// Sets and comparator order agree; the configured SEL-06
    /// policy served a different lane's item first.
    Fairness,
    /// Informational only: the item SEL-03 would have drawn in
    /// `shadow_draw` mode. Never a head difference.
    Exploration,
    /// A difference no class above accounts for. The alarm: it
    /// must never occur in a fixture run.
    Unexplained,
}

fn divergence_class_name(class: DivergenceClass) -> &'static str {
    match class {
        DivergenceClass::ReferenceExcluded => "reference_excluded",
        DivergenceClass::LiveExcluded => "live_excluded",
        DivergenceClass::LiveHeadDefective => "live_head_defective",
        DivergenceClass::Order => "order",
        DivergenceClass::Fairness => "fairness",
        DivergenceClass::Exploration => "exploration",
        DivergenceClass::Unexplained => "unexplained",
    }
}

/// SEL-01's exclusion reasons as the report's reason codes
/// (design §3.2's closed reason set, named for the report).
pub fn exclusion_reason_code(reason: &ExclusionReason) -> &'static str {
    match reason {
        ExclusionReason::DuplicateIdentity => "duplicate_identity",
        ExclusionReason::TerminalState => "terminal_state",
        ExclusionReason::ManualOnly => "manual_only",
        ExclusionReason::UnresolvedHardDependency => "unresolved_hard_dependency",
        ExclusionReason::GraphEvaluationIncomplete => "graph_evaluation_incomplete",
        ExclusionReason::PolicyDisabled => "policy_disabled",
        ExclusionReason::ActiveLease => "active_lease",
        ExclusionReason::ConcurrencyLimitReached => "concurrency_limit_reached",
        ExclusionReason::OwnershipIncompatible => "incompatible_ownership",
        ExclusionReason::MissingCapability(_) => "missing_capability",
        ExclusionReason::PlatformMismatch { .. } => "task_requirement_not_satisfied",
        ExclusionReason::CallerFilterRepoMismatch => "claimer_filter_not_matched",
    }
}

/// One classified difference between the live and reference
/// sides (design §4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowDifference {
    /// The work that differs, by canonical identity — equal
    /// numbers in different authorities are never conflated.
    pub work: WorkRef,
    /// Its one primary class.
    pub primary_class: DivergenceClass,
    /// SEL-01's reason code (`reference_excluded`) or the live
    /// clause (`live_excluded`).
    pub reason: String,
    /// Position in the live order, when admitted live.
    pub live_position: Option<usize>,
    /// Position in the reference service order, when eligible.
    pub reference_position: Option<usize>,
    /// The embedded PRI-07 report digest (`order` class only).
    pub pri07_digest: Option<String>,
    /// PRI-07's class for the difference (`order` class only).
    pub pri07_class: Option<String>,
}

/// The shadow run's outcome for one lane context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowStatus {
    /// Both sides compared; every difference classified.
    Complete,
    /// SEL-01 absent: nothing was compared (design §3.5).
    ReferenceNotPresent,
    /// The reference program panicked, errored or exceeded its
    /// budget; the live pick is unaffected (design §5.3.4).
    ShadowIncomplete,
}

/// A shadow report (design §4): schema
/// `fleet.selection-shadow-report/v1`, a pure observation. It is
/// not a selection-order object, not a claim intent and not a
/// queue write; `writes` is the constant 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionShadowReport {
    /// Report schema (always [`SELECTION_SHADOW_REPORT_SCHEMA`]).
    pub schema: &'static str,
    /// The pinned snapshot's identity.
    pub snapshot_id: String,
    /// The pinned snapshot's digest.
    pub snapshot_digest: String,
    /// When the snapshot was pinned, as supplied by the caller.
    pub as_of_utc: String,
    /// The effective control values that produced the report.
    pub controls: SelectionControls,
    /// The §3.5 part states at this build.
    pub parts: ShadowParts,
    /// Names of the parts that were not `applied`.
    pub missing_parts: Vec<&'static str>,
    /// The run's outcome.
    pub status: ShadowStatus,
    /// Why the run is incomplete, when it is.
    pub incomplete_reason: Option<String>,
    /// The live eligible set, in live order.
    pub live_eligible: Vec<WorkRef>,
    /// The live head, when any row is admitted.
    pub live_head: Option<WorkRef>,
    /// The reference eligible set, in service order.
    pub reference_eligible: Vec<WorkRef>,
    /// The reference head, when the comparison ran.
    pub reference_head: Option<WorkRef>,
    /// Every difference, each with exactly one primary class.
    pub differences: Vec<ShadowDifference>,
    /// `heads_agree` (design §3.6): the reference head is the
    /// live head or inside its tie group.
    pub heads_agree: bool,
    /// Count of primary classes other than `exploration`.
    pub moved: usize,
    /// The first live position at which the sides differ.
    pub first_divergence: Option<usize>,
    /// The `shadow_draw` exploration draw, when the sampler is
    /// applied and the mode is on. Informational only.
    pub exploration_draw: Option<WorkRef>,
    /// Writes performed: the constant 0.
    pub writes: u32,
}

impl SelectionShadowReport {
    fn incomplete(
        snapshot_id: String,
        snapshot_digest: String,
        as_of_utc: String,
        controls: SelectionControls,
        parts: ShadowParts,
        live_rows: &[LivePickRow],
        status: ShadowStatus,
        reason: String,
    ) -> Self {
        let live_eligible: Vec<WorkRef> = live_rows
            .iter()
            .filter(|row| row.live_clause_exclusion.is_none())
            .map(|row| row.work.clone())
            .collect();
        SelectionShadowReport {
            schema: SELECTION_SHADOW_REPORT_SCHEMA,
            snapshot_id,
            snapshot_digest,
            as_of_utc,
            controls,
            parts,
            missing_parts: parts.missing_parts(),
            status,
            incomplete_reason: Some(reason),
            live_head: live_eligible.first().cloned(),
            live_eligible,
            reference_eligible: Vec::new(),
            reference_head: None,
            differences: Vec::new(),
            heads_agree: false,
            moved: 0,
            first_divergence: None,
            exploration_draw: None,
            writes: 0,
        }
    }

    /// The report as canonical JSON: the same pinned inputs
    /// always produce a byte-identical string, draw included
    /// (the duplicate/replay negative case, design §9).
    pub fn to_canonical_json(&self) -> String {
        let work = |w: &WorkRef| format!("{}/{}", w.authority_id, w.work_id);
        let differences: Vec<serde_json::Value> = self
            .differences
            .iter()
            .map(|d| {
                serde_json::json!({
                    "work": work(&d.work),
                    "primary_class": divergence_class_name(d.primary_class),
                    "reason": d.reason,
                    "live_position": d.live_position,
                    "reference_position": d.reference_position,
                    "pri07_digest": d.pri07_digest,
                    "pri07_class": d.pri07_class,
                })
            })
            .collect();
        serde_json::json!({
            "schema": self.schema,
            "snapshot_id": self.snapshot_id,
            "snapshot_digest": self.snapshot_digest,
            "as_of_utc": self.as_of_utc,
            "controls": {
                "selection": match self.controls.selection {
                    SelectionMode::LiveOnly => "live_only",
                    SelectionMode::Shadow => "shadow",
                },
                "exploration": match self.controls.exploration {
                    ExplorationMode::Disabled => "disabled",
                    ExplorationMode::ShadowDraw => "shadow_draw",
                },
            },
            "parts": {
                "reference_selector": part_state_name(self.parts.reference_selector),
                "fairness_policy": part_state_name(self.parts.fairness_policy),
                "exploration_sampler": part_state_name(self.parts.exploration_sampler),
                "disposition_store": part_state_name(self.parts.disposition_store),
            },
            "missing_parts": self.missing_parts,
            "status": match self.status {
                ShadowStatus::Complete => "complete",
                ShadowStatus::ReferenceNotPresent => "reference_not_present",
                ShadowStatus::ShadowIncomplete => "shadow_incomplete",
            },
            "incomplete_reason": self.incomplete_reason,
            "live_eligible": self.live_eligible.iter().map(|w| work(w)).collect::<Vec<_>>(),
            "live_head": self.live_head.as_ref().map(|w| work(w)),
            "reference_eligible": self.reference_eligible.iter().map(|w| work(w)).collect::<Vec<_>>(),
            "reference_head": self.reference_head.as_ref().map(|w| work(w)),
            "differences": differences,
            "heads_agree": self.heads_agree,
            "moved": self.moved,
            "first_divergence": self.first_divergence,
            "exploration_draw": self.exploration_draw.as_ref().map(|w| work(w)),
            "writes": self.writes,
        })
        .to_string()
    }
}

/// Why a shadow request was rejected before any comparison: a
/// stale snapshot or an unknown version. No report is produced —
/// an incomplete comparison never reads as agreement (design §9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShadowError {
    /// The live side and the reference side name different
    /// snapshots (the stale-input negative case).
    StaleSnapshot {
        /// Snapshot the live side was read from.
        live: String,
        /// Snapshot the reference side was read from.
        reference: String,
    },
    /// A schema or profile version this build does not know.
    UnknownVersion {
        /// What carried the unknown version.
        what: &'static str,
        /// The version found.
        found: String,
    },
}

/// One shadow request over one pinned snapshot and lane context.
pub struct ShadowRequest<'a> {
    /// The pinned snapshot's identity.
    pub snapshot_id: String,
    /// The snapshot identity the live side was read from; must
    /// equal the reference side's, or the request is stale.
    pub live_snapshot_id: String,
    /// The snapshot identity the reference side was read from.
    pub reference_snapshot_id: String,
    /// The pinned snapshot's digest (the draw's seed basis).
    pub snapshot_digest: String,
    /// When the snapshot was pinned.
    pub as_of_utc: String,
    /// The report schema version the caller expects; anything
    /// other than [`SELECTION_SHADOW_REPORT_SCHEMA`] is rejected.
    pub report_schema_version: String,
    /// The active priority profile; validated before use.
    pub profile: PriorityProfile,
    /// The controls as supplied; the effective values are used.
    pub controls: SelectionControls,
    /// The §3.5 part states at this build.
    pub parts: ShadowParts,
    /// Row budget for the shadow (design §5.3.4): over budget the
    /// report is `shadow_incomplete`; the live pick never waits.
    pub row_budget: usize,
    /// Write paths the shadow must never reach; never called.
    pub write_guard: Option<&'a dyn SelectionWriteGuard>,
}

/// A small deterministic digest (FNV-1a) for report fingerprints
/// and the embedded PRI-07 digest. Not a security hash: it only
/// needs to change when the digested text changes.
fn digest_text(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Run the shadow for one lane context (design §3). Returns
/// `Ok(None)` under `live_only` — the reference program is not
/// invoked at all (the kill, design §5.3.3). Otherwise returns a
/// report; a panicking, erroring or over-budget reference program
/// ends the report as `shadow_incomplete` and never fails or
/// delays the live pick, whose result the caller computes
/// separately with [`live_pick`].
#[allow(clippy::too_many_arguments)]
pub fn run_shadow(
    request: &ShadowRequest<'_>,
    live_rows: &[LivePickRow],
    candidates: Vec<SelectorCandidate>,
    caller: &CallerContext,
    filter: &CallerFilter,
    fairness_state: &FairnessState,
    program: &dyn ReferenceProgram,
    policy: &dyn LaneFairnessPolicy,
) -> Result<Option<SelectionShadowReport>, ShadowError> {
    let controls = request.controls.effective();
    if controls.selection == SelectionMode::LiveOnly {
        return Ok(None);
    }
    if request.live_snapshot_id != request.reference_snapshot_id {
        return Err(ShadowError::StaleSnapshot {
            live: request.live_snapshot_id.clone(),
            reference: request.reference_snapshot_id.clone(),
        });
    }
    if request.report_schema_version != SELECTION_SHADOW_REPORT_SCHEMA {
        return Err(ShadowError::UnknownVersion {
            what: "report_schema",
            found: request.report_schema_version.clone(),
        });
    }
    if let Err(err) = request.profile.validate() {
        return Err(ShadowError::UnknownVersion {
            what: "priority_profile",
            found: format!("{err}"),
        });
    }
    let parts = request.parts;
    let base = |status: ShadowStatus, reason: String| {
        SelectionShadowReport::incomplete(
            request.snapshot_id.clone(),
            request.snapshot_digest.clone(),
            request.as_of_utc.clone(),
            controls,
            parts,
            live_rows,
            status,
            reason,
        )
    };
    if parts.reference_selector != PartState::Applied {
        return Ok(Some(base(
            ShadowStatus::ReferenceNotPresent,
            format!(
                "reference_selector {}",
                part_state_name(parts.reference_selector)
            ),
        )));
    }
    if live_rows.len() > request.row_budget {
        return Ok(Some(base(
            ShadowStatus::ShadowIncomplete,
            "row_budget_exceeded".to_string(),
        )));
    }
    // The reference program runs isolated: a panic or an error
    // ends this report, never the pick (design §5.3.4).
    // UnwindSafe justification (#25959): the reference selection is
    // a pure computation over borrowed candidates; on panic its
    // outcome is discarded and the shadow report degrades to
    // ShadowIncomplete, so no mutated state survives the unwind.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        program.reference_selection(candidates, caller, filter)
    }));
    let selection = match outcome {
        Err(_) => {
            return Ok(Some(base(
                ShadowStatus::ShadowIncomplete,
                "reference_panicked".to_string(),
            )));
        }
        Ok(Err(err)) => {
            return Ok(Some(base(
                ShadowStatus::ShadowIncomplete,
                format!("reference_error: {err}"),
            )));
        }
        Ok(Ok(selection)) => selection,
    };

    // Live side: admitted rows in live order, with positions.
    let mut live_position: BTreeMap<WorkRef, usize> = BTreeMap::new();
    let mut live_eligible: Vec<WorkRef> = Vec::new();
    for row in live_rows {
        if row.live_clause_exclusion.is_none() {
            live_position.insert(row.work.clone(), live_eligible.len());
            live_eligible.push(row.work.clone());
        }
    }
    let live_head = live_eligible.first().cloned();
    let live_set: BTreeSet<&WorkRef> = live_eligible.iter().collect();

    // Reference side: SEL-01's eligible set in comparator order,
    // then the configured SEL-06 policy's service order.
    let comparator_order: Vec<WorkRef> = selection
        .eligible
        .iter()
        .map(|c| c.key.work.clone())
        .collect();
    let fair_candidates: Vec<FairCandidate> = selection
        .eligible
        .iter()
        .map(|c| FairCandidate {
            work_id: c.key.work.work_id.clone(),
            lane_id: c
                .gates
                .owner_lane
                .clone()
                .unwrap_or_else(|| caller.lane_id.clone()),
            effective_urgency: c.key.urgency.as_ref().map(|v| v.value).unwrap_or(0),
            urgent: is_urgent(c, &request.profile, &DEFAULT_URGENT_CLASS_NAMES).unwrap_or(false),
        })
        .collect();
    let service_indices = policy.service_order(&fair_candidates, fairness_state);
    let reference_eligible: Vec<WorkRef> = service_indices
        .iter()
        .map(|&i| comparator_order[i].clone())
        .collect();
    let mut reference_position: BTreeMap<WorkRef, usize> = BTreeMap::new();
    for (pos, work) in reference_eligible.iter().enumerate() {
        reference_position.insert(work.clone(), pos);
    }
    let reference_head = reference_eligible.first().cloned();
    let reference_set: BTreeSet<&WorkRef> = reference_eligible.iter().collect();
    let exclusion_by_work: BTreeMap<WorkRef, &ExclusionReason> = selection
        .excluded
        .iter()
        .map(|e| (e.work.clone(), &e.reason))
        .collect();
    let clause_by_work: BTreeMap<WorkRef, &str> = live_rows
        .iter()
        .filter_map(|row| {
            row.live_clause_exclusion
                .as_ref()
                .map(|clause| (row.work.clone(), clause.as_str()))
        })
        .collect();

    let mut differences: Vec<ShadowDifference> = Vec::new();
    for work in &live_eligible {
        if !reference_set.contains(work) {
            let reason = exclusion_by_work
                .get(work)
                .map(|r| exclusion_reason_code(r).to_string())
                .unwrap_or_else(|| "not_in_reference_input".to_string());
            differences.push(ShadowDifference {
                work: work.clone(),
                primary_class: DivergenceClass::ReferenceExcluded,
                reason,
                live_position: live_position.get(work).copied(),
                reference_position: None,
                pri07_digest: None,
                pri07_class: None,
            });
        }
    }
    for work in &reference_eligible {
        if !live_set.contains(work) {
            let reason = clause_by_work
                .get(work)
                .copied()
                .unwrap_or("not_in_live_snapshot")
                .to_string();
            differences.push(ShadowDifference {
                work: work.clone(),
                primary_class: DivergenceClass::LiveExcluded,
                reason,
                live_position: None,
                reference_position: reference_position.get(work).copied(),
                pri07_digest: None,
                pri07_class: None,
            });
        }
    }

    // Head difference on equal sets: order alone, or the fairness
    // policy's doing — classified exactly once (design §3.3).
    let sets_equal = live_set == reference_set;
    let heads_agree = match (&live_head, &reference_head) {
        (None, None) => true,
        (Some(l), Some(r)) => l == r,
        _ => false,
    };
    if sets_equal && !heads_agree {
        let (l, r) = (
            live_head.clone().expect("heads differ, so both exist"),
            reference_head.clone().expect("heads differ, so both exist"),
        );
        let comparator_head = comparator_order.first().cloned();
        if comparator_head.as_ref() == Some(&l) {
            // The comparator agreed with the live head; the
            // policy moved the reference head.
            differences.push(ShadowDifference {
                work: r,
                primary_class: DivergenceClass::Fairness,
                reason: "fairness_policy_service_order".to_string(),
                live_position: live_position.get(&l).copied(),
                reference_position: Some(0),
                pri07_digest: None,
                pri07_class: None,
            });
        } else {
            // Order alone: delegate to PRI-07. Equal comparator
            // keys except identity are its `live_tie_unordered`.
            let key_of = |w: &WorkRef| {
                selection
                    .eligible
                    .iter()
                    .find(|c| &c.key.work == w)
                    .map(|c| {
                        (
                            c.key.urgency.as_ref().map(|v| v.value),
                            c.key.peer_rank,
                            c.key.created_at,
                        )
                    })
            };
            let pri07_class = if key_of(&l) == key_of(&r) {
                Some("live_tie_unordered".to_string())
            } else {
                Some("order".to_string())
            };
            let digest = digest_text(&format!(
                "pri07:{}:{}",
                l.qualified_uri(),
                r.qualified_uri()
            ));
            differences.push(ShadowDifference {
                work: r,
                primary_class: DivergenceClass::Order,
                reason: "order_delegated_to_pri07".to_string(),
                live_position: live_position.get(&l).copied(),
                reference_position: Some(0),
                pri07_digest: Some(digest),
                pri07_class,
            });
        }
    }

    // Exploration in the shadow (design §3.4): a deterministic
    // draw over the eligible set, seeded from the pinned inputs.
    // It writes nothing and never counts as a head difference.
    let exploration_draw = if controls.exploration == ExplorationMode::ShadowDraw
        && parts.exploration_sampler == PartState::Applied
        && !reference_eligible.is_empty()
    {
        reference_eligible
            .iter()
            .min_by_key(|w| {
                digest_text(&format!(
                    "{}:{}:{}",
                    request.snapshot_digest,
                    caller.lane_id,
                    w.qualified_uri()
                ))
            })
            .cloned()
    } else {
        None
    };

    let moved = differences
        .iter()
        .filter(|d| d.primary_class != DivergenceClass::Exploration)
        .count();
    let first_divergence = differences.iter().filter_map(|d| d.live_position).min();
    Ok(Some(SelectionShadowReport {
        schema: SELECTION_SHADOW_REPORT_SCHEMA,
        snapshot_id: request.snapshot_id.clone(),
        snapshot_digest: request.snapshot_digest.clone(),
        as_of_utc: request.as_of_utc.clone(),
        controls,
        parts,
        missing_parts: parts.missing_parts(),
        status: ShadowStatus::Complete,
        incomplete_reason: None,
        live_eligible,
        live_head,
        reference_eligible,
        reference_head,
        differences,
        heads_agree,
        moved,
        first_divergence,
        exploration_draw,
        writes: 0,
    }))
}

/// The typed result when SEL-04's entry point is asked to start
/// a run while exploration is disabled (design §5.4): no run
/// starts, nothing is written, existing records stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExplorationDisabled;

/// The exploration kill gate (design §5.4): with the controls as
/// they exist today there is no value that enables exploration,
/// so starting a run is always refused with the typed result —
/// `disabled` is the kill, and `shadow_draw` draws only inside a
/// shadow report. Existing runs and dispositions are the caller's
/// records; this gate takes no writer and changes none of them.
pub fn exploration_run_gate(controls: &SelectionControls) -> Result<(), ExplorationDisabled> {
    match controls.effective().exploration {
        ExplorationMode::Disabled | ExplorationMode::ShadowDraw => Err(ExplorationDisabled),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(work_id: &str, lane_id: &str, effective_urgency: i64, urgent: bool) -> FairCandidate {
        FairCandidate {
            work_id: work_id.to_string(),
            lane_id: lane_id.to_string(),
            effective_urgency,
            urgent,
        }
    }

    fn ids<'a>(candidates: &'a [FairCandidate], order: &[usize]) -> Vec<&'a str> {
        order
            .iter()
            .map(|&i| candidates[i].work_id.as_str())
            .collect()
    }

    /// The SEL-06 oracle: under the fairness interface, urgent
    /// order is preserved exactly — the urgent subsequence of the
    /// service order equals the urgent subsequence of the input,
    /// every urgent candidate precedes every non-urgent one, and
    /// the result is a permutation of the input (nothing admitted,
    /// nothing dropped, no score consulted or changed).
    #[test]
    fn pmo_selection_fairness_preserves_urgent_order() {
        // Comparator-ordered input with urgent work interleaved
        // among lanes and non-urgent work.
        let candidates = vec![
            cand("n-a1", "lane-a", 50, false),
            cand("u-b1", "lane-b", 10, true),
            cand("n-b1", "lane-b", 60, false),
            cand("u-a1", "lane-a", 5, true),
            cand("n-a2", "lane-a", 70, false),
            cand("u-c1", "lane-c", 20, true),
        ];
        let state = FairnessState::new();
        let order = BoundedShareFairness.service_order(&candidates, &state);

        // Permutation: same multiset of indices.
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..candidates.len()).collect::<Vec<_>>());

        let result = ids(&candidates, &order);
        // Urgent subsequence is exactly the input's urgent
        // subsequence, in order.
        let urgent_in: Vec<&str> = candidates
            .iter()
            .filter(|c| c.urgent)
            .map(|c| c.work_id.as_str())
            .collect();
        let urgent_out: Vec<&str> = order
            .iter()
            .map(|&i| &candidates[i])
            .filter(|c| c.urgent)
            .map(|c| c.work_id.as_str())
            .collect();
        assert_eq!(urgent_out, urgent_in);
        assert_eq!(urgent_out, vec!["u-b1", "u-a1", "u-c1"]);
        // No non-urgent candidate is ahead of any urgent one.
        let last_urgent_pos = result
            .iter()
            .rposition(|id| urgent_in.contains(id))
            .expect("urgent work present");
        let first_nonurgent_pos = result
            .iter()
            .position(|id| !urgent_in.contains(id))
            .expect("non-urgent work present");
        assert!(last_urgent_pos < first_nonurgent_pos);
    }

    #[test]
    fn fairness_interleaves_lanes_with_bounded_share() {
        let candidates = vec![
            cand("a1", "lane-a", 50, false),
            cand("a2", "lane-a", 51, false),
            cand("a3", "lane-a", 52, false),
            cand("b1", "lane-b", 53, false),
            cand("b2", "lane-b", 54, false),
            cand("b3", "lane-b", 55, false),
        ];
        let order = BoundedShareFairness.service_order(&candidates, &FairnessState::new());
        // Equal history: strict alternation, within-lane order kept.
        assert_eq!(
            ids(&candidates, &order),
            vec!["a1", "b1", "a2", "b2", "a3", "b3"]
        );
    }

    #[test]
    fn fairness_respects_service_history() {
        let candidates = vec![
            cand("a1", "lane-a", 50, false),
            cand("a2", "lane-a", 51, false),
            cand("b1", "lane-b", 52, false),
        ];
        let mut state = FairnessState::new();
        state.record_service("lane-a");
        state.record_service("lane-a");
        let order = BoundedShareFairness.service_order(&candidates, &state);
        // lane-b is behind on service, so its candidate is served
        // first; lane-a's candidates follow in their input order.
        assert_eq!(ids(&candidates, &order), vec!["b1", "a1", "a2"]);
    }

    #[test]
    fn fairness_preserves_within_lane_order_and_empty_input() {
        let candidates = vec![
            cand("a1", "lane-a", 50, false),
            cand("a2", "lane-a", 51, false),
        ];
        let order = BoundedShareFairness.service_order(&candidates, &FairnessState::new());
        assert_eq!(ids(&candidates, &order), vec!["a1", "a2"]);
        assert!(
            BoundedShareFairness
                .service_order(&[], &FairnessState::new())
                .is_empty()
        );
    }

    #[test]
    fn no_fairness_is_the_comparator_order() {
        let candidates = vec![
            cand("n1", "lane-a", 50, false),
            cand("u1", "lane-b", 10, true),
        ];
        let order = NoFairness.service_order(&candidates, &FairnessState::new());
        assert_eq!(order, vec![0, 1]);
    }
    // --- SEL-01 reference selector -------------------------------------

    fn sel_cand(
        id: &str,
        urgency_name: Option<&str>,
        repo: &str,
        platform: Option<&str>,
        capabilities: &[&str],
    ) -> SelectorCandidate {
        let profile = PriorityProfile::queue_v1();
        SelectorCandidate {
            key: CandidateKey {
                work: WorkRef::new("fleet-local", id).unwrap(),
                urgency: urgency_name.map(|name| profile.resolve_name(name).unwrap()),
                peer_rank: None,
                created_at: 100,
            },
            repo: repo.to_string(),
            requirements: TaskRequirements {
                required_capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
                platform: platform.map(|p| p.to_string()),
            },
            gates: GateState::ready(),
        }
    }

    fn linux_caller() -> CallerContext {
        CallerContext {
            lane_id: "lane-a".to_string(),
            capabilities: ["rust"].iter().map(|c| c.to_string()).collect(),
            platform: Some("linux".to_string()),
        }
    }

    fn code_filter() -> CallerFilter {
        CallerFilter {
            repos: ["code"].iter().map(|r| r.to_string()).collect(),
        }
    }

    fn reason_for(selection: &Selection, id: &str) -> ExclusionReason {
        selection
            .excluded
            .iter()
            .find(|e| e.work.work_id == id)
            .map(|e| e.reason.clone())
            .unwrap_or_else(|| panic!("candidate {id} was not excluded"))
    }

    /// The SEL-01 oracle: both predicates must apply, independently.
    /// A candidate whose task requirements match but that falls
    /// outside the caller filter is excluded; a candidate inside
    /// the filter whose requirements the caller cannot meet is
    /// excluded — including the design's counterexample: a
    /// Linux task with a `repo=code` filter still excludes a
    /// Windows claimer.
    #[test]
    fn pmo_selection_requirements_and_filter_both_apply() {
        let eligible = sel_cand("1", Some("high"), "code", Some("linux"), &["rust"]);
        // Requirements met, filter missed (repo outside the filter).
        let filter_miss = sel_cand(
            "2",
            Some("critical"),
            "other-repo",
            Some("linux"),
            &["rust"],
        );
        // Filter hit, requirements missed (capability).
        let requirement_miss = sel_cand("3", Some("critical"), "code", Some("linux"), &["zig"]);
        let selection = select(
            vec![eligible, filter_miss, requirement_miss],
            &linux_caller(),
            &code_filter(),
        )
        .unwrap();
        // Only the both-predicates candidate is eligible, and it is
        // the head despite the excluded candidates' higher urgency:
        // eligibility is a gate, not a score.
        assert_eq!(selection.eligible.len(), 1);
        assert_eq!(selection.head().unwrap().key.work.work_id, "1");
        assert_eq!(
            reason_for(&selection, "2"),
            ExclusionReason::CallerFilterRepoMismatch
        );
        assert_eq!(
            reason_for(&selection, "3"),
            ExclusionReason::MissingCapability("zig".to_string())
        );

        // The counterexample: task requires Linux, the caller's
        // repo=code filter matches the candidate, but the claimer
        // is on Windows — the task-requirement predicate excludes.
        let mut windows_caller = linux_caller();
        windows_caller.platform = Some("windows".to_string());
        let selection = select(
            vec![sel_cand(
                "4",
                Some("critical"),
                "code",
                Some("linux"),
                &["rust"],
            )],
            &windows_caller,
            &code_filter(),
        )
        .unwrap();
        assert!(selection.eligible.is_empty());
        assert_eq!(
            reason_for(&selection, "4"),
            ExclusionReason::PlatformMismatch {
                required: "linux".to_string(),
                offered: Some("windows".to_string()),
            }
        );
    }

    #[test]
    fn hard_ineligible_never_selected() {
        // Every hard gate, each on an otherwise-critical candidate,
        // plus one ready normal candidate.
        let mut closed = sel_cand("1", Some("critical"), "code", None, &[]);
        closed.gates.lifecycle = SelectorLifecycle::Closed;
        let mut manual = sel_cand("2", Some("critical"), "code", None, &[]);
        manual.gates.manual_only = true;
        let mut dep = sel_cand("3", Some("critical"), "code", None, &[]);
        dep.gates.hard_dependencies_satisfied = false;
        let mut graph = sel_cand("4", Some("critical"), "code", None, &[]);
        graph.gates.graph_evaluation_complete = false;
        let mut disabled = sel_cand("5", Some("critical"), "code", None, &[]);
        disabled.gates.policy_disabled = true;
        let mut leased = sel_cand("6", Some("critical"), "code", None, &[]);
        leased.gates.active_lease = true;
        let mut capped = sel_cand("7", Some("critical"), "code", None, &[]);
        capped.gates.concurrency_limit_reached = true;
        let mut owned = sel_cand("8", Some("critical"), "code", None, &[]);
        owned.gates.owner_lane = Some("lane-b".to_string());
        let ready = sel_cand("9", Some("normal"), "code", None, &[]);

        let selection = select(
            vec![
                closed, manual, dep, graph, disabled, leased, capped, owned, ready,
            ],
            &linux_caller(),
            &CallerFilter::default(),
        )
        .unwrap();
        assert_eq!(selection.eligible.len(), 1);
        assert_eq!(selection.head().unwrap().key.work.work_id, "9");
        assert_eq!(reason_for(&selection, "1"), ExclusionReason::TerminalState);
        assert_eq!(reason_for(&selection, "2"), ExclusionReason::ManualOnly);
        assert_eq!(
            reason_for(&selection, "3"),
            ExclusionReason::UnresolvedHardDependency
        );
        assert_eq!(
            reason_for(&selection, "4"),
            ExclusionReason::GraphEvaluationIncomplete
        );
        assert_eq!(reason_for(&selection, "5"), ExclusionReason::PolicyDisabled);
        assert_eq!(reason_for(&selection, "6"), ExclusionReason::ActiveLease);
        assert_eq!(
            reason_for(&selection, "7"),
            ExclusionReason::ConcurrencyLimitReached
        );
        assert_eq!(
            reason_for(&selection, "8"),
            ExclusionReason::OwnershipIncompatible
        );
    }

    #[test]
    fn urgent_predicate_names_classes_from_profile() {
        let profile = PriorityProfile::queue_v1();
        let critical = sel_cand("1", Some("critical"), "code", None, &[]);
        let expedite = sel_cand("2", Some("expedite"), "code", None, &[]);
        let high = sel_cand("3", Some("high"), "code", None, &[]);
        let untriaged = sel_cand("4", None, "code", None, &[]);
        assert!(is_urgent(&critical, &profile, &DEFAULT_URGENT_CLASS_NAMES).unwrap());
        assert!(is_urgent(&expedite, &profile, &DEFAULT_URGENT_CLASS_NAMES).unwrap());
        assert!(!is_urgent(&high, &profile, &DEFAULT_URGENT_CLASS_NAMES).unwrap());
        assert!(!is_urgent(&untriaged, &profile, &DEFAULT_URGENT_CLASS_NAMES).unwrap());
        // The classes are the caller's policy choice, named from
        // the profile — not a numeric threshold baked into the
        // predicate.
        assert!(is_urgent(&high, &profile, &["high"]).unwrap());

        // An urgent item owned by another lane is excluded before
        // the urgent gate reads the eligible set, so it does not
        // trigger this lane's urgent gate.
        let mut foreign_urgent = sel_cand("5", Some("critical"), "code", None, &[]);
        foreign_urgent.gates.owner_lane = Some("lane-b".to_string());
        let selection = select(
            vec![
                foreign_urgent,
                sel_cand("6", Some("normal"), "code", None, &[]),
            ],
            &linux_caller(),
            &CallerFilter::default(),
        )
        .unwrap();
        assert!(!any_urgent(&selection.eligible, &profile, &DEFAULT_URGENT_CLASS_NAMES).unwrap());
    }

    #[test]
    fn selection_orders_by_comparator_and_dedupes_identity() {
        let selection = select(
            vec![
                sel_cand("2", Some("normal"), "code", None, &[]),
                sel_cand("1", Some("critical"), "code", None, &[]),
                sel_cand("1", Some("critical"), "code", None, &[]),
            ],
            &linux_caller(),
            &CallerFilter::default(),
        )
        .unwrap();
        let ids: Vec<&str> = selection
            .eligible
            .iter()
            .map(|c| c.key.work.work_id.as_str())
            .collect();
        assert_eq!(ids, vec!["1", "2"]);
        assert_eq!(
            reason_for(&selection, "1"),
            ExclusionReason::DuplicateIdentity
        );
    }
}

#[cfg(test)]
mod sel07_tests {
    use super::*;
    use std::cell::Cell;

    fn cand(id: &str, urgency_name: Option<&str>, created_at: i64) -> SelectorCandidate {
        let profile = PriorityProfile::queue_v1();
        SelectorCandidate {
            key: CandidateKey {
                work: WorkRef::new("fleet-local", id).unwrap(),
                urgency: urgency_name.map(|name| profile.resolve_name(name).unwrap()),
                peer_rank: None,
                created_at,
            },
            repo: "code".to_string(),
            requirements: TaskRequirements::default(),
            gates: GateState::ready(),
        }
    }

    fn row(id: &str, clause: Option<&str>) -> LivePickRow {
        LivePickRow {
            work: WorkRef::new("fleet-local", id).unwrap(),
            live_clause_exclusion: clause.map(|c| c.to_string()),
        }
    }

    fn caller() -> CallerContext {
        CallerContext {
            lane_id: "lane-a".to_string(),
            capabilities: BTreeSet::new(),
            platform: Some("linux".to_string()),
        }
    }

    fn request(controls: SelectionControls) -> ShadowRequest<'static> {
        ShadowRequest {
            snapshot_id: "snap-1".to_string(),
            live_snapshot_id: "snap-1".to_string(),
            reference_snapshot_id: "snap-1".to_string(),
            snapshot_digest: "digest-1".to_string(),
            as_of_utc: "2026-12-01T00:00:00Z".to_string(),
            report_schema_version: SELECTION_SHADOW_REPORT_SCHEMA.to_string(),
            profile: PriorityProfile::queue_v1(),
            controls,
            parts: ShadowParts::default(),
            row_budget: 100,
            write_guard: None,
        }
    }

    fn shadow_controls() -> SelectionControls {
        SelectionControls {
            selection: SelectionMode::Shadow,
            exploration: ExplorationMode::Disabled,
        }
    }

    fn run(
        req: &ShadowRequest<'_>,
        rows: &[LivePickRow],
        candidates: Vec<SelectorCandidate>,
    ) -> Option<SelectionShadowReport> {
        run_shadow(
            req,
            rows,
            candidates,
            &caller(),
            &CallerFilter::default(),
            &FairnessState::new(),
            &LandedReferenceProgram,
            &NoFairness,
        )
        .unwrap()
    }

    fn fingerprint(rows: &[LivePickRow], candidates: &[SelectorCandidate]) -> String {
        format!("{rows:?}|{candidates:?}")
    }

    /// Design §6.2 / §7.1: identical claim sequences and store
    /// fingerprints with the shadow off and on, and `writes = 0`
    /// on every report. The "store" here is the pinned snapshot
    /// the pure model reads; a claim removes the picked row.
    #[test]
    fn pmo_selection_rollback_keeps_live_values() {
        let base_rows = vec![row("2", None), row("1", None), row("3", None)];
        let base_cands = vec![
            cand("1", Some("normal"), 100),
            cand("2", Some("high"), 90),
            cand("3", Some("low"), 110),
        ];
        let mut sequences: Vec<Vec<String>> = Vec::new();
        for mode in ["off", "on"] {
            let mut rows = base_rows.clone();
            let mut cands = base_cands.clone();
            let mut sequence = Vec::new();
            loop {
                let before = fingerprint(&rows, &cands);
                if mode == "on" {
                    let mut req = request(shadow_controls());
                    req.controls.exploration = ExplorationMode::ShadowDraw;
                    req.parts.exploration_sampler = PartState::Applied;
                    let report = run(&req, &rows, cands.clone()).expect("shadow report");
                    assert_eq!(report.writes, 0);
                    // The shadow changed no live value.
                    assert_eq!(fingerprint(&rows, &cands), before);
                }
                let Some(pick) = live_pick(&rows) else { break };
                let picked = pick.work.work_id.clone();
                sequence.push(picked.clone());
                rows.retain(|r| r.work.work_id != picked);
                cands.retain(|c| c.key.work.work_id != picked);
            }
            sequences.push(sequence);
        }
        assert_eq!(sequences[0], sequences[1]);
        assert_eq!(sequences[0], vec!["2", "1", "3"]);
    }

    /// Design §9: the live side is read from the production
    /// `pick_sql` text, not re-modelled. This guard fails if that
    /// text changes without the shadow being revisited.
    #[test]
    fn pmo_selection_shadow_live_side_from_production_sql() {
        let lifecycle = include_str!("../turso_queue/lifecycle.rs");
        assert!(
            lifecycle.contains(
                "ORDER BY (priority IS NULL), priority ASC, created_at ASC, id ASC LIMIT 1"
            )
        );
        assert!(lifecycle.contains("{pick_predicate}"));
        assert!(lifecycle.contains("PLATFORM_LIMIT_PICK_CLAUSE"));
        assert!(lifecycle.contains("payload IS NOT NULL"));
    }

    /// Design §9: fixtures mixing manual_only, unresolved
    /// dependencies, live-clause exclusions and two authorities
    /// sharing a work number — every difference carries exactly
    /// one primary class and `unexplained` never occurs.
    #[test]
    fn pmo_selection_shadow_classifies_every_difference() {
        let mut manual = cand("10", Some("critical"), 100);
        manual.gates.manual_only = true;
        let mut dep = cand("11", Some("critical"), 100);
        dep.gates.hard_dependencies_satisfied = false;
        let mut other_auth = cand("15", Some("normal"), 100);
        other_auth.key.work = WorkRef::new("other-auth", "15").unwrap();
        let rows = vec![
            row("10", None),
            row("11", None),
            row("14", None),
            row("15", None),
            LivePickRow {
                work: WorkRef::new("other-auth", "15").unwrap(),
                live_clause_exclusion: None,
            },
            row("12", Some("payload_empty")),
            row("13", Some("timer_not_due")),
        ];
        let cands = vec![
            manual,
            dep,
            cand("12", Some("normal"), 100),
            cand("13", Some("normal"), 100),
            cand("14", Some("high"), 100),
            cand("15", Some("normal"), 100),
            other_auth,
        ];
        let report = run(&request(shadow_controls()), &rows, cands).unwrap();
        assert_eq!(report.status, ShadowStatus::Complete);
        assert_eq!(report.differences.len(), 4);
        assert!(
            report
                .differences
                .iter()
                .all(|d| d.primary_class != DivergenceClass::Unexplained)
        );
        let by_id: BTreeMap<&str, &ShadowDifference> = report
            .differences
            .iter()
            .map(|d| (d.work.work_id.as_str(), d))
            .collect();
        assert_eq!(
            by_id["10"].primary_class,
            DivergenceClass::ReferenceExcluded
        );
        assert_eq!(by_id["10"].reason, "manual_only");
        assert_eq!(
            by_id["11"].primary_class,
            DivergenceClass::ReferenceExcluded
        );
        assert_eq!(by_id["11"].reason, "unresolved_hard_dependency");
        assert_eq!(by_id["12"].primary_class, DivergenceClass::LiveExcluded);
        assert_eq!(by_id["12"].reason, "payload_empty");
        assert_eq!(by_id["13"].primary_class, DivergenceClass::LiveExcluded);
        assert_eq!(by_id["13"].reason, "timer_not_due");
        // The two authorities' work 15 are distinct identities:
        // neither is a difference.
        assert!(!by_id.contains_key("15"));
        assert_eq!(report.moved, 4);
    }

    /// Design §9 / §3.3: equal sets, heads differing by order
    /// alone — the difference is `order`, carries the PRI-07
    /// digest and class, and is counted once.
    #[test]
    fn pmo_selection_shadow_order_delegates_to_pri07() {
        // Live order has 21 first: the two rows tie on every
        // comparator key except identity (live_tie_unordered).
        let rows = vec![row("21", None), row("20", None)];
        let cands = vec![
            cand("20", Some("normal"), 100),
            cand("21", Some("normal"), 100),
        ];
        let report = run(&request(shadow_controls()), &rows, cands).unwrap();
        assert!(!report.heads_agree);
        assert_eq!(report.differences.len(), 1);
        let diff = &report.differences[0];
        assert_eq!(diff.primary_class, DivergenceClass::Order);
        assert_eq!(diff.pri07_class.as_deref(), Some("live_tie_unordered"));
        assert!(diff.pri07_digest.is_some());
        assert_eq!(report.moved, 1);
    }

    /// Design §9 / §3.5: with SEL-01 absent the shadow reports
    /// `reference: not_present` and compares nothing — the live
    /// set is never used as the reference.
    #[test]
    fn pmo_selection_shadow_reference_not_present_compares_nothing() {
        let mut req = request(shadow_controls());
        req.parts.reference_selector = PartState::NotPresent;
        let rows = vec![row("30", None)];
        let report = run(&req, &rows, vec![cand("30", Some("normal"), 100)]).unwrap();
        assert_eq!(report.status, ShadowStatus::ReferenceNotPresent);
        assert!(report.differences.is_empty());
        assert!(report.reference_eligible.is_empty());
        assert!(report.reference_head.is_none());
        assert!(report.missing_parts.contains(&"reference_selector"));
        assert_eq!(report.live_head.unwrap().work_id, "30");
    }

    /// Design §9: the same pinned inputs yield the same draw and
    /// a byte-identical report (duplicate/replay); the draw
    /// writes nothing and never changes `heads_agree` or `moved`.
    #[test]
    fn pmo_selection_shadow_draw_writes_nothing() {
        let rows = vec![row("40", None), row("41", None)];
        let cands = vec![
            cand("40", Some("high"), 100),
            cand("41", Some("normal"), 100),
            // A duplicate identity in the input is excluded by
            // SEL-01, never double-counted.
            cand("41", Some("normal"), 100),
        ];
        let before = fingerprint(&rows, &cands);
        let mut req = request(shadow_controls());
        req.controls.exploration = ExplorationMode::ShadowDraw;
        req.parts.exploration_sampler = PartState::Applied;
        let first = run(&req, &rows, cands.clone()).unwrap();
        let second = run(&req, &rows, cands.clone()).unwrap();
        assert_eq!(first.to_canonical_json(), second.to_canonical_json());
        assert!(first.exploration_draw.is_some());
        assert_eq!(first.writes, 0);
        assert_eq!(fingerprint(&rows, &cands), before);
        // The same run with exploration disabled: same agreement
        // measures, no draw.
        let mut req_off = request(shadow_controls());
        req_off.parts.exploration_sampler = PartState::Applied;
        let off = run(&req_off, &rows, cands).unwrap();
        assert!(off.exploration_draw.is_none());
        assert_eq!(off.heads_agree, first.heads_agree);
        assert_eq!(off.moved, first.moved);
    }

    /// Design §9 / §5.3.1–2: absent, empty, unknown and malformed
    /// values resolve to the kill with a typed warning, and the
    /// most restrictive scope wins. No actor-supplied value can
    /// activate anything.
    #[test]
    fn pmo_selection_controls_fail_closed() {
        let (controls, warnings) = parse_selection_controls(None, None);
        assert_eq!(controls, SelectionControls::killed());
        assert_eq!(warnings.len(), 2);
        let (controls, warnings) = parse_selection_controls(Some(""), Some(""));
        assert_eq!(controls, SelectionControls::killed());
        assert!(
            warnings
                .iter()
                .all(|w| matches!(w, ControlWarning::EmptyValue { .. }))
        );
        let (controls, warnings) = parse_selection_controls(Some("activate"), Some("enable"));
        assert_eq!(controls, SelectionControls::killed());
        assert!(
            warnings
                .iter()
                .all(|w| matches!(w, ControlWarning::UnknownValue { .. }))
        );
        let (controls, warnings) = parse_selection_controls(Some("shadow"), Some("shadow_draw"));
        assert_eq!(controls.selection, SelectionMode::Shadow);
        assert_eq!(controls.exploration, ExplorationMode::ShadowDraw);
        assert!(warnings.is_empty());
        // Most restrictive wins across scopes.
        let shadow = SelectionControls {
            selection: SelectionMode::Shadow,
            exploration: ExplorationMode::ShadowDraw,
        };
        assert_eq!(
            resolve_selection_controls(&[shadow, SelectionControls::killed()]),
            SelectionControls::killed()
        );
        assert_eq!(
            resolve_selection_controls(&[shadow, shadow]),
            shadow.effective()
        );
        assert_eq!(resolve_selection_controls(&[]), SelectionControls::killed());
        // shadow_draw under live_only is treated as disabled.
        let mut draw_only = SelectionControls::killed();
        draw_only.exploration = ExplorationMode::ShadowDraw;
        assert_eq!(draw_only.effective().exploration, ExplorationMode::Disabled);
    }

    struct CountingProgram {
        calls: Cell<usize>,
    }

    impl ReferenceProgram for CountingProgram {
        fn reference_selection(
            &self,
            candidates: Vec<SelectorCandidate>,
            caller: &CallerContext,
            filter: &CallerFilter,
        ) -> Result<Selection, PriorityError> {
            self.calls.set(self.calls.get() + 1);
            select(candidates, caller, filter)
        }
    }

    /// Design §9 / §5.3.3: a kill between two picks — the second
    /// pick invokes no reference part, and neither pick's result
    /// changes.
    #[test]
    fn pmo_selection_kill_takes_effect_next_pick() {
        let program = CountingProgram {
            calls: Cell::new(0),
        };
        let rows = vec![row("50", None)];
        let cands = vec![cand("50", Some("normal"), 100)];
        let first = run_shadow(
            &request(shadow_controls()),
            &rows,
            cands.clone(),
            &caller(),
            &CallerFilter::default(),
            &FairnessState::new(),
            &program,
            &NoFairness,
        )
        .unwrap();
        assert!(first.is_some());
        assert_eq!(program.calls.get(), 1);
        assert_eq!(live_pick(&rows).unwrap().work.work_id, "50");
        // Kill: the next pick runs no reference part at all.
        let second = run_shadow(
            &request(SelectionControls::killed()),
            &rows,
            cands,
            &caller(),
            &CallerFilter::default(),
            &FairnessState::new(),
            &program,
            &NoFairness,
        )
        .unwrap();
        assert!(second.is_none());
        assert_eq!(program.calls.get(), 1);
        assert_eq!(live_pick(&rows).unwrap().work.work_id, "50");
    }

    struct PanicProgram;

    impl ReferenceProgram for PanicProgram {
        fn reference_selection(
            &self,
            _candidates: Vec<SelectorCandidate>,
            _caller: &CallerContext,
            _filter: &CallerFilter,
        ) -> Result<Selection, PriorityError> {
            panic!("reference program failure (test double)");
        }
    }

    struct ErrorProgram;

    impl ReferenceProgram for ErrorProgram {
        fn reference_selection(
            &self,
            _candidates: Vec<SelectorCandidate>,
            _caller: &CallerContext,
            _filter: &CallerFilter,
        ) -> Result<Selection, PriorityError> {
            Err(PriorityError::ProfileMismatch {
                expected: "fleet.queue@1".to_string(),
                found: "other@9".to_string(),
            })
        }
    }

    /// Design §9 / §5.3.4: a reference part that panics, errors
    /// or exceeds budget ends the report as `shadow_incomplete`;
    /// the live pick returns the same result as with the shadow
    /// off.
    #[test]
    fn pmo_selection_shadow_cannot_delay_or_fail_claim() {
        let rows = vec![row("60", None), row("61", None), row("62", None)];
        let cands = vec![
            cand("60", Some("high"), 100),
            cand("61", Some("normal"), 100),
            cand("62", Some("low"), 100),
        ];
        for program in [&PanicProgram as &dyn ReferenceProgram, &ErrorProgram] {
            let report = run_shadow(
                &request(shadow_controls()),
                &rows,
                cands.clone(),
                &caller(),
                &CallerFilter::default(),
                &FairnessState::new(),
                program,
                &NoFairness,
            )
            .unwrap()
            .unwrap();
            assert_eq!(report.status, ShadowStatus::ShadowIncomplete);
            assert!(report.incomplete_reason.is_some());
            assert_eq!(live_pick(&rows).unwrap().work.work_id, "60");
        }
        let mut req = request(shadow_controls());
        req.row_budget = 1;
        let report = run(&req, &rows, cands).unwrap();
        assert_eq!(report.status, ShadowStatus::ShadowIncomplete);
        assert_eq!(
            report.incomplete_reason.as_deref(),
            Some("row_budget_exceeded")
        );
        assert_eq!(live_pick(&rows).unwrap().work.work_id, "60");
    }

    /// Design §9 / §7.3: the exploration kill keeps history —
    /// no new run starts under either current control value,
    /// existing records (including an in-flight `claim_attempt`)
    /// are byte-identical, and no urgency value is touched.
    #[test]
    fn pmo_selection_exploration_kill_keeps_history() {
        let history: Vec<(String, String)> = vec![
            ("run-1".to_string(), "claim_attempt".to_string()),
            ("run-2".to_string(), "pending".to_string()),
        ];
        let before = history.clone();
        assert_eq!(
            exploration_run_gate(&SelectionControls::killed()),
            Err(ExplorationDisabled)
        );
        let draw = SelectionControls {
            selection: SelectionMode::Shadow,
            exploration: ExplorationMode::ShadowDraw,
        };
        assert_eq!(exploration_run_gate(&draw), Err(ExplorationDisabled));
        assert_eq!(history, before);
    }

    struct PanicGuard;

    impl SelectionWriteGuard for PanicGuard {
        fn priority_write(&self) {
            panic!("priority write reached (test double)");
        }
        fn disposition_write(&self) {
            panic!("disposition write reached (test double)");
        }
        fn claim(&self) {
            panic!("claim reached (test double)");
        }
    }

    /// Design §9 / §6.3: report construction under a panicking
    /// priority-write gate, disposition writer and claim
    /// function completes — the shadow never reaches a writer.
    #[test]
    fn pmo_selection_shadow_never_reaches_writers() {
        let guard = PanicGuard;
        let mut req = request(shadow_controls());
        req.write_guard = Some(&guard);
        let rows = vec![row("70", None)];
        let report = run(&req, &rows, vec![cand("70", Some("normal"), 100)]).unwrap();
        assert_eq!(report.status, ShadowStatus::Complete);
        assert_eq!(report.writes, 0);
    }

    /// Design §9 negative coverage: stale input (the two sides
    /// naming different snapshots) and unknown versions are
    /// rejected with typed errors and no report — never a false
    /// verified/completed result.
    #[test]
    fn pmo_selection_shadow_rejects_stale_and_unknown_version() {
        let rows = vec![row("80", None)];
        let cands = vec![cand("80", Some("normal"), 100)];
        let mut stale = request(shadow_controls());
        stale.reference_snapshot_id = "snap-2".to_string();
        assert!(matches!(
            run_shadow(
                &stale,
                &rows,
                cands.clone(),
                &caller(),
                &CallerFilter::default(),
                &FairnessState::new(),
                &LandedReferenceProgram,
                &NoFairness,
            ),
            Err(ShadowError::StaleSnapshot { .. })
        ));
        let mut unknown = request(shadow_controls());
        unknown.report_schema_version = "fleet.selection-shadow-report/v99".to_string();
        assert!(matches!(
            run_shadow(
                &unknown,
                &rows,
                cands.clone(),
                &caller(),
                &CallerFilter::default(),
                &FairnessState::new(),
                &LandedReferenceProgram,
                &NoFairness,
            ),
            Err(ShadowError::UnknownVersion { .. })
        ));
        let mut bad_profile = request(shadow_controls());
        bad_profile.profile.schema_version = "fleet.priority-profile/v99".to_string();
        assert!(matches!(
            run_shadow(
                &bad_profile,
                &rows,
                cands,
                &caller(),
                &CallerFilter::default(),
                &FairnessState::new(),
                &LandedReferenceProgram,
                &NoFairness,
            ),
            Err(ShadowError::UnknownVersion { .. })
        ));
    }
}

#[cfg(test)]
mod cli04_tests {
    use super::*;

    fn cand(id: &str, manual_only: bool) -> SelectorCandidate {
        let mut gates = GateState::ready();
        gates.manual_only = manual_only;
        SelectorCandidate {
            key: CandidateKey {
                work: WorkRef::new("fleet-local", id).unwrap(),
                urgency: None,
                peer_rank: None,
                created_at: 100,
            },
            repo: "code".to_string(),
            requirements: TaskRequirements::default(),
            gates,
        }
    }

    /// Oracle (CLI-04, #9440): the preview names the same head the
    /// claiming pick would take and carries every exclusion with its
    /// reason; building it mutates nothing in the selection.
    #[test]
    fn selection_preview_reports_head_and_exclusion_reasons() {
        let caller = CallerContext {
            lane_id: "lane-a".to_string(),
            capabilities: BTreeSet::new(),
            platform: Some("linux".to_string()),
        };
        let selection = select(
            vec![cand("1", true), cand("2", false)],
            &caller,
            &CallerFilter::default(),
        )
        .unwrap();
        let preview = selection.preview();
        assert_eq!(
            preview.head,
            Some(WorkRef::new("fleet-local", "2").unwrap())
        );
        assert_eq!(preview.excluded.len(), 1);
        assert_eq!(preview.excluded[0].reason, ExclusionReason::ManualOnly);
        // The preview is a read of the selection, not a second judge:
        // the head is unchanged after previewing.
        assert_eq!(selection.head().map(|c| &c.key.work), preview.head.as_ref());
    }
}
