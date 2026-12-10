//! V2 work-item lifecycle state and the compatibility crosswalk from
//! the stored Fleet queue task states (#9501, slice CLI-01 under the
//! #9206 design).
//!
//! This module is deliberately a pure model: it names the V2 workflow
//! states, the candidate transition table from the #9206 design (§3),
//! and the loss-aware projection of each stored queue `tasks.status`
//! value onto the workflow dimension. It performs no I/O, renames no
//! stored value, and adopts nothing at runtime. The queue keeps its
//! current vocabulary; this crosswalk is the contract a future V2
//! adapter must follow.
//!
//! Loss-aware means every projection declares what it does not carry.
//! A source state either projects with its losses named, projects only
//! when named evidence is present (conditional), or is explicitly
//! unmapped with the reason recorded. The source state is preserved
//! verbatim on every mapping, so no projection can silently rename or
//! drop it.

use super::contracts::{Outcome, WorkRef};

/// One stored Fleet queue task state: a value of `tasks.status` in the
/// queue store (schema default `queued`). These spellings are the
/// compatibility surface — never rename them here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QueueState {
    /// Waiting to be claimed (the stored default).
    Queued,
    /// A worker holds a live claim/lease on the task.
    Claimed,
    /// Parked until a wake time or an explicit wake.
    Parked,
    /// Blocked, by a hard dependency or manually.
    Blocked,
    /// Ownership was transferred to another worker.
    HandedOff,
    /// The queue closed the task as done.
    Done,
    /// Terminal: cancelled by an authorized actor.
    Cancelled,
    /// Terminal: failed.
    Failed,
}

impl QueueState {
    /// Every stored queue task state, in lifecycle order.
    pub const ALL: [Self; 8] = [
        Self::Queued,
        Self::Claimed,
        Self::Parked,
        Self::Blocked,
        Self::HandedOff,
        Self::Done,
        Self::Cancelled,
        Self::Failed,
    ];

    /// The stored spelling of this state.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Claimed => "claimed",
            Self::Parked => "parked",
            Self::Blocked => "blocked",
            Self::HandedOff => "handed_off",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    /// Parse a stored `tasks.status` value. Unknown spellings —
    /// including unratified proposal vocabulary such as `in_progress`
    /// — return `None`; a stored value is never silently renamed.
    pub fn from_stored(value: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|state| state.as_str() == value)
    }
}

/// A V2 workflow state: the lifecycle phase of a canonical work item
/// (#9206 design §3). Workflow is one of four independent dimensions;
/// readiness, ownership/execution, and remote-resource state are
/// separate dimensions and are not encoded here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkflowState {
    /// Exists and is not yet active.
    Open,
    /// Claimed and being worked.
    Active,
    /// Suspended with ownership released; resumable.
    Parked,
    /// Waiting on a blocker.
    Blocked,
    /// Completion intent recorded; remote effects being verified.
    Completing,
    /// Terminal: all required effects verified complete.
    Completed,
    /// Terminal: cancelled.
    Cancelled,
    /// Terminal: failed.
    Failed,
}

impl WorkflowState {
    /// Every V2 workflow state, in lifecycle order.
    pub const ALL: [Self; 8] = [
        Self::Open,
        Self::Active,
        Self::Parked,
        Self::Blocked,
        Self::Completing,
        Self::Completed,
        Self::Cancelled,
        Self::Failed,
    ];

    /// The canonical V2 spelling of this state.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Active => "active",
            Self::Parked => "parked",
            Self::Blocked => "blocked",
            Self::Completing => "completing",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    /// Terminal states admit no further transitions.
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Cancelled | Self::Failed)
    }
}

/// The candidate V2 transition table, from the #9206 design §3
/// transition matrix. Transitions are validated against this table,
/// never by arbitrary assignment. Terminal states have no outgoing
/// edges, and no state transitions to itself.
pub const TRANSITIONS: &[(WorkflowState, WorkflowState)] = &[
    (WorkflowState::Open, WorkflowState::Active),
    (WorkflowState::Open, WorkflowState::Blocked),
    (WorkflowState::Open, WorkflowState::Cancelled),
    (WorkflowState::Open, WorkflowState::Failed),
    (WorkflowState::Active, WorkflowState::Parked),
    (WorkflowState::Active, WorkflowState::Blocked),
    (WorkflowState::Active, WorkflowState::Completing),
    (WorkflowState::Active, WorkflowState::Cancelled),
    (WorkflowState::Active, WorkflowState::Failed),
    (WorkflowState::Parked, WorkflowState::Active),
    (WorkflowState::Parked, WorkflowState::Cancelled),
    (WorkflowState::Parked, WorkflowState::Failed),
    (WorkflowState::Blocked, WorkflowState::Open),
    (WorkflowState::Blocked, WorkflowState::Active),
    (WorkflowState::Blocked, WorkflowState::Cancelled),
    (WorkflowState::Blocked, WorkflowState::Failed),
    (WorkflowState::Completing, WorkflowState::Completed),
    (WorkflowState::Completing, WorkflowState::Cancelled),
    (WorkflowState::Completing, WorkflowState::Failed),
];

/// Whether the V2 transition table admits `from -> to`.
pub fn is_valid_transition(from: WorkflowState, to: WorkflowState) -> bool {
    TRANSITIONS.contains(&(from, to))
}

/// How far a queue-to-workflow projection can be trusted to mean what
/// it says. Every mapping declares its fidelity; nothing is implicit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappingFidelity {
    /// The workflow state has the same phase meaning as the source
    /// state; no dimension is collapsed and nothing material is lost.
    Exact,
    /// The projection holds, but the named losses on the mapping are
    /// information the workflow state does not carry.
    Lossy,
    /// The projection holds only when the evidence named on the
    /// mapping is present; without it the source state is explicitly
    /// unmapped rather than projected on a guess.
    Conditional,
}

/// Evidence a projection may consult. Evidence is supplied by the
/// caller from authoritative records; it is never inferred from the
/// queue state itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProjectionEvidence {
    /// A completion receipt for the task was authoritatively verified.
    /// The #9206 design (§3) allows queue `done` to support workflow
    /// `completed` only with this receipt.
    pub verified_completion_receipt: bool,
}

/// The loss-aware projection of one stored queue state onto the V2
/// workflow dimension. `source` is always the exact input state, so
/// the projection preserves the source state verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateMapping {
    /// The source queue state, preserved verbatim.
    pub source: QueueState,
    /// The projected workflow state, or `None` when the source state
    /// is explicitly unmapped under the supplied evidence.
    pub workflow: Option<WorkflowState>,
    /// The declared fidelity of this projection.
    pub fidelity: MappingFidelity,
    /// Information the workflow state does not carry, named one loss
    /// per entry. Empty only for `Exact` projections.
    pub losses: &'static [&'static str],
    /// The evidence a `Conditional` projection requires, when any.
    pub requires: Option<&'static str>,
    /// Why the source state is unmapped, when `workflow` is `None`.
    pub unmapped_reason: Option<&'static str>,
}

/// Provenance attached to one observed projection dimension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionProvenance {
    /// The authoritative source that supplied this dimension.
    pub source: String,
    /// When the source observation was made, when available.
    pub observed_at: Option<String>,
    /// Source version or revision, when available.
    pub version: Option<String>,
}

/// An observed value and its provenance, or an explicit unknown with
/// provenance describing what was queried and why no value is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionObservation<T> {
    Known {
        value: T,
        provenance: ProjectionProvenance,
    },
    Unknown {
        provenance: ProjectionProvenance,
    },
}

/// Readiness is independent of workflow lifecycle state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadinessProjection {
    pub eligible: bool,
    pub reasons: Vec<String>,
}

/// Claim and execution evidence remain separate from workflow state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnershipExecutionProjection {
    pub owner: Option<String>,
    pub session: Option<String>,
    pub lease_generation: Option<u64>,
    pub lease_expires_at: Option<String>,
    pub execution: ExecutionState,
}

/// Execution evidence does not follow from a live lease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecutionState {
    NotStarted,
    Requested,
    Delivered,
    Acknowledged,
    Started,
    Checkpointed,
    Terminal,
}

/// A provider-native linked resource observation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteResourceProjection {
    pub kind: String,
    pub identity: String,
    pub state: String,
}

/// Read-only aggregate projection. Its four independent dimensions
/// carry source provenance and can remain unknown without guessing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkInspection {
    pub identity: WorkRef,
    pub workflow: ProjectionObservation<StateMapping>,
    pub readiness: ProjectionObservation<ReadinessProjection>,
    pub ownership_execution: ProjectionObservation<OwnershipExecutionProjection>,
    pub remote_resources: ProjectionObservation<Vec<RemoteResourceProjection>>,
}

/// A lookup failure never substitutes a nearby result for the requested
/// work identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkInspectionLookupError {
    NotFoundById {
        work_id: String,
    },
    NotFoundByRef {
        requested: WorkRef,
    },
    Ambiguous {
        work_id: String,
        authorities: Vec<String>,
    },
}

/// Resolve an unqualified work ID only when it names exactly one
/// authority in the supplied read set. Cross-authority collisions are
/// rejected instead of selecting the first result.
pub fn resolve_work_inspection_by_id<'a>(
    work_id: &str,
    inspections: &'a [WorkInspection],
) -> Result<&'a WorkInspection, WorkInspectionLookupError> {
    let matches: Vec<&WorkInspection> = inspections
        .iter()
        .filter(|inspection| inspection.identity.work_id == work_id)
        .collect();
    match matches.as_slice() {
        [] => Err(WorkInspectionLookupError::NotFoundById {
            work_id: work_id.to_string(),
        }),
        [inspection] => Ok(*inspection),
        _ => {
            let mut authorities: Vec<String> = matches
                .iter()
                .map(|inspection| inspection.identity.authority_id.clone())
                .collect();
            authorities.sort();
            authorities.dedup();
            Err(WorkInspectionLookupError::Ambiguous {
                work_id: work_id.to_string(),
                authorities,
            })
        }
    }
}

/// Resolve a fully qualified identity by exact pair equality. A result
/// with the same numeric ID in another authority is never returned.
pub fn resolve_work_inspection_by_ref<'a>(
    requested: &WorkRef,
    inspections: &'a [WorkInspection],
) -> Result<&'a WorkInspection, WorkInspectionLookupError> {
    let mut matches = inspections
        .iter()
        .filter(|inspection| inspection.identity == *requested);
    let Some(inspection) = matches.next() else {
        return Err(WorkInspectionLookupError::NotFoundByRef {
            requested: requested.clone(),
        });
    };
    if matches.next().is_some() {
        return Err(WorkInspectionLookupError::Ambiguous {
            work_id: requested.work_id.clone(),
            authorities: vec![requested.authority_id.clone()],
        });
    }
    Ok(inspection)
}

/// Project one stored queue state onto the V2 workflow dimension,
/// loss-aware: each source state maps with its losses (or its required
/// evidence) declared, or is explicitly unmapped with a reason.
pub fn map_queue_state(source: QueueState, evidence: ProjectionEvidence) -> StateMapping {
    let exact = |workflow| StateMapping {
        source,
        workflow: Some(workflow),
        fidelity: MappingFidelity::Exact,
        losses: &[],
        requires: None,
        unmapped_reason: None,
    };
    let lossy = |workflow, losses| StateMapping {
        source,
        workflow: Some(workflow),
        fidelity: MappingFidelity::Lossy,
        losses,
        requires: None,
        unmapped_reason: None,
    };
    match source {
        // #9206 §3: queue `queued` can project workflow `open`. The
        // workflow phase does not carry queue scheduling detail.
        QueueState::Queued => lossy(
            WorkflowState::Open,
            &[
                "attempt count and retry budget are queue scheduling detail the workflow phase does not carry",
                "a pending not_before wake time is not represented in the workflow dimension",
            ],
        ),
        // A claim is principally ownership, not workflow (#9206 §3):
        // projecting to `active` collapses the ownership/execution
        // dimension into the workflow dimension.
        QueueState::Claimed => lossy(
            WorkflowState::Active,
            &[
                "a claim is ownership, not proof a session started; the projection asserts the active phase without the execution dimension",
                "lease holder identity and lease generation/expiry are not carried by the workflow state",
            ],
        ),
        QueueState::Parked => exact(WorkflowState::Parked),
        // #9206 §3: dependency-blocked and manually blocked need a
        // source/reason distinction the workflow state alone lacks.
        QueueState::Blocked => lossy(
            WorkflowState::Blocked,
            &[
                "the blocker source — hard dependency vs manual block — is not distinguished by the workflow state alone",
            ],
        ),
        // A handoff changes ownership, not phase: the work remains
        // active, but the transfer itself is an ownership-dimension
        // fact the workflow state does not record.
        QueueState::HandedOff => lossy(
            WorkflowState::Active,
            &[
                "the handoff event and the previous owner are ownership-dimension facts the workflow state does not record",
                "the receiving claim's lease generation is not carried by the workflow state",
            ],
        ),
        // #9206 §3: queue `done` may support workflow `completed`
        // only with a verified completion receipt. Without one the
        // state is explicitly unmapped — never guessed.
        QueueState::Done => {
            let requires = Some("verified completion receipt");
            if evidence.verified_completion_receipt {
                StateMapping {
                    source,
                    workflow: Some(WorkflowState::Completed),
                    fidelity: MappingFidelity::Conditional,
                    losses: &[
                        "how the remote effects were verified lives on the completion receipt, not in either state",
                    ],
                    requires,
                    unmapped_reason: None,
                }
            } else {
                StateMapping {
                    source,
                    workflow: None,
                    fidelity: MappingFidelity::Conditional,
                    losses: &[],
                    requires,
                    unmapped_reason: Some(
                        "queue `done` without a verified completion receipt must not project to workflow `completed`",
                    ),
                }
            }
        }
        QueueState::Cancelled => exact(WorkflowState::Cancelled),
        QueueState::Failed => exact(WorkflowState::Failed),
    }
}

// ---------------------------------------------------------------------
// Claim eligibility: the REL-01 compatibility model (#9512, against the
// #9178 claim/manual/take-over/resume semantics, FDR-0001..FDR-0004).
//
// This is a pure reference model of WHICH claim door may take WHICH
// stored row. It names two contracts side by side: `Current`, which
// mirrors the queue's claim code on main (`turso_queue::claim`:
// `default_pick_predicate`, `by_id_claimable`, `transfer_refusal`,
// `task_requirements_unmet`), and `Fdr9178`, the accepted #9178
// target. Where they differ is the compatibility table in
// doc/2026-11-25T01-23-08Z_design_rel01_claim_lease_compat_9512/note.md.
// The model performs no I/O and adds no field, column or verb.
// ---------------------------------------------------------------------

/// Which claim contract to evaluate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimContract {
    /// The queue's claim behaviour on main today.
    Current,
    /// The accepted #9178 contract (FDR-0001..FDR-0004).
    Fdr9178,
}

/// The door a claim comes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimPath {
    /// A lane's automatic pick: priority order over the one queue.
    Automatic,
    /// An explicit claim of one task by id (FDR-0002).
    /// `owner_override` is the recorded manual-claim override, which
    /// exists only under the #9178 contract.
    ById { owner_override: bool },
    /// Moving a live claim to the claimer. Today this is the #8210
    /// transfer, which the holder gives away by naming its own
    /// session; under #9178 it is `--take-over` (FDR-0003), which the
    /// claimer may invoke without the holder's consent.
    TakeOver { holder_consents: bool },
}

/// The claim currently held on a row, as its lease fields show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimHold {
    /// No claim (any status other than `claimed`).
    None,
    /// A claim whose lease has not lapsed.
    Live { by_requester: bool },
    /// A `claimed` row whose lease lapsed but which the sweep
    /// (`expire_leases`) has not yet returned to queued or the sink.
    Expired,
}

/// A task's own declared requirements (payload `requires`). An absent
/// requirement is met by every claimer; that is the default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TaskRequirements<'a> {
    pub platform: Option<&'a str>,
    pub lane: Option<&'a str>,
    pub pool: Option<&'a str>,
    pub model: Option<&'a str>,
}

/// The claimer's identity, used only to satisfy a task's requirements.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClaimerAttrs<'a> {
    pub platform: Option<&'a str>,
    pub lane: Option<&'a str>,
    pub pool: Option<&'a str>,
    pub model: Option<&'a str>,
}

impl TaskRequirements<'_> {
    /// The first requirement the claimer does not meet. A claimer
    /// that does not declare a required attribute does not meet it.
    pub fn unmet(&self, claimer: &ClaimerAttrs<'_>) -> Option<&'static str> {
        let pairs = [
            ("platform", self.platform, claimer.platform),
            ("lane", self.lane, claimer.lane),
            ("pool", self.pool, claimer.pool),
            ("model", self.model, claimer.model),
        ];
        pairs
            .into_iter()
            .find(|(_, wanted, have)| wanted.is_some() && wanted != have)
            .map(|(name, _, _)| name)
    }
}

/// The task facts a claim filter reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TaskMeta<'a> {
    pub repo: &'a str,
    pub queue: &'a str,
    pub labels: &'a [&'a str],
}

/// The claimer's filter, reduced to the conjunction of equality terms
/// the reference model needs (the full grammar stays in
/// `turso_queue::claim`). An empty filter matches every task; that is
/// the default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClaimFilter<'a> {
    pub repo: Option<&'a str>,
    pub queue: Option<&'a str>,
    pub label: Option<&'a str>,
}

impl ClaimFilter<'_> {
    pub fn is_empty(&self) -> bool {
        self.repo.is_none() && self.queue.is_none() && self.label.is_none()
    }

    pub fn matches(&self, meta: &TaskMeta<'_>) -> bool {
        self.repo.map_or(true, |r| r == meta.repo)
            && self.queue.map_or(true, |q| q == meta.queue)
            && self.label.map_or(true, |l| meta.labels.contains(&l))
    }
}

/// One stored row as the claim doors see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimCandidate<'a> {
    pub state: QueueState,
    pub hold: ClaimHold,
    pub attempts: i64,
    pub max_attempts: i64,
    /// The row's wait has ended: a queued row's `not_before` has
    /// passed (or is unset), or a parked row's release is due under
    /// the pick predicate (timer elapsed on a timer-released park, or
    /// the capacity bypass). Condition-only parks are never due here.
    pub wait_due: bool,
    /// A `handed_off` row that is an unbound opencode handoff in the
    /// sink (`HANDOFF_SQL`, #8234).
    pub handoff_sink: bool,
    /// FDR-0004: automatic claim must never select this row.
    pub manual_only: bool,
    /// A Do Now directive on the work. A directive is about urgency,
    /// never eligibility; the model reads it only to prove that.
    pub do_now: bool,
    pub requires: TaskRequirements<'a>,
    pub meta: TaskMeta<'a>,
}

/// How an eligible claim moves a live claim, if it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimTransfer {
    /// The holder gave the task away by naming its own session (#8210).
    HolderConsent,
    /// FDR-0003 `--take-over`: the prior worker/session and the
    /// hand-back signal (or its unavailability) must be recorded.
    TakeOver,
}

/// What an eligible claim must record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimGrant {
    /// FDR-0002: the claim reached the row only through the recorded
    /// owner override (parked, attempt-capped, or not yet due).
    pub override_recorded: bool,
    pub transfer: Option<ClaimTransfer>,
}

/// Why a door refuses a row. Every refusal mutates nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimRefusal {
    /// Done, cancelled or failed.
    Terminal,
    /// Blocked rows are dependency-gated on every door.
    Blocked,
    /// FDR-0004: the automatic pick never selects a manual-only row.
    ManualOnly,
    /// The task's own requirements bind every door.
    RequirementsUnmet(&'static str),
    /// The claimer's filter excludes the task (automatic pick only).
    FilterExcludes,
    /// A live claim stands; skipped by default (FDR-0003).
    LiveClaimHeld,
    /// The lease lapsed but the sweep has not reclaimed the row yet:
    /// no door takes it until `expire_leases` returns it.
    ExpiredAwaitingReclaim,
    /// The wait has not ended (future `not_before`, or a park whose
    /// release is not due).
    NotYetDue,
    /// Queued at `max_attempts`.
    AttemptCap,
    /// A parked row: only the FDR-0002 override reaches it by id.
    ParkedNeedsOverride,
    /// A `handed_off` row that is not an unbound sink row.
    HandedOffBound,
    /// A take-over needs a live claim to move.
    NoLiveClaimToMove,
    /// Today a transfer must be given by the holder (#8210).
    HolderConsentRequired,
}

/// The result of asking one door about one row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimEligibility {
    Eligible(ClaimGrant),
    /// FDR-0002: the requester already holds the live claim; repeating
    /// the claim is idempotent and returns the existing claim.
    AlreadyOwned,
    Refused(ClaimRefusal),
}

/// One claim request: the contract, the door, who asks, and the
/// claimer's filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimRequest<'a> {
    pub contract: ClaimContract,
    pub path: ClaimPath,
    pub claimer: ClaimerAttrs<'a>,
    pub filter: ClaimFilter<'a>,
}

fn grant(override_recorded: bool, transfer: Option<ClaimTransfer>) -> ClaimEligibility {
    ClaimEligibility::Eligible(ClaimGrant {
        override_recorded,
        transfer,
    })
}

/// Decide whether `req` may claim `cand`. Pure: the same inputs
/// always give the same answer, and `do_now` never changes it.
pub fn claim_eligibility(req: &ClaimRequest<'_>, cand: &ClaimCandidate<'_>) -> ClaimEligibility {
    use ClaimEligibility::Refused;
    use ClaimRefusal as R;
    let fdr = req.contract == ClaimContract::Fdr9178;

    match cand.state {
        QueueState::Done | QueueState::Cancelled | QueueState::Failed => {
            return Refused(R::Terminal);
        }
        QueueState::Blocked => return Refused(R::Blocked),
        _ => {}
    }
    // The task's own requirements bind every door (#8097): the pick,
    // the by-id claim and the transfer alike.
    if let Some(name) = cand.requires.unmet(&req.claimer) {
        return Refused(R::RequirementsUnmet(name));
    }
    if cand.hold == ClaimHold::Expired {
        return Refused(R::ExpiredAwaitingReclaim);
    }

    match req.path {
        ClaimPath::TakeOver { holder_consents } => match cand.hold {
            ClaimHold::Live { by_requester: true } => ClaimEligibility::AlreadyOwned,
            ClaimHold::Live {
                by_requester: false,
            } => {
                if fdr {
                    grant(false, Some(ClaimTransfer::TakeOver))
                } else if holder_consents {
                    grant(false, Some(ClaimTransfer::HolderConsent))
                } else {
                    Refused(R::HolderConsentRequired)
                }
            }
            _ => Refused(R::NoLiveClaimToMove),
        },
        ClaimPath::Automatic => {
            // FDR-0004: unconditional — priority, age, lane, queue
            // depth and Do Now do not change it. The flag is a
            // persisted claim exclusion, so every automatic picker
            // observes it regardless of the request contract version.
            if cand.manual_only {
                return Refused(R::ManualOnly);
            }
            // The claimer's filter is a pick-time predicate only.
            if !req.filter.matches(&cand.meta) {
                return Refused(R::FilterExcludes);
            }
            if let ClaimHold::Live { .. } = cand.hold {
                return Refused(R::LiveClaimHeld);
            }
            match cand.state {
                QueueState::Queued if cand.attempts >= cand.max_attempts => Refused(R::AttemptCap),
                QueueState::Queued | QueueState::Parked if !cand.wait_due => Refused(R::NotYetDue),
                QueueState::Queued | QueueState::Parked => grant(false, None),
                QueueState::HandedOff if cand.handoff_sink => grant(false, None),
                QueueState::HandedOff => Refused(R::HandedOffBound),
                _ => Refused(R::LiveClaimHeld),
            }
        }
        ClaimPath::ById { owner_override } => {
            // The override exists only under #9178 (FDR-0002).
            let can_override = fdr && owner_override;
            match cand.hold {
                ClaimHold::Live { by_requester: true } if fdr => {
                    return ClaimEligibility::AlreadyOwned;
                }
                ClaimHold::Live { .. } => return Refused(R::LiveClaimHeld),
                _ => {}
            }
            match cand.state {
                QueueState::Queued => {
                    let capped = cand.attempts >= cand.max_attempts;
                    if (capped || !cand.wait_due) && !can_override {
                        return Refused(if capped { R::AttemptCap } else { R::NotYetDue });
                    }
                    grant(capped || !cand.wait_due, None)
                }
                QueueState::Parked if can_override => grant(true, None),
                QueueState::Parked => Refused(R::ParkedNeedsOverride),
                QueueState::HandedOff if cand.handoff_sink => grant(false, None),
                QueueState::HandedOff => Refused(R::HandedOffBound),
                _ => Refused(R::LiveClaimHeld),
            }
        }
    }
}

/// FDR-0003's per-task batch result vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchOutcome {
    Claimed(ClaimGrant),
    AlreadyOwnedByThisSession,
    SkippedClaimed,
    NotFound,
    Failed(ClaimRefusal),
}

impl BatchOutcome {
    /// The FDR-0003 spelling of this outcome.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Claimed(_) => "claimed",
            Self::AlreadyOwnedByThisSession => "already-owned-by-this-session",
            Self::SkippedClaimed => "skipped-claimed",
            Self::NotFound => "not-found",
            Self::Failed(_) => "failed",
        }
    }
}

/// Why a whole batch is refused before any task is evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchRefusal {
    /// A batch names at least one task.
    Empty,
    /// The batch bound is the existing `BATCH_CLAIM_MAX`; #9178 does
    /// not settle a by-id batch cap, so the model reuses the existing
    /// bound and does not invent one.
    OverCap,
}

/// Evaluate an FDR-0003 batch claim: one door, many named tasks, one
/// independent outcome per task (`None` is a task id with no row).
/// A task's outcome never depends on the other tasks in the batch.
pub fn batch_claim_outcomes(
    req: &ClaimRequest<'_>,
    tasks: &[Option<ClaimCandidate<'_>>],
) -> Result<Vec<BatchOutcome>, BatchRefusal> {
    if tasks.is_empty() {
        return Err(BatchRefusal::Empty);
    }
    if tasks.len() as i64 > crate::BATCH_CLAIM_MAX {
        return Err(BatchRefusal::OverCap);
    }
    Ok(tasks
        .iter()
        .map(|task| match task {
            None => BatchOutcome::NotFound,
            Some(cand) => match claim_eligibility(req, cand) {
                ClaimEligibility::Eligible(g) => BatchOutcome::Claimed(g),
                ClaimEligibility::AlreadyOwned => BatchOutcome::AlreadyOwnedByThisSession,
                ClaimEligibility::Refused(ClaimRefusal::LiveClaimHeld) => {
                    BatchOutcome::SkippedClaimed
                }
                ClaimEligibility::Refused(r) => BatchOutcome::Failed(r),
            },
        })
        .collect())
}

// ---------------------------------------------------------------------
// CLI-04 (#9440): the shared service composition for `work next` and
// `work open`, per the design record
// doc/2026-11-26T07-48-49Z_design_cli04_work_next_open_composition/.
//
// The service owns ordering and the receipt and nothing else. Ranking
// stays in the broker pick and SEL-01, eligibility stays in the one
// claim clause behind the claim port, hydration stays behind the
// hydrate port. Two rules hold throughout: selection is not claim
// (a preview never claims, and one invocation claims at most one
// item), and there is no second judge (this code never re-ranks or
// re-checks eligibility). Tests drive the service with fake ports;
// the CLI drives it with the real ports.
// ---------------------------------------------------------------------

/// The flags `queue claim` and `work next --claim` share. Both
/// surfaces build their pick request from one value of this type
/// through [`build_pick_request`], so the sugar and the primitive
/// cannot drift apart.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaimFlags {
    /// The claiming worker's name.
    pub worker: String,
    /// Restrict the pick to one queue stream label.
    pub queue: Option<String>,
    /// Restrict the pick to one repository.
    pub repo: Option<String>,
    /// Restrict the pick to tasks carrying this label.
    pub label: Option<String>,
    /// The claimer's pool mark.
    pub pool: Option<String>,
    /// The claimer's platform mark.
    pub platform: Option<String>,
    /// The claimer's lane mark.
    pub lane: Option<String>,
    /// The claimer's model mark.
    pub model: Option<String>,
    /// Bind the claimed session to the claimer's session.
    pub bind: Option<String>,
    /// Requested lease length, in seconds.
    pub lease_seconds: Option<i64>,
}

/// One broker pick request (SEL-02 Shape A): the broker chooses and
/// claims in one transaction, so revalidation is the claim clause
/// itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PickRequest {
    /// The claiming worker's name.
    pub worker: String,
    /// Restrict the pick to one queue stream label.
    pub queue: Option<String>,
    /// Restrict the pick to one repository.
    pub repo: Option<String>,
    /// Restrict the pick to tasks carrying this label.
    pub label: Option<String>,
    /// The claimer's pool mark.
    pub pool: Option<String>,
    /// The claimer's platform mark.
    pub platform: Option<String>,
    /// The claimer's lane mark.
    pub lane: Option<String>,
    /// The claimer's model mark.
    pub model: Option<String>,
    /// Bind the claimed session to the claimer's session. The bind
    /// is part of the claim transaction, never a separate step.
    pub bind: Option<String>,
    /// Requested lease length, in seconds.
    pub lease_seconds: Option<i64>,
}

/// Build the one pick request both claim surfaces send.
pub fn build_pick_request(flags: &ClaimFlags) -> PickRequest {
    PickRequest {
        worker: flags.worker.clone(),
        queue: flags.queue.clone(),
        repo: flags.repo.clone(),
        label: flags.label.clone(),
        pool: flags.pool.clone(),
        platform: flags.platform.clone(),
        lane: flags.lane.clone(),
        model: flags.model.clone(),
        bind: flags.bind.clone(),
        lease_seconds: flags.lease_seconds,
    }
}

/// The pick request `queue claim` sends for these flags.
pub fn queue_claim_pick_request(flags: &ClaimFlags) -> PickRequest {
    build_pick_request(flags)
}

/// The pick request `work next --claim` sends for these flags:
/// identical to `queue claim`'s, by construction.
pub fn work_next_pick_request(flags: &ClaimFlags) -> PickRequest {
    build_pick_request(flags)
}

/// Where a by-id claim (SEL-02 Shape B) came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimSource {
    /// A person named the item: `work open <ref> --claim`.
    OperatorPick,
    /// SEL-04 exploration chose the candidate.
    Exploration,
    /// `work resume` re-claiming a parked item (its own slice; the
    /// source exists so the vocabulary is complete).
    Resume,
}

/// One by-id claim (SEL-02 Shape B).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimIntent {
    /// The item to claim.
    pub work: WorkRef,
    /// Where the claim came from.
    pub source: ClaimSource,
    /// The work version the claim is checked against. For
    /// `work open --claim` this is the version the same command
    /// just read, unless the caller pinned one explicitly.
    pub expected_work_version: Option<String>,
    /// The claiming worker's name.
    pub worker: String,
    /// Bind the claimed session to the claimer's session.
    pub bind: Option<String>,
}

/// A granted claim, as the receipt reports it. Lease tokens are
/// never part of a receipt (CLI-02 §7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimedItem {
    /// The claimed item.
    pub work: WorkRef,
    /// The item's work version at claim time.
    pub work_version: String,
    /// The claim's fence generation.
    pub fence_generation: u64,
}

/// What a claim port answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// The claim was granted.
    Granted(ClaimedItem),
    /// The pick found nothing claimable. An empty queue is an
    /// answer, not a failure.
    NothingClaimable,
    /// The claim clause refused. The code passes through unchanged
    /// (`stale_item`, `held`, `ineligible`, `preempted`, ...).
    Refused {
        /// The refusal's wire code.
        code: String,
    },
    /// The claim was sent but its outcome cannot be established
    /// (e.g. a timeout after the remote effect).
    Unknown,
}

/// The read-only pick's answer: the item the claiming pick would
/// choose now, with the snapshot it was read from and SEL-01's
/// reasons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// The item the pick would choose.
    pub work: WorkRef,
    /// The item's work version in the snapshot.
    pub work_version: String,
    /// The snapshot the preview was read from.
    pub snapshot_ref: String,
    /// SEL-01's reasons, as wire strings.
    pub reasons: Vec<String>,
}

/// How much context a hydrate step builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HydrateMode {
    /// The full context bundle.
    Full,
    /// Only what changed since the last generation.
    Incremental,
}

/// Whether a hydration completed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HydrationStatus {
    /// The bundle is complete.
    Complete,
    /// The bundle is usable but incomplete.
    Partial,
    /// Hydration failed; the previous generation stays current.
    Failed,
}

/// HYD-04's result shape, as the composition consumes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HydrationResult {
    /// Whether the hydration completed.
    pub status: HydrationStatus,
    /// The hydration generation that is current after the call.
    pub current_generation: u64,
}

/// The broker side of the composition: the pick, the by-id claim,
/// the read-only pick, and the stored-receipt journal that makes a
/// replay return the original receipt (REL-03).
pub trait ClaimPort {
    /// Shape A: choose and claim in one transaction.
    fn pick(&mut self, request: &PickRequest) -> ClaimOutcome;
    /// Shape B: claim one named item.
    fn claim_intent(&mut self, intent: &ClaimIntent) -> ClaimOutcome;
    /// The read-only pick: the same predicate, scope and order as
    /// [`ClaimPort::pick`], with no claim taken.
    fn preview(&mut self, request: &PickRequest) -> Option<Preview>;
    /// The receipt stored for `operation_id`, if a claim under it
    /// already ran.
    fn stored_receipt(&mut self, operation_id: &str) -> Option<WorkReceipt>;
    /// Store the receipt of a claim that ran under `operation_id`.
    fn store_receipt(&mut self, receipt: &WorkReceipt);
}

/// The inspection read `work open` resolves through: the same read
/// `work inspect` uses.
pub trait InspectPort {
    /// Resolve one ref to its inspection, or the lookup's refusal.
    fn inspect(&mut self, work_ref: &WorkRef) -> Result<InspectedWork, WorkInspectionLookupError>;
}

/// An inspection plus the work version read with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectedWork {
    /// The resolved inspection.
    pub inspection: WorkInspection,
    /// The item's work version at read time.
    pub work_version: String,
}

/// The hydration side of the composition: HYD-04's entry point,
/// reached through the claimed (or named) item's ref.
pub trait HydratePort {
    /// Hydrate `work`'s context bundle in `mode`.
    fn hydrate(&mut self, work: &WorkRef, mode: HydrateMode) -> HydrationResult;
}

/// One step of a composed command, in the order it ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiptStepKind {
    /// `work open` resolving its ref.
    Resolve,
    /// The read-only pick.
    Preview,
    /// A pick or by-id claim.
    Claim,
    /// A hydration.
    Hydrate,
    /// A journal checkpoint write (CLI-05).
    Checkpoint,
    /// A lifecycle state transition (CLI-05).
    Transition,
    /// A lease release (CLI-05).
    ReleaseLease,
    /// A lease transfer to another worker (CLI-05).
    TransferLease,
}

/// One step's entry in the receipt: which step ran and its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptStep {
    /// Which step ran.
    pub kind: ReceiptStepKind,
    /// The step's own wire code.
    pub code: String,
}

/// The one `fleet.result/v1` receipt a composed command returns:
/// the top-level outcome follows from the steps, and a partial
/// receipt still names the claimed item, its fence generation and
/// the hydration generation that is still current, so nothing has
/// to be rediscovered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkReceipt {
    /// The composed command's operation identity (REL-03).
    pub operation_id: String,
    /// The top-level outcome, from the steps.
    pub outcome: Outcome,
    /// The deciding step's wire code, when one decided the outcome.
    pub code: Option<String>,
    /// One entry per step that ran, in order.
    pub steps: Vec<ReceiptStep>,
    /// The item this command holds, when a claim was granted.
    pub claimed: Option<ClaimedItem>,
    /// The preview, when the command was a read-only pick.
    pub preview: Option<Preview>,
    /// The resolved inspection, for `work open`.
    pub inspection: Option<WorkInspection>,
    /// `--ready` was passed. The pick already applies the full
    /// claim clause, so every returnable item is ready; the flag
    /// is recorded, and changes no query.
    pub ready_only: bool,
    /// The hydration generation still current, when a hydrate step
    /// ran and did not complete.
    pub hydration_generation: Option<u64>,
}

/// A composition refusal raised before any port call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompositionError {
    /// `--hydrate` on `work next` without `--claim`: hydrating a
    /// head the caller does not hold spends budget on an item that
    /// may go to someone else. A usage error (`conflicting_flags`);
    /// it creates no operation.
    HydrateWithoutClaim,
}

impl CompositionError {
    /// The wire code of this refusal.
    pub fn code(&self) -> &'static str {
        match self {
            CompositionError::HydrateWithoutClaim => "conflicting_flags",
        }
    }
}

/// Options for one `work next` invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkNextOptions {
    /// The invocation's operation identity (REL-03).
    pub operation_id: String,
    /// The claim flags shared with `queue claim`.
    pub flags: ClaimFlags,
    /// `--claim`: take the pick. Without it the command is a
    /// read-only preview.
    pub claim: bool,
    /// `--ready`: recorded on the receipt; changes no query.
    pub ready: bool,
    /// `--hydrate full|incremental`, after a granted claim.
    pub hydrate: Option<HydrateMode>,
    /// SEL-04 exploration's sampled candidates, when exploration is
    /// active. At most the first is claimed; a stale result falls
    /// back to one ordinary pick.
    pub exploration: Vec<WorkRef>,
}

/// Options for one `work open` invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkOpenOptions {
    /// The invocation's operation identity (REL-03).
    pub operation_id: String,
    /// The claiming worker's name.
    pub worker: String,
    /// `--claim`: claim the resolved item.
    pub claim: bool,
    /// An explicit `--expected-version`. It replaces the read's
    /// version; a mismatch with the read is a conflict before any
    /// claim is sent.
    pub expected_version: Option<String>,
    /// `--hydrate full|incremental`. Allowed without `--claim`:
    /// the item is named and hydration is read-only.
    pub hydrate: Option<HydrateMode>,
    /// `--bind`, passed through to the claim.
    pub bind: Option<String>,
}

fn step(kind: ReceiptStepKind, code: &str) -> ReceiptStep {
    ReceiptStep {
        kind,
        code: code.to_string(),
    }
}

fn lookup_code(error: &WorkInspectionLookupError) -> &'static str {
    match error {
        WorkInspectionLookupError::NotFoundById { .. }
        | WorkInspectionLookupError::NotFoundByRef { .. } => "not_found",
        WorkInspectionLookupError::Ambiguous { .. } => "ambiguous_ref",
    }
}

/// Fold a claim outcome into the receipt under construction. A
/// granted claim runs the hydrate step when one was asked; a failed
/// or partial hydration never releases the claim and never reports
/// `accepted` — the receipt is `partial` and names what is held.
fn finish_claim(
    receipt: &mut WorkReceipt,
    outcome: ClaimOutcome,
    hydrate: Option<HydrateMode>,
    hydrate_port: &mut dyn HydratePort,
) {
    match outcome {
        ClaimOutcome::Granted(item) => {
            receipt.steps.push(step(ReceiptStepKind::Claim, "claimed"));
            receipt.claimed = Some(item);
            receipt.outcome = Outcome::Accepted;
            if let Some(mode) = hydrate {
                let work = receipt
                    .claimed
                    .as_ref()
                    .expect("claim just recorded")
                    .work
                    .clone();
                let result = hydrate_port.hydrate(&work, mode);
                match result.status {
                    HydrationStatus::Complete => {
                        receipt
                            .steps
                            .push(step(ReceiptStepKind::Hydrate, "complete"));
                    }
                    HydrationStatus::Partial => {
                        receipt
                            .steps
                            .push(step(ReceiptStepKind::Hydrate, "partial"));
                        receipt.outcome = Outcome::Partial;
                        receipt.code = Some("hydration_partial".to_string());
                        receipt.hydration_generation = Some(result.current_generation);
                    }
                    HydrationStatus::Failed => {
                        receipt.steps.push(step(ReceiptStepKind::Hydrate, "failed"));
                        receipt.outcome = Outcome::Partial;
                        receipt.code = Some("hydration_failed".to_string());
                        receipt.hydration_generation = Some(result.current_generation);
                    }
                }
            }
        }
        ClaimOutcome::NothingClaimable => {
            receipt
                .steps
                .push(step(ReceiptStepKind::Claim, "nothing_claimable"));
            receipt.outcome = Outcome::Rejected;
            receipt.code = Some("nothing_claimable".to_string());
        }
        ClaimOutcome::Refused { code } => {
            receipt.steps.push(step(ReceiptStepKind::Claim, &code));
            receipt.outcome = if code == "stale_item" {
                Outcome::Conflict
            } else {
                Outcome::Rejected
            };
            receipt.code = Some(code);
        }
        ClaimOutcome::Unknown => {
            receipt
                .steps
                .push(step(ReceiptStepKind::Claim, "claim_outcome_unknown"));
            receipt.outcome = Outcome::Uncertain;
            receipt.code = Some("claim_outcome_unknown".to_string());
        }
    }
}

/// `work next`: preview the pick, or take it through the shared
/// claim path. The claiming form sends exactly one pick — never a
/// preview first, never a by-id claim for the general path, never a
/// retry with a different item; the broker's own re-pick loop is
/// the only retry, so eligibility is revalidated by the claim
/// clause itself.
pub fn work_next(
    claim_port: &mut dyn ClaimPort,
    hydrate_port: &mut dyn HydratePort,
    options: &WorkNextOptions,
) -> Result<WorkReceipt, CompositionError> {
    if options.hydrate.is_some() && !options.claim {
        return Err(CompositionError::HydrateWithoutClaim);
    }
    // Replay: the claim step is keyed by the operation identity, so
    // a repeat invocation returns the stored receipt instead of
    // claiming a second item.
    if options.claim {
        if let Some(stored) = claim_port.stored_receipt(&options.operation_id) {
            return Ok(stored);
        }
    }
    let request = work_next_pick_request(&options.flags);
    let mut receipt = WorkReceipt {
        operation_id: options.operation_id.clone(),
        outcome: Outcome::Rejected,
        code: None,
        steps: Vec::new(),
        claimed: None,
        preview: None,
        inspection: None,
        ready_only: options.ready,
        hydration_generation: None,
    };
    if !options.claim {
        match claim_port.preview(&request) {
            Some(preview) => {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::Preview, "previewed"));
                receipt.preview = Some(preview);
                receipt.outcome = Outcome::Accepted;
            }
            None => {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::Preview, "nothing_claimable"));
                receipt.code = Some("nothing_claimable".to_string());
            }
        }
        return Ok(receipt);
    }
    let outcome = if let Some(candidate) = options.exploration.first() {
        let intent = ClaimIntent {
            work: candidate.clone(),
            source: ClaimSource::Exploration,
            expected_work_version: None,
            worker: options.flags.worker.clone(),
            bind: options.flags.bind.clone(),
        };
        match claim_port.claim_intent(&intent) {
            // A stale exploration result returns to normal selection
            // once, and never claims a second sampled candidate.
            ClaimOutcome::Refused { code } if code == "stale_item" => claim_port.pick(&request),
            other => other,
        }
    } else {
        claim_port.pick(&request)
    };
    finish_claim(&mut receipt, outcome, options.hydrate, hydrate_port);
    claim_port.store_receipt(&receipt);
    Ok(receipt)
}

/// `work open`: resolve the ref before any write. An ambiguous,
/// missing or wrong-authority ref ends the command with the
/// lookup's code before any claim or hydration. With `--claim`, the
/// claim is checked against the version this command just read.
pub fn work_open(
    claim_port: &mut dyn ClaimPort,
    inspect_port: &mut dyn InspectPort,
    hydrate_port: &mut dyn HydratePort,
    work_ref: &WorkRef,
    options: &WorkOpenOptions,
) -> WorkReceipt {
    let mut receipt = WorkReceipt {
        operation_id: options.operation_id.clone(),
        outcome: Outcome::Rejected,
        code: None,
        steps: Vec::new(),
        claimed: None,
        preview: None,
        inspection: None,
        ready_only: false,
        hydration_generation: None,
    };
    if options.claim {
        if let Some(stored) = claim_port.stored_receipt(&options.operation_id) {
            return stored;
        }
    }
    let inspected = match inspect_port.inspect(work_ref) {
        Ok(inspected) => inspected,
        Err(error) => {
            let code = lookup_code(&error);
            receipt.steps.push(step(ReceiptStepKind::Resolve, code));
            receipt.code = Some(code.to_string());
            return receipt;
        }
    };
    receipt
        .steps
        .push(step(ReceiptStepKind::Resolve, "resolved"));
    receipt.inspection = Some(inspected.inspection.clone());
    if options.claim {
        if let Some(expected) = &options.expected_version {
            if *expected != inspected.work_version {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::Claim, "expected_version_mismatch"));
                receipt.outcome = Outcome::Conflict;
                receipt.code = Some("expected_version_mismatch".to_string());
                claim_port.store_receipt(&receipt);
                return receipt;
            }
        }
        let intent = ClaimIntent {
            work: work_ref.clone(),
            source: ClaimSource::OperatorPick,
            expected_work_version: Some(
                options
                    .expected_version
                    .clone()
                    .unwrap_or_else(|| inspected.work_version.clone()),
            ),
            worker: options.worker.clone(),
            bind: options.bind.clone(),
        };
        let outcome = claim_port.claim_intent(&intent);
        finish_claim(&mut receipt, outcome, options.hydrate, hydrate_port);
        claim_port.store_receipt(&receipt);
        return receipt;
    }
    receipt.outcome = Outcome::Accepted;
    if let Some(mode) = options.hydrate {
        let result = hydrate_port.hydrate(work_ref, mode);
        match result.status {
            HydrationStatus::Complete => {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::Hydrate, "complete"));
            }
            HydrationStatus::Partial => {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::Hydrate, "partial"));
                receipt.outcome = Outcome::Partial;
                receipt.code = Some("hydration_partial".to_string());
                receipt.hydration_generation = Some(result.current_generation);
            }
            HydrationStatus::Failed => {
                receipt.steps.push(step(ReceiptStepKind::Hydrate, "failed"));
                receipt.outcome = Outcome::Partial;
                receipt.code = Some("hydration_failed".to_string());
                receipt.hydration_generation = Some(result.current_generation);
            }
        }
    }
    receipt
}

// ---------------------------------------------------------------------
// CLI-05 (#9502): lifecycle transitions with checkpoint / park /
// resume / handoff receipts, per the #9206 design component
// (9206-work-item-lifecycle-fleet-subcommands.md, rows for
// active -> parked and parked -> active, and the `fleet work park`
// contract: checkpoint -> transition -> release lease under one
// versioned service operation).
//
// The service owns ordering and the receipt and nothing else, like
// CLI-04. Durable effects sit behind [`LifecyclePort`]; tests drive
// the service with fake ports. Three rules hold throughout:
//
// * A park that releases the lease requires a durable checkpoint
//   first: the checkpoint step runs before the transition, and the
//   lease is released only after the checkpoint is durable and the
//   transition has landed. A checkpoint failure reports no park.
// * Every transition defines its partial recovery: when a later step
//   fails, the receipt is `partial`, names the step that failed, and
//   records the single recovery step that remains — never a blind
//   retry of the whole operation.
// * The receipt separates delivery, acknowledgement and start: a
//   transition the store accepted delivery of but never acknowledged
//   is `uncertain`, never `accepted`, and a delivered/acknowledged
//   transition whose execution never started is `partial`.
// ---------------------------------------------------------------------

use super::journal::CheckpointRef;

/// One CLI-05 lifecycle verb (`work.block/unblock/park/resume/
/// release/handoff/checkpoint`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleVerb {
    Block,
    Unblock,
    Park,
    Resume,
    Release,
    Handoff,
    Checkpoint,
}

impl LifecycleVerb {
    /// The `work.*` spelling of this verb.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Block => "work.block",
            Self::Unblock => "work.unblock",
            Self::Park => "work.park",
            Self::Resume => "work.resume",
            Self::Release => "work.release",
            Self::Handoff => "work.handoff",
            Self::Checkpoint => "work.checkpoint",
        }
    }

    /// The workflow state this verb moves the item to, when it is a
    /// state transition at all. `Release` and `Checkpoint` are
    /// ownership/journal operations: they change no workflow state.
    pub fn target(self, current: WorkflowState, has_owner: bool) -> Option<WorkflowState> {
        match self {
            Self::Block => Some(WorkflowState::Blocked),
            // Unblocking returns the item to the pool, or to active
            // when an owner still holds its claim.
            Self::Unblock => Some(if has_owner {
                WorkflowState::Active
            } else {
                WorkflowState::Open
            }),
            Self::Park => Some(WorkflowState::Parked),
            Self::Resume => Some(WorkflowState::Active),
            Self::Handoff => Some(WorkflowState::Active),
            Self::Release | Self::Checkpoint => None,
        }
    }
}

/// The lifecycle record one transition acts on: the item's current
/// workflow state and its ownership facts. Execution evidence is
/// deliberately not here — a lease is not proof a session started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleRecord {
    pub work: WorkRef,
    pub state: WorkflowState,
    /// The current lease generation (the fence), when claimed.
    pub lease_generation: Option<u64>,
    /// The worker holding the claim, when claimed.
    pub owner: Option<String>,
}

/// Options for one CLI-05 invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleOptions {
    /// The invocation's operation identity (REL-03). A repeat
    /// invocation returns the stored receipt; no effect runs twice.
    pub operation_id: String,
    pub verb: LifecycleVerb,
    /// `--reason`: required for `block` and `park`.
    pub reason: Option<String>,
    /// `--checkpoint`: a checkpoint to make durable as part of this
    /// operation (required before a lease-releasing park).
    pub checkpoint: Option<CheckpointRef>,
    /// `--release-lease`: release the claim's lease as the final
    /// step of a park.
    pub release_lease: bool,
    /// The lease generation the caller read. A mismatch with the
    /// record is a conflict before any effect runs.
    pub expected_lease_generation: Option<u64>,
    /// Whether the actor is authorized for this item. An
    /// unauthorized actor mutates nothing.
    pub actor_authorized: bool,
    /// The receiving worker for `handoff`.
    pub to_worker: Option<String>,
    /// Resume/unblock blocker recheck: every blocker resolved.
    pub blockers_clear: bool,
}

/// How far one delivered transition got, recorded as three separate
/// facts on the receipt — never collapsed into one "done".
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExecutionPhases {
    /// The store took delivery of the transition intent.
    pub delivered: bool,
    /// The store acknowledged the transition as recorded.
    pub acknowledged: bool,
    /// Execution of the transition's effects started.
    pub started: bool,
}

/// The one recovery step a partial receipt leaves behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryStep {
    /// Only the lease release remains; do not re-run the transition.
    ReleaseLeaseOnly,
    /// Only the lease transfer remains; the state already moved.
    TransferLeaseOnly,
    /// Re-run the checkpoint write; nothing else ran.
    CheckpointOnly,
}

/// The CLI-05 receipt: one entry per step that ran, in order, plus
/// the before/after state and the separated execution phases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LifecycleReceipt {
    pub operation_id: String,
    pub verb: LifecycleVerb,
    pub outcome: Outcome,
    pub code: Option<String>,
    pub steps: Vec<ReceiptStep>,
    pub state_before: WorkflowState,
    pub state_after: WorkflowState,
    /// The lease generation in force after the operation, when any.
    pub lease_generation_after: Option<u64>,
    /// The durable checkpoint's id, when a checkpoint step ran.
    pub checkpoint_id: Option<String>,
    pub execution: ExecutionPhases,
    /// The single remaining recovery step, when `outcome` is
    /// `Partial`.
    pub recovery: Option<RecoveryStep>,
}

/// What the transition store reports for one delivered transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionAck {
    /// Delivered, acknowledged, and execution started.
    Completed,
    /// Delivered but never acknowledged: the effect is unknown.
    DeliveredUnacknowledged,
    /// Delivered and acknowledged, but execution never started.
    AcknowledgedNotStarted,
    /// The store refused the transition (e.g. stale version).
    Refused,
}

/// The durable effects a CLI-05 operation needs, behind one port.
/// The CLI drives it with the real queue/journal stores; tests drive
/// it with fakes.
pub trait LifecyclePort {
    /// The stored receipt for this operation, when it already ran.
    fn stored_receipt(&mut self, operation_id: &str) -> Option<LifecycleReceipt>;
    /// Persist the receipt under its operation identity.
    fn store_receipt(&mut self, receipt: &LifecycleReceipt);
    /// Make a checkpoint durable. `Err` means not durable: nothing
    /// that depends on the checkpoint may proceed.
    fn write_checkpoint(&mut self, checkpoint: &CheckpointRef) -> Result<(), String>;
    /// Deliver one workflow transition to the store.
    fn transition(&mut self, work: &WorkRef, to: WorkflowState) -> TransitionAck;
    /// Release the lease at `generation`. `false` is a failed
    /// release: the lease still stands.
    fn release_lease(&mut self, work: &WorkRef, generation: u64) -> bool;
    /// Transfer the lease to `to_worker`, returning the new lease
    /// generation (strictly greater, per the resume/handoff fence
    /// rule). `None` is a failed transfer.
    fn transfer_lease(&mut self, work: &WorkRef, to_worker: &str) -> Option<u64>;
}

fn lifecycle_receipt(options: &LifecycleOptions, record: &LifecycleRecord) -> LifecycleReceipt {
    LifecycleReceipt {
        operation_id: options.operation_id.clone(),
        verb: options.verb,
        outcome: Outcome::Rejected,
        code: None,
        steps: Vec::new(),
        state_before: record.state,
        state_after: record.state,
        lease_generation_after: record.lease_generation,
        checkpoint_id: None,
        execution: ExecutionPhases::default(),
        recovery: None,
    }
}

fn refuse(receipt: &mut LifecycleReceipt, kind: ReceiptStepKind, code: &str) {
    receipt.steps.push(step(kind, code));
    receipt.outcome = Outcome::Rejected;
    receipt.code = Some(code.to_string());
}

/// Run one CLI-05 lifecycle operation against `record`, ordering its
/// steps per the design contract and returning its receipt. Refusals
/// raised before the first effect mutate nothing.
pub fn work_lifecycle(
    port: &mut dyn LifecyclePort,
    record: &LifecycleRecord,
    options: &LifecycleOptions,
) -> LifecycleReceipt {
    if let Some(stored) = port.stored_receipt(&options.operation_id) {
        return stored;
    }
    let mut receipt = lifecycle_receipt(options, record);
    let finish = |port: &mut dyn LifecyclePort, receipt: LifecycleReceipt| {
        port.store_receipt(&receipt);
        receipt
    };

    // Gates that precede every effect: authorization, the fence the
    // caller read, and the transition table itself.
    if !options.actor_authorized {
        refuse(
            &mut receipt,
            ReceiptStepKind::Transition,
            "unauthorized_actor",
        );
        return finish(port, receipt);
    }
    if let Some(expected) = options.expected_lease_generation {
        if Some(expected) != record.lease_generation {
            receipt
                .steps
                .push(step(ReceiptStepKind::Transition, "stale_lease_generation"));
            receipt.outcome = Outcome::Conflict;
            receipt.code = Some("stale_lease_generation".to_string());
            return finish(port, receipt);
        }
    }
    let target = options.verb.target(record.state, record.owner.is_some());
    if let Some(to) = target {
        if to != record.state && !is_valid_transition(record.state, to) {
            refuse(
                &mut receipt,
                ReceiptStepKind::Transition,
                "invalid_transition",
            );
            return finish(port, receipt);
        }
    }
    match options.verb {
        LifecycleVerb::Block | LifecycleVerb::Park => {
            if options.reason.as_deref().unwrap_or("").trim().is_empty() {
                refuse(&mut receipt, ReceiptStepKind::Transition, "reason_required");
                return finish(port, receipt);
            }
        }
        LifecycleVerb::Resume | LifecycleVerb::Unblock => {
            if !options.blockers_clear {
                refuse(
                    &mut receipt,
                    ReceiptStepKind::Transition,
                    "blockers_unresolved",
                );
                return finish(port, receipt);
            }
        }
        LifecycleVerb::Handoff => {
            if options.to_worker.as_deref().unwrap_or("").trim().is_empty() {
                refuse(
                    &mut receipt,
                    ReceiptStepKind::TransferLease,
                    "handoff_target_required",
                );
                return finish(port, receipt);
            }
        }
        LifecycleVerb::Release => {
            if record.lease_generation.is_none() {
                refuse(&mut receipt, ReceiptStepKind::ReleaseLease, "no_lease_held");
                return finish(port, receipt);
            }
        }
        LifecycleVerb::Checkpoint => {
            if options.checkpoint.is_none() {
                refuse(
                    &mut receipt,
                    ReceiptStepKind::Checkpoint,
                    "checkpoint_required",
                );
                return finish(port, receipt);
            }
        }
    }

    // The park gate (the CLI-05 oracle): a park that releases the
    // lease requires a checkpoint, and the checkpoint must be
    // durable before the transition — and therefore before the
    // release — runs. Without one the park is refused outright.
    let needs_checkpoint = options.checkpoint.is_some()
        || options.verb == LifecycleVerb::Checkpoint
        || (options.verb == LifecycleVerb::Park && options.release_lease);
    if options.verb == LifecycleVerb::Park && options.release_lease && options.checkpoint.is_none()
    {
        refuse(
            &mut receipt,
            ReceiptStepKind::Checkpoint,
            "checkpoint_required_before_release",
        );
        return finish(port, receipt);
    }
    if needs_checkpoint {
        let checkpoint = options
            .checkpoint
            .as_ref()
            .expect("checkpoint presence checked above");
        if let Err(error) = checkpoint.validate() {
            receipt
                .steps
                .push(step(ReceiptStepKind::Checkpoint, error.code()));
            receipt.outcome = Outcome::Rejected;
            receipt.code = Some(error.code().to_string());
            receipt.recovery = Some(RecoveryStep::CheckpointOnly);
            return finish(port, receipt);
        }
        match port.write_checkpoint(checkpoint) {
            Ok(()) => {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::Checkpoint, "durable"));
                receipt.checkpoint_id = Some(checkpoint.checkpoint_id.clone());
            }
            Err(_) => {
                // If the checkpoint fails, do not report parked and
                // do not release: nothing else has run.
                refuse(
                    &mut receipt,
                    ReceiptStepKind::Checkpoint,
                    "checkpoint_not_durable",
                );
                receipt.recovery = Some(RecoveryStep::CheckpointOnly);
                return finish(port, receipt);
            }
        }
        if options.verb == LifecycleVerb::Checkpoint {
            receipt.outcome = Outcome::Accepted;
            return finish(port, receipt);
        }
    }

    // The transition itself, with delivery / acknowledgement / start
    // kept separate on the receipt.
    if let Some(to) = target {
        if to != record.state {
            receipt.execution.delivered = true;
            match port.transition(&record.work, to) {
                TransitionAck::Completed => {
                    receipt.execution.acknowledged = true;
                    receipt.execution.started = true;
                    receipt
                        .steps
                        .push(step(ReceiptStepKind::Transition, "transitioned"));
                    receipt.state_after = to;
                }
                TransitionAck::DeliveredUnacknowledged => {
                    receipt.steps.push(step(
                        ReceiptStepKind::Transition,
                        "delivered_unacknowledged",
                    ));
                    receipt.outcome = Outcome::Uncertain;
                    receipt.code = Some("transition_unacknowledged".to_string());
                    return finish(port, receipt);
                }
                TransitionAck::AcknowledgedNotStarted => {
                    receipt.execution.acknowledged = true;
                    receipt.steps.push(step(
                        ReceiptStepKind::Transition,
                        "acknowledged_not_started",
                    ));
                    receipt.outcome = Outcome::Partial;
                    receipt.code = Some("transition_not_started".to_string());
                    receipt.state_after = to;
                    return finish(port, receipt);
                }
                TransitionAck::Refused => {
                    refuse(
                        &mut receipt,
                        ReceiptStepKind::Transition,
                        "transition_refused",
                    );
                    return finish(port, receipt);
                }
            }
        }
    }

    // Final ownership step: release or transfer, after the
    // transition. A failure here is partial — the state already
    // moved — and the recovery is that step alone.
    match options.verb {
        LifecycleVerb::Park if options.release_lease => {
            let generation = record
                .lease_generation
                .expect("a lease-releasing park acts on a claimed item");
            if port.release_lease(&record.work, generation) {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::ReleaseLease, "released"));
                receipt.lease_generation_after = None;
                receipt.outcome = Outcome::Accepted;
            } else {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::ReleaseLease, "release_failed"));
                receipt.outcome = Outcome::Partial;
                receipt.code = Some("lease_release_failed".to_string());
                receipt.recovery = Some(RecoveryStep::ReleaseLeaseOnly);
            }
        }
        LifecycleVerb::Release => {
            let generation = record.lease_generation.expect("checked above");
            if port.release_lease(&record.work, generation) {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::ReleaseLease, "released"));
                receipt.lease_generation_after = None;
                receipt.outcome = Outcome::Accepted;
            } else {
                receipt
                    .steps
                    .push(step(ReceiptStepKind::ReleaseLease, "release_failed"));
                receipt.outcome = Outcome::Partial;
                receipt.code = Some("lease_release_failed".to_string());
                receipt.recovery = Some(RecoveryStep::ReleaseLeaseOnly);
            }
        }
        LifecycleVerb::Handoff => {
            let to_worker = options.to_worker.as_deref().expect("checked above");
            match port.transfer_lease(&record.work, to_worker) {
                Some(new_generation)
                    if record.lease_generation.is_none_or(|g| new_generation > g) =>
                {
                    receipt
                        .steps
                        .push(step(ReceiptStepKind::TransferLease, "transferred"));
                    receipt.lease_generation_after = Some(new_generation);
                    receipt.outcome = Outcome::Accepted;
                }
                _ => {
                    receipt
                        .steps
                        .push(step(ReceiptStepKind::TransferLease, "transfer_failed"));
                    receipt.outcome = Outcome::Partial;
                    receipt.code = Some("lease_transfer_failed".to_string());
                    receipt.recovery = Some(RecoveryStep::TransferLeaseOnly);
                }
            }
        }
        LifecycleVerb::Resume => {
            // A resume claims a strictly greater fence; the prior
            // generation (released at park, or lapsed) is never
            // reused. Modelled as a transfer to the resuming owner.
            let resumer = record.owner.clone().unwrap_or_default();
            match port.transfer_lease(&record.work, &resumer) {
                Some(new_generation)
                    if record.lease_generation.is_none_or(|g| new_generation > g) =>
                {
                    receipt
                        .steps
                        .push(step(ReceiptStepKind::TransferLease, "new_fence"));
                    receipt.lease_generation_after = Some(new_generation);
                    receipt.outcome = Outcome::Accepted;
                }
                _ => {
                    receipt
                        .steps
                        .push(step(ReceiptStepKind::TransferLease, "transfer_failed"));
                    receipt.outcome = Outcome::Partial;
                    receipt.code = Some("resume_fence_failed".to_string());
                    receipt.recovery = Some(RecoveryStep::TransferLeaseOnly);
                }
            }
        }
        _ => {
            receipt.outcome = Outcome::Accepted;
        }
    }
    finish(port, receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unknown_observation<T>() -> ProjectionObservation<T> {
        ProjectionObservation::Unknown {
            provenance: ProjectionProvenance {
                source: "test-fixture".to_string(),
                observed_at: Some("2026-11-23T00:00:00Z".to_string()),
                version: Some("fixture-v1".to_string()),
            },
        }
    }

    fn assert_fixture_provenance<T>(observation: &ProjectionObservation<T>) {
        assert!(matches!(
            observation,
            ProjectionObservation::Unknown { provenance }
                if provenance.source == "test-fixture"
        ));
    }

    fn inspection(authority_id: &str, work_id: &str) -> WorkInspection {
        WorkInspection {
            identity: WorkRef::new(authority_id, work_id).unwrap(),
            workflow: unknown_observation(),
            readiness: unknown_observation(),
            ownership_execution: unknown_observation(),
            remote_resources: unknown_observation(),
        }
    }

    /// Oracle: a bare work ID cannot select arbitrarily when the read
    /// set contains that ID under multiple authorities. Each of the
    /// four independent dimensions also has an explicit provenance
    /// slot, including when its value is unknown.
    #[test]
    fn work_inspect_rejects_ambiguous_cross_repo_reference() {
        let inspections = [
            inspection("developing-today/code", "842"),
            inspection("developing-today/fleet", "842"),
        ];

        assert_eq!(
            resolve_work_inspection_by_id("842", &inspections),
            Err(WorkInspectionLookupError::Ambiguous {
                work_id: "842".to_string(),
                authorities: vec![
                    "developing-today/code".to_string(),
                    "developing-today/fleet".to_string(),
                ],
            })
        );
        assert_fixture_provenance(&inspections[0].workflow);
        assert_fixture_provenance(&inspections[0].readiness);
        assert_fixture_provenance(&inspections[0].ownership_execution);
        assert_fixture_provenance(&inspections[0].remote_resources);
    }

    /// Oracle: an explicit identity must match both authority and work
    /// ID; a same-number result from another repository is not a hit.
    #[test]
    fn work_inspect_by_id_rejects_nonmatching_result() {
        assert_eq!(
            resolve_work_inspection_by_id("842", &[inspection("developing-today/code", "843")]),
            Err(WorkInspectionLookupError::NotFoundById {
                work_id: "842".to_string(),
            })
        );

        let requested = WorkRef::new("developing-today/code", "842").unwrap();
        let result_from_another_repo = [inspection("developing-today/fleet", "842")];

        assert_eq!(
            resolve_work_inspection_by_ref(&requested, &result_from_another_repo),
            Err(WorkInspectionLookupError::NotFoundByRef { requested })
        );
    }

    const NO_EVIDENCE: ProjectionEvidence = ProjectionEvidence {
        verified_completion_receipt: false,
    };
    const WITH_RECEIPT: ProjectionEvidence = ProjectionEvidence {
        verified_completion_receipt: true,
    };

    /// The CLI-01 oracle: every stored queue state is accounted for by
    /// the crosswalk — it maps loss-aware (fidelity and losses
    /// declared) or is explicitly unmapped with a reason — and the
    /// mapping preserves the source state verbatim, so no stored value
    /// is silently renamed or dropped.
    #[test]
    fn lifecycle_queue_state_mapping_preserves_source_state() {
        for source in QueueState::ALL {
            for evidence in [NO_EVIDENCE, WITH_RECEIPT] {
                let mapping = map_queue_state(source, evidence);
                assert_eq!(mapping.source, source, "source state not preserved");
                assert_eq!(
                    QueueState::from_stored(mapping.source.as_str()),
                    Some(source),
                    "source spelling must round-trip to the same state",
                );
                match mapping.workflow {
                    Some(_) => {
                        assert!(
                            mapping.unmapped_reason.is_none(),
                            "a mapped state carries no unmapped reason"
                        );
                        match mapping.fidelity {
                            MappingFidelity::Exact => assert!(
                                mapping.losses.is_empty(),
                                "an exact projection declares no losses"
                            ),
                            MappingFidelity::Lossy => assert!(
                                !mapping.losses.is_empty(),
                                "a lossy projection must name its losses"
                            ),
                            MappingFidelity::Conditional => assert!(
                                mapping.requires.is_some(),
                                "a conditional projection must name its evidence"
                            ),
                        }
                    }
                    None => {
                        assert!(
                            mapping.unmapped_reason.is_some(),
                            "an unmapped state must record why"
                        );
                        assert_eq!(
                            mapping.fidelity,
                            MappingFidelity::Conditional,
                            "only a conditional projection may be unmapped"
                        );
                        assert!(
                            mapping.requires.is_some(),
                            "an unmapped conditional projection must name the missing evidence"
                        );
                    }
                }
            }
        }

        // The one conditional row, pinned explicitly: queue `done`
        // projects to workflow `completed` only with a verified
        // completion receipt, and is explicitly unmapped without one.
        let without = map_queue_state(QueueState::Done, NO_EVIDENCE);
        assert_eq!(without.workflow, None);
        let with = map_queue_state(QueueState::Done, WITH_RECEIPT);
        assert_eq!(with.workflow, Some(WorkflowState::Completed));
    }

    #[test]
    fn lifecycle_crosswalk_never_projects_completing() {
        // `completing` is entered only by the active -> completing
        // transition; no stored queue state projects to it.
        for source in QueueState::ALL {
            for evidence in [NO_EVIDENCE, WITH_RECEIPT] {
                assert_ne!(
                    map_queue_state(source, evidence).workflow,
                    Some(WorkflowState::Completing),
                    "queue state {} must not project to completing",
                    source.as_str(),
                );
            }
        }
    }

    #[test]
    fn lifecycle_stored_spellings_are_exact_and_closed() {
        // The stored vocabulary is exactly these eight spellings.
        let spellings: Vec<&str> = QueueState::ALL.iter().map(|s| s.as_str()).collect();
        assert_eq!(
            spellings,
            [
                "queued",
                "claimed",
                "parked",
                "blocked",
                "handed_off",
                "done",
                "cancelled",
                "failed"
            ]
        );
        // Proposal vocabulary that was not ratified as a stored value
        // never parses — no silent rename into the stored set.
        for foreign in [
            "in_progress",
            "available",
            "completed",
            "open",
            "active",
            "",
        ] {
            assert_eq!(QueueState::from_stored(foreign), None, "{foreign}");
        }
    }

    #[test]
    fn lifecycle_transition_table_is_closed_and_terminal_safe() {
        // Every matrix edge from the #9206 design §3 is admitted.
        for (from, to) in TRANSITIONS {
            assert!(
                is_valid_transition(*from, *to),
                "{} -> {}",
                from.as_str(),
                to.as_str()
            );
        }
        // Terminal states admit nothing, and no state self-transitions.
        for state in WorkflowState::ALL {
            assert!(
                !is_valid_transition(state, state),
                "self transition {}",
                state.as_str()
            );
            if state.is_terminal() {
                for to in WorkflowState::ALL {
                    assert!(
                        !is_valid_transition(state, to),
                        "terminal {} -> {}",
                        state.as_str(),
                        to.as_str()
                    );
                }
            }
        }
        // Skipping the lifecycle is not a transition.
        assert!(!is_valid_transition(
            WorkflowState::Open,
            WorkflowState::Completed
        ));
        assert!(!is_valid_transition(
            WorkflowState::Open,
            WorkflowState::Completing
        ));
        assert!(!is_valid_transition(
            WorkflowState::Parked,
            WorkflowState::Completing
        ));
        assert!(!is_valid_transition(
            WorkflowState::Blocked,
            WorkflowState::Completed
        ));
        assert!(!is_valid_transition(
            WorkflowState::Active,
            WorkflowState::Completed
        ));
    }

    // -----------------------------------------------------------------
    // REL-01 (#9512): claim eligibility against #9178.
    // -----------------------------------------------------------------

    const NO_LABELS: &[&str] = &[];
    const DESIGN: &[&str] = &["kind/design"];

    fn queued() -> ClaimCandidate<'static> {
        ClaimCandidate {
            state: QueueState::Queued,
            hold: ClaimHold::None,
            attempts: 0,
            max_attempts: 3,
            wait_due: true,
            handoff_sink: false,
            manual_only: false,
            do_now: false,
            requires: TaskRequirements::default(),
            meta: TaskMeta {
                repo: "developing-today/code",
                queue: "code",
                labels: DESIGN,
            },
        }
    }

    fn request(contract: ClaimContract, path: ClaimPath) -> ClaimRequest<'static> {
        ClaimRequest {
            contract,
            path,
            claimer: ClaimerAttrs::default(),
            filter: ClaimFilter::default(),
        }
    }

    const CONTRACTS: [ClaimContract; 2] = [ClaimContract::Current, ClaimContract::Fdr9178];

    fn all_paths() -> Vec<ClaimPath> {
        vec![
            ClaimPath::Automatic,
            ClaimPath::ById {
                owner_override: false,
            },
            ClaimPath::ById {
                owner_override: true,
            },
            ClaimPath::TakeOver {
                holder_consents: false,
            },
            ClaimPath::TakeOver {
                holder_consents: true,
            },
        ]
    }

    fn eligible(override_recorded: bool) -> ClaimEligibility {
        ClaimEligibility::Eligible(ClaimGrant {
            override_recorded,
            transfer: None,
        })
    }

    #[test]
    fn pmo_rel_claim_requires_requirements_and_filter() {
        let lane7 = ClaimerAttrs {
            lane: Some("lane-7"),
            platform: Some("openchamber"),
            ..ClaimerAttrs::default()
        };
        let needs_lane7 = TaskRequirements {
            lane: Some("lane-7"),
            ..TaskRequirements::default()
        };
        let needs_muse = TaskRequirements {
            platform: Some("muse"),
            ..TaskRequirements::default()
        };
        let code_only = ClaimFilter {
            queue: Some("code"),
            ..ClaimFilter::default()
        };
        let fleet_only = ClaimFilter {
            queue: Some("fleet"),
            ..ClaimFilter::default()
        };
        for contract in CONTRACTS {
            let pick = |claimer, filter, requires| {
                let req = ClaimRequest {
                    contract,
                    path: ClaimPath::Automatic,
                    claimer,
                    filter,
                };
                claim_eligibility(
                    &req,
                    &ClaimCandidate {
                        requires,
                        ..queued()
                    },
                )
            };
            // Defaults: no requirements and an empty filter are both
            // true, so the pick is a plain priority pick.
            assert!(ClaimFilter::default().is_empty());
            assert_eq!(
                pick(
                    ClaimerAttrs::default(),
                    ClaimFilter::default(),
                    TaskRequirements::default()
                ),
                eligible(false)
            );
            // Both sides hold: eligible.
            assert_eq!(pick(lane7, code_only, needs_lane7), eligible(false));
            // Requirements unmet, filter matches: refused.
            assert_eq!(
                pick(lane7, code_only, needs_muse),
                ClaimEligibility::Refused(ClaimRefusal::RequirementsUnmet("platform"))
            );
            // A claimer that does not declare the attribute does not
            // meet the requirement.
            assert_eq!(
                pick(ClaimerAttrs::default(), code_only, needs_lane7),
                ClaimEligibility::Refused(ClaimRefusal::RequirementsUnmet("lane"))
            );
            // Requirements met, filter excludes: refused.
            assert_eq!(
                pick(lane7, fleet_only, needs_lane7),
                ClaimEligibility::Refused(ClaimRefusal::FilterExcludes)
            );
            // Requirements bind every door; the filter is pick-only.
            for path in [
                ClaimPath::ById {
                    owner_override: false,
                },
                ClaimPath::ById {
                    owner_override: true,
                },
            ] {
                let by_id = |filter, requires| {
                    let req = ClaimRequest {
                        contract,
                        path,
                        claimer: lane7,
                        filter,
                    };
                    claim_eligibility(
                        &req,
                        &ClaimCandidate {
                            requires,
                            ..queued()
                        },
                    )
                };
                assert_eq!(by_id(fleet_only, needs_lane7), eligible(false));
                assert_eq!(
                    by_id(code_only, needs_muse),
                    ClaimEligibility::Refused(ClaimRefusal::RequirementsUnmet("platform"))
                );
            }
            let held = ClaimCandidate {
                state: QueueState::Claimed,
                hold: ClaimHold::Live {
                    by_requester: false,
                },
                requires: needs_muse,
                ..queued()
            };
            let take = ClaimRequest {
                contract,
                path: ClaimPath::TakeOver {
                    holder_consents: true,
                },
                claimer: lane7,
                filter: ClaimFilter::default(),
            };
            assert_eq!(
                claim_eligibility(&take, &held),
                ClaimEligibility::Refused(ClaimRefusal::RequirementsUnmet("platform"))
            );
        }
    }

    #[test]
    fn pmo_rel_manual_only_is_eligibility_not_directive() {
        let manual = ClaimCandidate {
            manual_only: true,
            ..queued()
        };
        let auto = request(ClaimContract::Fdr9178, ClaimPath::Automatic);
        // FDR-0004: the automatic pick never selects it, Do Now or not.
        for do_now in [false, true] {
            assert_eq!(
                claim_eligibility(&auto, &ClaimCandidate { do_now, ..manual }),
                ClaimEligibility::Refused(ClaimRefusal::ManualOnly)
            );
        }
        // A Do Now item that is not manual-only is an ordinary pick:
        // the directive is urgency, never eligibility.
        assert_eq!(
            claim_eligibility(
                &auto,
                &ClaimCandidate {
                    do_now: true,
                    ..queued()
                }
            ),
            eligible(false)
        );
        // The explicit by-id door is the one that reaches it.
        for owner_override in [false, true] {
            let by_id = request(ClaimContract::Fdr9178, ClaimPath::ById { owner_override });
            assert_eq!(claim_eligibility(&by_id, &manual), eligible(false));
        }
        // The persisted exclusion applies to legacy as well as current
        // request contracts; no automatic picker may select the row.
        assert_eq!(
            claim_eligibility(
                &request(ClaimContract::Current, ClaimPath::Automatic),
                &manual
            ),
            ClaimEligibility::Refused(ClaimRefusal::ManualOnly)
        );
        // Do Now never changes any door's answer on any row shape.
        let shapes = [
            queued(),
            manual,
            ClaimCandidate {
                state: QueueState::Parked,
                wait_due: false,
                ..queued()
            },
            ClaimCandidate {
                attempts: 3,
                ..queued()
            },
            ClaimCandidate {
                state: QueueState::Claimed,
                hold: ClaimHold::Live {
                    by_requester: false,
                },
                ..manual
            },
        ];
        for contract in CONTRACTS {
            for path in all_paths() {
                let req = request(contract, path);
                for shape in shapes {
                    assert_eq!(
                        claim_eligibility(
                            &req,
                            &ClaimCandidate {
                                do_now: true,
                                ..shape
                            }
                        ),
                        claim_eligibility(
                            &req,
                            &ClaimCandidate {
                                do_now: false,
                                ..shape
                            }
                        ),
                        "{contract:?} {path:?} {shape:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn pmo_rel_claim_expired_but_unreclaimed_is_taken_by_no_door() {
        let expired = ClaimCandidate {
            state: QueueState::Claimed,
            hold: ClaimHold::Expired,
            ..queued()
        };
        for contract in CONTRACTS {
            for path in all_paths() {
                assert_eq!(
                    claim_eligibility(&request(contract, path), &expired),
                    ClaimEligibility::Refused(ClaimRefusal::ExpiredAwaitingReclaim),
                    "{contract:?} {path:?}"
                );
            }
        }
    }

    #[test]
    fn pmo_rel_claim_parked_capped_and_blocked_rows() {
        let parked = ClaimCandidate {
            state: QueueState::Parked,
            wait_due: false,
            ..queued()
        };
        let capped = ClaimCandidate {
            attempts: 3,
            ..queued()
        };
        let not_due = ClaimCandidate {
            wait_due: false,
            ..queued()
        };
        let blocked = ClaimCandidate {
            state: QueueState::Blocked,
            ..queued()
        };
        let plain = ClaimPath::ById {
            owner_override: false,
        };
        let overriding = ClaimPath::ById {
            owner_override: true,
        };
        let refused = ClaimEligibility::Refused;
        for contract in CONTRACTS {
            let auto = request(contract, ClaimPath::Automatic);
            assert_eq!(
                claim_eligibility(&auto, &parked),
                refused(ClaimRefusal::NotYetDue)
            );
            assert_eq!(
                claim_eligibility(
                    &auto,
                    &ClaimCandidate {
                        wait_due: true,
                        ..parked
                    }
                ),
                eligible(false),
                "a due timer park is released through the pick (FDR-0008)"
            );
            assert_eq!(
                claim_eligibility(&auto, &capped),
                refused(ClaimRefusal::AttemptCap)
            );
            assert_eq!(
                claim_eligibility(&request(contract, plain), &parked),
                refused(ClaimRefusal::ParkedNeedsOverride)
            );
            assert_eq!(
                claim_eligibility(&request(contract, plain), &capped),
                refused(ClaimRefusal::AttemptCap)
            );
            for path in all_paths() {
                assert_eq!(
                    claim_eligibility(&request(contract, path), &blocked),
                    refused(ClaimRefusal::Blocked)
                );
            }
        }
        // FDR-0002: only the recorded override reaches parked, capped
        // and not-yet-due rows by id; today the override does not exist.
        let fdr = request(ClaimContract::Fdr9178, overriding);
        let current = request(ClaimContract::Current, overriding);
        for row in [parked, capped, not_due] {
            assert_eq!(claim_eligibility(&fdr, &row), eligible(true));
            assert!(matches!(
                claim_eligibility(&current, &row),
                ClaimEligibility::Refused(_)
            ));
        }
        // An override on a row that needed none records none.
        assert_eq!(claim_eligibility(&fdr, &queued()), eligible(false));
    }

    #[test]
    fn pmo_rel_claim_live_claims_skip_take_over_and_idempotence() {
        let theirs = ClaimCandidate {
            state: QueueState::Claimed,
            hold: ClaimHold::Live {
                by_requester: false,
            },
            ..queued()
        };
        let mine = ClaimCandidate {
            hold: ClaimHold::Live { by_requester: true },
            ..theirs
        };
        let by_id = ClaimPath::ById {
            owner_override: true,
        };
        let take = |holder_consents| ClaimPath::TakeOver { holder_consents };
        for contract in CONTRACTS {
            // Skip by default on every non-transfer door.
            for path in [ClaimPath::Automatic, by_id] {
                assert_eq!(
                    claim_eligibility(&request(contract, path), &theirs),
                    ClaimEligibility::Refused(ClaimRefusal::LiveClaimHeld)
                );
            }
            // A take-over needs a live claim to move.
            assert_eq!(
                claim_eligibility(&request(contract, take(true)), &queued()),
                ClaimEligibility::Refused(ClaimRefusal::NoLiveClaimToMove)
            );
        }
        // Today: only the holder can give the task away (#8210).
        let current = |path| claim_eligibility(&request(ClaimContract::Current, path), &theirs);
        assert_eq!(
            current(take(false)),
            ClaimEligibility::Refused(ClaimRefusal::HolderConsentRequired)
        );
        assert_eq!(
            current(take(true)),
            ClaimEligibility::Eligible(ClaimGrant {
                override_recorded: false,
                transfer: Some(ClaimTransfer::HolderConsent),
            })
        );
        // #9178: --take-over moves it without consent, recorded as such.
        for consents in [false, true] {
            assert_eq!(
                claim_eligibility(&request(ClaimContract::Fdr9178, take(consents)), &theirs),
                ClaimEligibility::Eligible(ClaimGrant {
                    override_recorded: false,
                    transfer: Some(ClaimTransfer::TakeOver),
                })
            );
        }
        // FDR-0002: repeating one's own claim is idempotent; today the
        // by-id door refuses any claimed row.
        assert_eq!(
            claim_eligibility(&request(ClaimContract::Fdr9178, by_id), &mine),
            ClaimEligibility::AlreadyOwned
        );
        assert_eq!(
            claim_eligibility(&request(ClaimContract::Current, by_id), &mine),
            ClaimEligibility::Refused(ClaimRefusal::LiveClaimHeld)
        );
    }

    #[test]
    fn pmo_rel_claim_batch_outcomes_are_per_task_and_keep_the_existing_cap() {
        let req = request(
            ClaimContract::Fdr9178,
            ClaimPath::ById {
                owner_override: false,
            },
        );
        let theirs = ClaimCandidate {
            state: QueueState::Claimed,
            hold: ClaimHold::Live {
                by_requester: false,
            },
            ..queued()
        };
        let mine = ClaimCandidate {
            hold: ClaimHold::Live { by_requester: true },
            ..theirs
        };
        let parked = ClaimCandidate {
            state: QueueState::Parked,
            ..queued()
        };
        let batch = [Some(queued()), Some(mine), Some(theirs), None, Some(parked)];
        let outcomes = batch_claim_outcomes(&req, &batch).expect("within the cap");
        let spellings: Vec<&str> = outcomes.iter().map(BatchOutcome::as_str).collect();
        assert_eq!(
            spellings,
            [
                "claimed",
                "already-owned-by-this-session",
                "skipped-claimed",
                "not-found",
                "failed"
            ]
        );
        assert_eq!(
            outcomes[4],
            BatchOutcome::Failed(ClaimRefusal::ParkedNeedsOverride)
        );
        // Each outcome is the single-task answer: order and company
        // never change it.
        for (i, task) in batch.iter().enumerate() {
            let alone = batch_claim_outcomes(&req, std::slice::from_ref(task)).unwrap();
            assert_eq!(alone[0], outcomes[i]);
        }
        // The batch bound is the existing BATCH_CLAIM_MAX, left as is.
        let cap = crate::BATCH_CLAIM_MAX as usize;
        assert!(batch_claim_outcomes(&req, &vec![Some(queued()); cap]).is_ok());
        assert_eq!(
            batch_claim_outcomes(&req, &vec![Some(queued()); cap + 1]),
            Err(BatchRefusal::OverCap)
        );
        assert_eq!(batch_claim_outcomes(&req, &[]), Err(BatchRefusal::Empty));
    }

    #[test]
    fn pmo_rel_claim_empty_filter_and_handoff_sink() {
        let auto = request(ClaimContract::Fdr9178, ClaimPath::Automatic);
        // An empty filter matches a task with no labels and any repo.
        let bare = ClaimCandidate {
            meta: TaskMeta {
                repo: "",
                queue: "",
                labels: NO_LABELS,
            },
            ..queued()
        };
        assert_eq!(claim_eligibility(&auto, &bare), eligible(false));
        // A label term against a task without that label excludes it.
        let labelled = ClaimRequest {
            filter: ClaimFilter {
                label: Some("kind/design"),
                ..ClaimFilter::default()
            },
            ..auto
        };
        assert_eq!(
            claim_eligibility(&labelled, &bare),
            ClaimEligibility::Refused(ClaimRefusal::FilterExcludes)
        );
        assert_eq!(claim_eligibility(&labelled, &queued()), eligible(false));
        // Handoff sink rows are collected at +0 by pick and by id;
        // a bound handed_off row is not claimable.
        let sink = ClaimCandidate {
            state: QueueState::HandedOff,
            handoff_sink: true,
            ..queued()
        };
        let bound = ClaimCandidate {
            handoff_sink: false,
            ..sink
        };
        for contract in CONTRACTS {
            for path in [
                ClaimPath::Automatic,
                ClaimPath::ById {
                    owner_override: false,
                },
            ] {
                let req = request(contract, path);
                assert_eq!(claim_eligibility(&req, &sink), eligible(false));
                assert_eq!(
                    claim_eligibility(&req, &bound),
                    ClaimEligibility::Refused(ClaimRefusal::HandedOffBound)
                );
            }
        }
    }
}

#[cfg(test)]
mod cli04_tests {
    use super::*;
    use std::collections::HashMap;

    fn work_ref(id: &str) -> WorkRef {
        WorkRef::new("developing-today/code", id).unwrap()
    }

    fn granted(id: &str) -> ClaimOutcome {
        ClaimOutcome::Granted(ClaimedItem {
            work: work_ref(id),
            work_version: "v1".to_string(),
            fence_generation: 7,
        })
    }

    /// A fake broker whose pick revalidates at claim time: the
    /// preview sees the snapshot, the pick sees the live set.
    #[derive(Default)]
    struct FakeClaim {
        preview_result: Option<Preview>,
        pick_result: Option<ClaimOutcome>,
        intent_results: Vec<ClaimOutcome>,
        pick_calls: Vec<PickRequest>,
        intent_calls: Vec<ClaimIntent>,
        preview_calls: usize,
        stored: HashMap<String, WorkReceipt>,
        store_calls: usize,
    }

    impl ClaimPort for FakeClaim {
        fn pick(&mut self, request: &PickRequest) -> ClaimOutcome {
            self.pick_calls.push(request.clone());
            self.pick_result
                .take()
                .unwrap_or(ClaimOutcome::NothingClaimable)
        }
        fn claim_intent(&mut self, intent: &ClaimIntent) -> ClaimOutcome {
            self.intent_calls.push(intent.clone());
            if self.intent_results.is_empty() {
                ClaimOutcome::NothingClaimable
            } else {
                self.intent_results.remove(0)
            }
        }
        fn preview(&mut self, _request: &PickRequest) -> Option<Preview> {
            self.preview_calls += 1;
            self.preview_result.clone()
        }
        fn stored_receipt(&mut self, operation_id: &str) -> Option<WorkReceipt> {
            self.stored.get(operation_id).cloned()
        }
        fn store_receipt(&mut self, receipt: &WorkReceipt) {
            self.store_calls += 1;
            self.stored
                .insert(receipt.operation_id.clone(), receipt.clone());
        }
    }

    #[derive(Default)]
    struct FakeInspect {
        results: HashMap<String, Result<InspectedWork, WorkInspectionLookupError>>,
        calls: usize,
    }

    impl InspectPort for FakeInspect {
        fn inspect(
            &mut self,
            work_ref: &WorkRef,
        ) -> Result<InspectedWork, WorkInspectionLookupError> {
            self.calls += 1;
            self.results
                .get(&work_ref.work_id)
                .cloned()
                .unwrap_or_else(|| {
                    Err(WorkInspectionLookupError::NotFoundByRef {
                        requested: work_ref.clone(),
                    })
                })
        }
    }

    #[derive(Default)]
    struct FakeHydrate {
        result: Option<HydrationResult>,
        calls: Vec<(WorkRef, HydrateMode)>,
    }

    impl HydratePort for FakeHydrate {
        fn hydrate(&mut self, work: &WorkRef, mode: HydrateMode) -> HydrationResult {
            self.calls.push((work.clone(), mode));
            self.result.clone().unwrap_or(HydrationResult {
                status: HydrationStatus::Complete,
                current_generation: 3,
            })
        }
    }

    fn inspection(id: &str) -> WorkInspection {
        WorkInspection {
            identity: work_ref(id),
            workflow: unknown_observation(),
            readiness: unknown_observation(),
            ownership_execution: unknown_observation(),
            remote_resources: unknown_observation(),
        }
    }

    fn unknown_observation<T>() -> ProjectionObservation<T> {
        ProjectionObservation::Unknown {
            provenance: ProjectionProvenance {
                source: "cli04-fixture".to_string(),
                observed_at: None,
                version: None,
            },
        }
    }

    fn next_options() -> WorkNextOptions {
        WorkNextOptions {
            operation_id: "op-1".to_string(),
            flags: ClaimFlags {
                worker: "lane-a".to_string(),
                ..ClaimFlags::default()
            },
            claim: true,
            ready: false,
            hydrate: None,
            exploration: Vec::new(),
        }
    }

    fn open_options() -> WorkOpenOptions {
        WorkOpenOptions {
            operation_id: "op-open".to_string(),
            worker: "lane-a".to_string(),
            claim: true,
            expected_version: None,
            hydrate: None,
            bind: None,
        }
    }

    /// Oracle (the slice's first failing test): the preview shows
    /// item A from the snapshot, then A becomes ineligible; `--claim`
    /// calls `pick` exactly once — never `claim_intent`, never a
    /// by-id claim of the previewed item — and returns what the
    /// shared claim path returned (B, claimed by the broker's own
    /// revalidation).
    #[test]
    fn work_next_revalidates_eligibility_through_shared_claim_path() {
        let mut claim = FakeClaim {
            preview_result: Some(Preview {
                work: work_ref("842"),
                work_version: "v1".to_string(),
                snapshot_ref: "snap-1".to_string(),
                reasons: vec!["head_of_selection".to_string()],
            }),
            // A is ineligible by claim time; the broker's pick
            // revalidates and grants B instead.
            pick_result: Some(granted("843")),
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let receipt = work_next(&mut claim, &mut hydrate, &next_options()).unwrap();
        assert_eq!(claim.pick_calls.len(), 1);
        assert!(claim.intent_calls.is_empty());
        assert_eq!(claim.preview_calls, 0);
        assert_eq!(receipt.outcome, Outcome::Accepted);
        assert_eq!(
            receipt.claimed.as_ref().map(|item| &item.work),
            Some(&work_ref("843"))
        );
    }

    /// Oracle: the pick request built for `work next --claim` equals
    /// the one built for `queue claim` with the same flags.
    #[test]
    fn work_next_claim_and_queue_claim_send_identical_pick_requests() {
        let flags = ClaimFlags {
            worker: "lane-a".to_string(),
            queue: Some("code".to_string()),
            repo: Some("developing-today/code".to_string()),
            label: Some("kind/bug".to_string()),
            pool: Some("workhorse".to_string()),
            platform: Some("linux".to_string()),
            lane: Some("lane-a".to_string()),
            model: None,
            bind: Some("session-1".to_string()),
            lease_seconds: Some(900),
        };
        assert_eq!(
            work_next_pick_request(&flags),
            queue_claim_pick_request(&flags)
        );
    }

    /// Oracle: a preview calls only `preview`; the fake records no
    /// claim call of either shape, and the receipt claims nothing.
    #[test]
    fn work_next_preview_never_claims() {
        let mut claim = FakeClaim {
            preview_result: Some(Preview {
                work: work_ref("842"),
                work_version: "v1".to_string(),
                snapshot_ref: "snap-1".to_string(),
                reasons: vec![],
            }),
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let mut options = next_options();
        options.claim = false;
        options.ready = true;
        let receipt = work_next(&mut claim, &mut hydrate, &options).unwrap();
        assert_eq!(claim.preview_calls, 1);
        assert!(claim.pick_calls.is_empty());
        assert!(claim.intent_calls.is_empty());
        assert_eq!(claim.store_calls, 0);
        assert_eq!(receipt.outcome, Outcome::Accepted);
        assert!(receipt.claimed.is_none());
        assert!(receipt.ready_only);
        assert_eq!(
            receipt.preview.as_ref().map(|p| &p.work),
            Some(&work_ref("842"))
        );
    }

    /// Oracle: a three-candidate exploration sample yields exactly
    /// one `claim_intent`; a stale result falls back to exactly one
    /// ordinary `pick` and never claims a second sampled candidate.
    #[test]
    fn work_next_claims_at_most_once_under_exploration() {
        let mut options = next_options();
        options.exploration = vec![work_ref("1"), work_ref("2"), work_ref("3")];

        // Granted on the first sampled candidate: one intent, no pick.
        let mut claim = FakeClaim {
            intent_results: vec![granted("1")],
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let receipt = work_next(&mut claim, &mut hydrate, &options).unwrap();
        assert_eq!(claim.intent_calls.len(), 1);
        assert_eq!(claim.intent_calls[0].source, ClaimSource::Exploration);
        assert!(claim.pick_calls.is_empty());
        assert_eq!(receipt.outcome, Outcome::Accepted);

        // Stale sampled candidate: one intent, then one pick.
        let mut claim = FakeClaim {
            intent_results: vec![ClaimOutcome::Refused {
                code: "stale_item".to_string(),
            }],
            pick_result: Some(granted("9")),
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let receipt = work_next(&mut claim, &mut hydrate, &options).unwrap();
        assert_eq!(claim.intent_calls.len(), 1);
        assert_eq!(claim.pick_calls.len(), 1);
        assert_eq!(
            receipt.claimed.as_ref().map(|item| &item.work),
            Some(&work_ref("9"))
        );
    }

    /// Oracle: an ambiguous lookup ends the command `rejected` with
    /// no claim call and no hydrate call.
    #[test]
    fn work_open_ambiguous_ref_writes_nothing() {
        let mut inspect = FakeInspect::default();
        inspect.results.insert(
            "842".to_string(),
            Err(WorkInspectionLookupError::Ambiguous {
                work_id: "842".to_string(),
                authorities: vec![
                    "developing-today/code".to_string(),
                    "developing-today/fleet".to_string(),
                ],
            }),
        );
        let mut claim = FakeClaim::default();
        let mut hydrate = FakeHydrate::default();
        let mut options = open_options();
        options.hydrate = Some(HydrateMode::Full);
        let receipt = work_open(
            &mut claim,
            &mut inspect,
            &mut hydrate,
            &work_ref("842"),
            &options,
        );
        assert_eq!(receipt.outcome, Outcome::Rejected);
        assert_eq!(receipt.code.as_deref(), Some("ambiguous_ref"));
        assert!(claim.intent_calls.is_empty());
        assert!(claim.pick_calls.is_empty());
        assert!(hydrate.calls.is_empty());
    }

    /// Oracle: `claim_intent.expected_work_version` equals the
    /// inspection's version; an explicit mismatching version is
    /// `conflict` with no claim call.
    #[test]
    fn work_open_claim_uses_inspected_version() {
        let mut inspect = FakeInspect::default();
        inspect.results.insert(
            "842".to_string(),
            Ok(InspectedWork {
                inspection: inspection("842"),
                work_version: "v5".to_string(),
            }),
        );
        let mut claim = FakeClaim {
            intent_results: vec![granted("842")],
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let receipt = work_open(
            &mut claim,
            &mut inspect,
            &mut hydrate,
            &work_ref("842"),
            &open_options(),
        );
        assert_eq!(receipt.outcome, Outcome::Accepted);
        assert_eq!(claim.intent_calls.len(), 1);
        assert_eq!(claim.intent_calls[0].source, ClaimSource::OperatorPick);
        assert_eq!(
            claim.intent_calls[0].expected_work_version.as_deref(),
            Some("v5")
        );

        // Explicit version that disagrees with the read: conflict,
        // and no claim is sent.
        let mut claim = FakeClaim::default();
        let mut hydrate = FakeHydrate::default();
        let mut options = open_options();
        options.operation_id = "op-open-2".to_string();
        options.expected_version = Some("v4".to_string());
        let receipt = work_open(
            &mut claim,
            &mut inspect,
            &mut hydrate,
            &work_ref("842"),
            &options,
        );
        assert_eq!(receipt.outcome, Outcome::Conflict);
        assert_eq!(receipt.code.as_deref(), Some("expected_version_mismatch"));
        assert!(claim.intent_calls.is_empty());
    }

    /// Oracle: claim granted, hydrate failed — the outcome is
    /// `partial`, the lease stays held (no release exists to call),
    /// and the receipt names the fence generation and the hydration
    /// generation still current.
    #[test]
    fn work_next_partial_hydration_keeps_claim_and_reports_partial() {
        let mut claim = FakeClaim {
            pick_result: Some(granted("842")),
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate {
            result: Some(HydrationResult {
                status: HydrationStatus::Failed,
                current_generation: 2,
            }),
            calls: Vec::new(),
        };
        let mut options = next_options();
        options.hydrate = Some(HydrateMode::Full);
        let receipt = work_next(&mut claim, &mut hydrate, &options).unwrap();
        assert_eq!(receipt.outcome, Outcome::Partial);
        assert_eq!(receipt.code.as_deref(), Some("hydration_failed"));
        let claimed = receipt.claimed.as_ref().expect("claim held");
        assert_eq!(claimed.fence_generation, 7);
        assert_eq!(receipt.hydration_generation, Some(2));
        assert_eq!(hydrate.calls.len(), 1);
        assert_eq!(hydrate.calls[0].1, HydrateMode::Full);
    }

    /// Oracle: the same `operation_id` twice produces one claim and
    /// identical receipts.
    #[test]
    fn work_next_replay_returns_stored_claim() {
        let mut claim = FakeClaim {
            pick_result: Some(granted("842")),
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let options = next_options();
        let first = work_next(&mut claim, &mut hydrate, &options).unwrap();
        let second = work_next(&mut claim, &mut hydrate, &options).unwrap();
        assert_eq!(claim.pick_calls.len(), 1);
        assert_eq!(first, second);
    }

    /// Oracle: `work next --hydrate` without `--claim` is refused
    /// before any port call.
    #[test]
    fn work_next_hydrate_without_claim_is_usage_error() {
        let mut claim = FakeClaim::default();
        let mut hydrate = FakeHydrate::default();
        let mut options = next_options();
        options.claim = false;
        options.hydrate = Some(HydrateMode::Full);
        let error = work_next(&mut claim, &mut hydrate, &options).unwrap_err();
        assert_eq!(error, CompositionError::HydrateWithoutClaim);
        assert_eq!(error.code(), "conflicting_flags");
        assert_eq!(claim.preview_calls, 0);
        assert!(claim.pick_calls.is_empty());
        assert!(claim.intent_calls.is_empty());
        assert!(hydrate.calls.is_empty());
    }

    /// Negative coverage: an empty queue is `rejected` with
    /// `nothing_claimable`, not a failure and not a claim.
    #[test]
    fn work_next_nothing_claimable_is_an_answer() {
        let mut claim = FakeClaim {
            pick_result: Some(ClaimOutcome::NothingClaimable),
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let receipt = work_next(&mut claim, &mut hydrate, &next_options()).unwrap();
        assert_eq!(receipt.outcome, Outcome::Rejected);
        assert_eq!(receipt.code.as_deref(), Some("nothing_claimable"));
        assert!(receipt.claimed.is_none());
    }

    /// Negative coverage: a claim sent but unconfirmed is
    /// `uncertain`, never a false verified/completed result.
    #[test]
    fn work_next_unknown_claim_outcome_is_uncertain() {
        let mut claim = FakeClaim {
            pick_result: Some(ClaimOutcome::Unknown),
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let receipt = work_next(&mut claim, &mut hydrate, &next_options()).unwrap();
        assert_eq!(receipt.outcome, Outcome::Uncertain);
        assert!(receipt.claimed.is_none());
    }

    /// Negative coverage: a stale by-id claim passes the refusal
    /// through unchanged as `conflict` and writes nothing further.
    #[test]
    fn work_open_stale_version_refusal_passes_through() {
        let mut inspect = FakeInspect::default();
        inspect.results.insert(
            "842".to_string(),
            Ok(InspectedWork {
                inspection: inspection("842"),
                work_version: "v5".to_string(),
            }),
        );
        let mut claim = FakeClaim {
            intent_results: vec![ClaimOutcome::Refused {
                code: "stale_item".to_string(),
            }],
            ..FakeClaim::default()
        };
        let mut hydrate = FakeHydrate::default();
        let receipt = work_open(
            &mut claim,
            &mut inspect,
            &mut hydrate,
            &work_ref("842"),
            &open_options(),
        );
        assert_eq!(receipt.outcome, Outcome::Conflict);
        assert_eq!(receipt.code.as_deref(), Some("stale_item"));
        assert!(receipt.claimed.is_none());
        assert!(hydrate.calls.is_empty());
    }
}

#[cfg(test)]
mod cli05_tests {
    use super::super::journal::{
        CHECKPOINT_SCHEMA_VERSION, CommitRef, JournalVisibility, TestState,
    };
    use super::*;

    fn checkpoint(id: &str) -> CheckpointRef {
        CheckpointRef {
            schema_version: CHECKPOINT_SCHEMA_VERSION.to_string(),
            checkpoint_id: id.to_string(),
            work: WorkRef::new("local", "9502").unwrap(),
            sequence: "7".to_string(),
            objective: "Land CLI-05".to_string(),
            completed_steps: vec!["claim".to_string()],
            outstanding_work: vec!["verify".to_string()],
            important_paths: vec![],
            commit: CommitRef {
                branch: "xaltha/9502-cli05-lifecycle".to_string(),
                head_sha: "ac59375f7e111111111111111111111111111111".to_string(),
            },
            tests: TestState {
                run_ref: None,
                passed: vec![],
                pending: vec![],
                failed: vec![],
            },
            blockers: vec![],
            cursors: vec![],
            hydration: None,
            next_action: "Resume and verify".to_string(),
            session_ref: None,
            worker_ref: Some("xaltha".to_string()),
            created_at: "2026-12-03T02:00:00Z".to_string(),
            supersedes: None,
            visibility: JournalVisibility::Private,
        }
    }

    struct FakeLifecycle {
        stored: Option<LifecycleReceipt>,
        checkpoint_result: Result<(), String>,
        ack: Option<TransitionAck>,
        release_ok: bool,
        transfer_to: Option<u64>,
        calls: Vec<&'static str>,
    }

    impl Default for FakeLifecycle {
        fn default() -> Self {
            Self {
                stored: None,
                checkpoint_result: Ok(()),
                ack: None,
                release_ok: true,
                transfer_to: None,
                calls: Vec::new(),
            }
        }
    }

    impl LifecyclePort for FakeLifecycle {
        fn stored_receipt(&mut self, _: &str) -> Option<LifecycleReceipt> {
            self.stored.clone()
        }
        fn store_receipt(&mut self, receipt: &LifecycleReceipt) {
            self.stored = Some(receipt.clone());
        }
        fn write_checkpoint(&mut self, _: &CheckpointRef) -> Result<(), String> {
            self.calls.push("checkpoint");
            self.checkpoint_result.clone()
        }
        fn transition(&mut self, _: &WorkRef, _: WorkflowState) -> TransitionAck {
            self.calls.push("transition");
            self.ack.unwrap_or(TransitionAck::Completed)
        }
        fn release_lease(&mut self, _: &WorkRef, _: u64) -> bool {
            self.calls.push("release");
            self.release_ok
        }
        fn transfer_lease(&mut self, _: &WorkRef, _: &str) -> Option<u64> {
            self.calls.push("transfer");
            self.transfer_to
        }
    }

    fn active_record() -> LifecycleRecord {
        LifecycleRecord {
            work: WorkRef::new("local", "9502").unwrap(),
            state: WorkflowState::Active,
            lease_generation: Some(3),
            owner: Some("xaltha".to_string()),
        }
    }

    fn options(verb: LifecycleVerb) -> LifecycleOptions {
        LifecycleOptions {
            operation_id: "op-cli05-1".to_string(),
            verb,
            reason: Some("waiting on a runner".to_string()),
            checkpoint: None,
            release_lease: false,
            expected_lease_generation: Some(3),
            actor_authorized: true,
            to_worker: None,
            blockers_clear: true,
        }
    }

    /// CLI-05 oracle: a park that releases the lease requires a
    /// durable checkpoint before the release. No checkpoint — or a
    /// checkpoint that does not become durable — means no
    /// transition and no release; a durable checkpoint orders the
    /// steps checkpoint -> transition -> release.
    #[test]
    fn work_park_requires_durable_checkpoint_before_release() {
        let record = active_record();
        let mut opts = options(LifecycleVerb::Park);
        opts.release_lease = true;

        // No checkpoint at all: refused before any effect.
        let mut port = FakeLifecycle::default();
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.outcome, Outcome::Rejected);
        assert_eq!(
            receipt.code.as_deref(),
            Some("checkpoint_required_before_release")
        );
        assert_eq!(receipt.state_after, WorkflowState::Active);
        assert!(port.calls.is_empty(), "no effect may run: {:?}", port.calls);

        // Checkpoint presented but the durable write fails: still no
        // transition, no release, and the item is not reported parked.
        opts.checkpoint = Some(checkpoint("ckpt-9502-1"));
        let mut port = FakeLifecycle {
            checkpoint_result: Err("store unavailable".to_string()),
            ..FakeLifecycle::default()
        };
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.outcome, Outcome::Rejected);
        assert_eq!(receipt.code.as_deref(), Some("checkpoint_not_durable"));
        assert_eq!(receipt.state_after, WorkflowState::Active);
        assert_eq!(port.calls, ["checkpoint"]);

        // Durable checkpoint: park lands, lease released, step order
        // is checkpoint -> transition -> release.
        let mut port = FakeLifecycle::default();
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.outcome, Outcome::Accepted);
        assert_eq!(receipt.state_after, WorkflowState::Parked);
        assert_eq!(receipt.lease_generation_after, None);
        assert_eq!(receipt.checkpoint_id.as_deref(), Some("ckpt-9502-1"));
        assert_eq!(port.calls, ["checkpoint", "transition", "release"]);
        assert!(receipt.execution.delivered);
        assert!(receipt.execution.acknowledged);
        assert!(receipt.execution.started);
    }

    #[test]
    fn work_park_release_failure_is_partial_with_release_only_recovery() {
        let record = active_record();
        let mut opts = options(LifecycleVerb::Park);
        opts.release_lease = true;
        opts.checkpoint = Some(checkpoint("ckpt-9502-2"));
        let mut port = FakeLifecycle {
            release_ok: false,
            ..FakeLifecycle::default()
        };
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.outcome, Outcome::Partial);
        assert_eq!(receipt.code.as_deref(), Some("lease_release_failed"));
        assert_eq!(receipt.state_after, WorkflowState::Parked);
        assert_eq!(receipt.lease_generation_after, Some(3));
        assert_eq!(receipt.recovery, Some(RecoveryStep::ReleaseLeaseOnly));
    }

    #[test]
    fn work_lifecycle_receipt_separates_delivery_ack_and_start() {
        let record = active_record();
        let opts = options(LifecycleVerb::Block);
        // Delivered but unacknowledged: uncertain, never accepted,
        // and the state is not asserted moved.
        let mut port = FakeLifecycle {
            ack: Some(TransitionAck::DeliveredUnacknowledged),
            ..FakeLifecycle::default()
        };
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.outcome, Outcome::Uncertain);
        assert!(receipt.execution.delivered);
        assert!(!receipt.execution.acknowledged);
        assert!(!receipt.execution.started);
        assert_eq!(receipt.state_after, WorkflowState::Active);
        // Acknowledged but not started: partial.
        let mut port = FakeLifecycle {
            ack: Some(TransitionAck::AcknowledgedNotStarted),
            ..FakeLifecycle::default()
        };
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.outcome, Outcome::Partial);
        assert!(receipt.execution.acknowledged);
        assert!(!receipt.execution.started);
    }

    #[test]
    fn work_lifecycle_negative_cases_mutate_nothing() {
        let record = active_record();
        // Unauthorized actor.
        let mut opts = options(LifecycleVerb::Block);
        opts.actor_authorized = false;
        let mut port = FakeLifecycle::default();
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.code.as_deref(), Some("unauthorized_actor"));
        assert!(port.calls.is_empty());
        // Stale lease generation the caller read.
        let mut opts = options(LifecycleVerb::Block);
        opts.expected_lease_generation = Some(2);
        let mut port = FakeLifecycle::default();
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.outcome, Outcome::Conflict);
        assert_eq!(receipt.code.as_deref(), Some("stale_lease_generation"));
        assert!(port.calls.is_empty());
        // Block without a reason.
        let mut opts = options(LifecycleVerb::Block);
        opts.reason = None;
        let mut port = FakeLifecycle::default();
        let receipt = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(receipt.code.as_deref(), Some("reason_required"));
        assert!(port.calls.is_empty());
        // Invalid transition: park a completed item.
        let done = LifecycleRecord {
            state: WorkflowState::Completed,
            lease_generation: None,
            owner: None,
            ..active_record()
        };
        let mut opts = options(LifecycleVerb::Park);
        opts.expected_lease_generation = None;
        let mut port = FakeLifecycle::default();
        let receipt = work_lifecycle(&mut port, &done, &opts);
        assert_eq!(receipt.code.as_deref(), Some("invalid_transition"));
        assert!(port.calls.is_empty());
        // Resume with unresolved blockers stays parked.
        let parked = LifecycleRecord {
            state: WorkflowState::Parked,
            lease_generation: None,
            owner: None,
            ..active_record()
        };
        let mut opts = options(LifecycleVerb::Resume);
        opts.expected_lease_generation = None;
        opts.blockers_clear = false;
        let mut port = FakeLifecycle::default();
        let receipt = work_lifecycle(&mut port, &parked, &opts);
        assert_eq!(receipt.code.as_deref(), Some("blockers_unresolved"));
        assert_eq!(receipt.state_after, WorkflowState::Parked);
        assert!(port.calls.is_empty());
    }

    #[test]
    fn work_lifecycle_replay_returns_stored_receipt_without_effects() {
        let record = active_record();
        let opts = options(LifecycleVerb::Block);
        let mut port = FakeLifecycle::default();
        let first = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(first.outcome, Outcome::Accepted);
        let calls_after_first = port.calls.len();
        let second = work_lifecycle(&mut port, &record, &opts);
        assert_eq!(second, first);
        assert_eq!(port.calls.len(), calls_after_first);
    }

    #[test]
    fn work_resume_and_handoff_take_a_strictly_greater_fence() {
        // Resume from parked: new fence issued, checkpoint retained
        // as history (no checkpoint step runs on resume).
        let parked = LifecycleRecord {
            state: WorkflowState::Parked,
            lease_generation: None,
            owner: Some("xaltha".to_string()),
            ..active_record()
        };
        let mut opts = options(LifecycleVerb::Resume);
        opts.expected_lease_generation = None;
        let mut port = FakeLifecycle {
            transfer_to: Some(1),
            ..FakeLifecycle::default()
        };
        let receipt = work_lifecycle(&mut port, &parked, &opts);
        assert_eq!(receipt.outcome, Outcome::Accepted);
        assert_eq!(receipt.state_after, WorkflowState::Active);
        assert_eq!(receipt.lease_generation_after, Some(1));
        // Handoff: a fence that does not increase is a failure.
        let mut opts = options(LifecycleVerb::Handoff);
        opts.to_worker = Some("felix".to_string());
        let mut port = FakeLifecycle {
            transfer_to: Some(3),
            ..FakeLifecycle::default()
        };
        let receipt = work_lifecycle(&mut port, &active_record(), &opts);
        assert_eq!(receipt.outcome, Outcome::Partial);
        assert_eq!(receipt.code.as_deref(), Some("lease_transfer_failed"));
        assert_eq!(receipt.recovery, Some(RecoveryStep::TransferLeaseOnly));
        // A greater fence succeeds and the state stays active.
        let mut port = FakeLifecycle {
            transfer_to: Some(4),
            ..FakeLifecycle::default()
        };
        let receipt = work_lifecycle(&mut port, &active_record(), &opts);
        assert_eq!(receipt.outcome, Outcome::Accepted);
        assert_eq!(receipt.lease_generation_after, Some(4));
    }
}
