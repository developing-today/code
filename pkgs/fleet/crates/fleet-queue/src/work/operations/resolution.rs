//! Canonical work resolution and effect-free routing decisions — DSP-04
//! (developing-today/code#9446; design parent #9203, program #9196).
//!
//! This planner consumes already-read queue, relation and session facts.
//! It performs no I/O and returns a decision only; adapters remain
//! responsible for authorization, leases, effects and read-back.

use crate::work::contracts::WorkRef;
use crate::work::relations::{Edge, ExternalRef};

use super::Verb;

/// A source locator from a verified provider event. `Number` represents
/// an unqualified number and therefore must fail when more than one
/// repository/resource matches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Locator {
    /// A repository and resource type were identified by the source.
    External(ExternalRef),
    /// A bare number with no repository or resource type.
    Number(String),
}

/// The session already bound to a task, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoundSession {
    /// Stable provider session reference.
    pub reference: String,
    /// The session is live and still owns this task.
    pub active: bool,
    /// The provider confirms that this session accepts instructions.
    pub supports_send: bool,
}

/// The read-only queue/project snapshot for one candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkItem {
    /// The external issue/PR locator linked to this work.
    pub external: ExternalRef,
    /// The canonical authority/work identity.
    pub work: WorkRef,
    /// The queue task, absent when the external resource has no task.
    pub task_id: Option<i64>,
    /// Queue eligibility gate from the authoritative task record.
    pub manual_only: bool,
    /// Current numeric priority, read-only in this planner.
    pub priority: Option<i64>,
    /// Existing authoritative task/session binding.
    pub bound_session: Option<BoundSession>,
}

/// The explicit authority granted by a validated #9178 manual-claim
/// operation. A `do-now` directive never supplies this permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ManualClaimAuthorization {
    /// The caller already passed the explicit owner/manual-claim policy.
    pub allowed: bool,
}

/// Inputs already read by the adapter. Relation completeness is
/// separate from the edge list: an incomplete read fails closed.
#[derive(Debug, Clone, Copy)]
pub struct Snapshot<'a> {
    /// Candidate issue/PR-to-work mappings.
    pub items: &'a [WorkItem],
    /// Typed relation edges for the queue snapshot.
    pub edges: &'a [Edge],
    /// Whether the relation read is complete for this work item.
    pub relations_complete: bool,
    /// Explicit #9178 authorization for an owner/manual-only claim.
    pub manual_claim: ManualClaimAuthorization,
}

/// Action selected by the pure policy table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteAction {
    /// Read-only inspection/status.
    Inspect,
    /// Route to triage without claiming or starting work.
    Triage,
    /// Send only through the existing capable task-bound session.
    ActiveSession,
    /// Request the existing validated direct-start path.
    DirectStart,
    /// Refuse an unsafe or unresolved route without an effect.
    Blocked,
}

/// Stable reason for the selected action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteReason {
    /// No candidate matches the source locator.
    NotFound,
    /// A number or locator names multiple canonical candidates.
    AmbiguousTarget,
    /// The same repository and number exist only as another resource kind.
    ResourceKindMismatch,
    /// The resolved issue/PR has no queue task.
    NoTask,
    /// Multiple queue tasks claim the same source resource.
    DuplicateTasks,
    /// The event's asserted pair differs from the resolved canonical pair.
    WorkIdentityMismatch,
    /// A read-only status request was selected.
    StatusRequested,
    /// A triage request was selected.
    TriageRequested,
    /// The request can use its current capable task-bound session.
    BoundSessionAvailable,
    /// No task-bound session exists; direct start may be considered.
    DirectStartRequested,
    /// A one-shot directive selected direct start without changing priority.
    DoNowRequested,
    /// An active hard dependency blocks a start or send.
    HardDependency,
    /// The relation snapshot is incomplete, so readiness is unknown.
    RelationsIncomplete,
    /// The task is manual-only and no validated manual claim was supplied.
    ManualOnly,
    /// A live session exists but does not support instruction delivery.
    BoundSessionUnsupported,
    /// This planner does not own the requested operation's effect handler.
    OperationOwnedElsewhere,
}

/// The planner's result. It carries no effects and never changes priority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecision {
    /// Canonical work selected, absent when resolution was not unique.
    pub target: Option<WorkRef>,
    /// Queue task selected, absent when resolution was not unique.
    pub task_id: Option<i64>,
    /// Safe next action.
    pub action: RouteAction,
    /// Why the action was chosen.
    pub reason: RouteReason,
    /// Deterministically sorted source/work candidates for explanation.
    pub candidate_refs: Vec<String>,
    /// Active hard-blocker edge ids, sorted numerically as strings.
    pub blocker_ids: Vec<String>,
    /// No route in this planner writes the task's numeric priority.
    pub priority_write: Option<i64>,
}

/// Resolve a source locator and choose a safe route from the observed
/// state. Hierarchy edges never count as blockers; only the relation
/// model's active hard `blocks` edges gate send/start.
pub fn plan_route(
    _verb: Verb,
    _locator: &Locator,
    _snapshot: Snapshot<'_>,
) -> RouteDecision {
    RouteDecision {
        target: None,
        task_id: None,
        action: RouteAction::Blocked,
        reason: RouteReason::NotFound,
        candidate_refs: Vec::new(),
        blocker_ids: Vec::new(),
        priority_write: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::relations::{
        Certainty, EdgeEnd, EdgeOrigin, EdgeStatus, Hardness, Provider, Provenance, Relation,
        ResourceKind,
    };

    fn external(repository: &str, kind: ResourceKind, number: &str) -> ExternalRef {
        ExternalRef {
            provider: Provider::Github,
            repository: repository.to_string(),
            resource_kind: kind,
            number: number.to_string(),
            node_id: Some(format!("node:{repository}:{kind:?}:{number}")),
        }
    }

    fn item(
        repository: &str,
        kind: ResourceKind,
        number: &str,
        task_id: Option<i64>,
        work_id: &str,
    ) -> WorkItem {
        WorkItem {
            external: external(repository, kind, number),
            work: WorkRef::new("local", work_id).unwrap(),
            task_id,
            manual_only: false,
            priority: Some(40),
            bound_session: None,
        }
    }

    fn edge(id: &str, source_id: &str, target_id: &str, hardness: Hardness) -> Edge {
        let source = EdgeEnd::FleetWork(WorkRef::new("local", source_id).unwrap());
        let target = EdgeEnd::FleetWork(WorkRef::new("local", target_id).unwrap());
        Edge {
            edge_id: id.to_string(),
            revision: "1".to_string(),
            relation: Relation::Blocks,
            role: None,
            source: source.clone(),
            target,
            source_key: source.key(),
            hardness,
            status: EdgeStatus::Active,
            reason_code: EdgeOrigin::Explicit,
            certainty: Certainty::Verified,
            provenance: Provenance {
                principal_ref: "test".to_string(),
                actor_ref: None,
                session_ref: None,
                operation_id: None,
                source_ref: None,
            },
            created_at: "2026-01-01T00:00:00Z".to_string(),
            updated_at: "2026-01-01T00:00:00Z".to_string(),
            resolution: None,
        }
    }

    fn snapshot<'a>(items: &'a [WorkItem], edges: &'a [Edge]) -> Snapshot<'a> {
        Snapshot {
            items,
            edges,
            relations_complete: true,
            manual_claim: ManualClaimAuthorization::default(),
        }
    }

    #[test]
    fn pmo_dsp_04_ambiguous_work_reference_rejects_before_effect() {
        struct Case {
            name: &'static str,
            verb: Verb,
            locator: Locator,
            items: Vec<WorkItem>,
            edges: Vec<Edge>,
            expected_action: RouteAction,
            expected_reason: RouteReason,
            expected_target: Option<WorkRef>,
            expected_blockers: Vec<String>,
        }

        let issue = ResourceKind::Issue;
        let pr = ResourceKind::PullRequest;
        let mut manual_only = item("acme/code", issue, "7", Some(70), "70");
        manual_only.manual_only = true;
        let cases = vec![
            Case {
                name: "same numeric id across repositories is ambiguous",
                verb: Verb::Start,
                locator: Locator::Number("7".to_string()),
                items: vec![
                    item("acme/code", issue, "7", Some(70), "70"),
                    item("acme/fork", issue, "7", Some(71), "71"),
                ],
                edges: vec![],
                expected_action: RouteAction::Blocked,
                expected_reason: RouteReason::AmbiguousTarget,
                expected_target: None,
                expected_blockers: vec![],
            },
            Case {
                name: "issue locator does not resolve to a pull request",
                verb: Verb::Start,
                locator: Locator::External(external("acme/code", issue, "7")),
                items: vec![item("acme/code", pr, "7", Some(70), "70")],
                edges: vec![],
                expected_action: RouteAction::Blocked,
                expected_reason: RouteReason::ResourceKindMismatch,
                expected_target: None,
                expected_blockers: vec![],
            },
            Case {
                name: "an issue without a queue task is not launchable",
                verb: Verb::Start,
                locator: Locator::External(external("acme/code", issue, "7")),
                items: vec![item("acme/code", issue, "7", None, "70")],
                edges: vec![],
                expected_action: RouteAction::Blocked,
                expected_reason: RouteReason::NoTask,
                expected_target: Some(WorkRef::new("local", "70").unwrap()),
                expected_blockers: vec![],
            },
            Case {
                name: "duplicate queue tasks are not selected by order",
                verb: Verb::Start,
                locator: Locator::External(external("acme/code", issue, "7")),
                items: vec![
                    item("acme/code", issue, "7", Some(70), "70"),
                    item("acme/code", issue, "7", Some(71), "71"),
                ],
                edges: vec![],
                expected_action: RouteAction::Blocked,
                expected_reason: RouteReason::DuplicateTasks,
                expected_target: None,
                expected_blockers: vec![],
            },
            Case {
                name: "an active hard dependency blocks direct start",
                verb: Verb::DoNow,
                locator: Locator::External(external("acme/code", issue, "7")),
                items: vec![item("acme/code", issue, "7", Some(70), "70")],
                edges: vec![edge("8", "80", "70", Hardness::Hard)],
                expected_action: RouteAction::Blocked,
                expected_reason: RouteReason::HardDependency,
                expected_target: Some(WorkRef::new("local", "70").unwrap()),
                expected_blockers: vec!["8".to_string()],
            },
            Case {
                name: "an advisory dependency does not block direct start",
                verb: Verb::Start,
                locator: Locator::External(external("acme/code", issue, "7")),
                items: vec![item("acme/code", issue, "7", Some(70), "70")],
                edges: vec![edge("9", "90", "70", Hardness::Soft)],
                expected_action: RouteAction::DirectStart,
                expected_reason: RouteReason::DirectStartRequested,
                expected_target: Some(WorkRef::new("local", "70").unwrap()),
                expected_blockers: vec![],
            },
            Case {
                name: "do-now does not clear manual-only",
                verb: Verb::DoNow,
                locator: Locator::External(external("acme/code", issue, "7")),
                items: vec![manual_only],
                edges: vec![],
                expected_action: RouteAction::Blocked,
                expected_reason: RouteReason::ManualOnly,
                expected_target: Some(WorkRef::new("local", "70").unwrap()),
                expected_blockers: vec![],
            },
            Case {
                name: "do-now starts eligible work without changing priority",
                verb: Verb::DoNow,
                locator: Locator::External(external("acme/code", issue, "7")),
                items: vec![item("acme/code", issue, "7", Some(70), "70")],
                edges: vec![],
                expected_action: RouteAction::DirectStart,
                expected_reason: RouteReason::DoNowRequested,
                expected_target: Some(WorkRef::new("local", "70").unwrap()),
                expected_blockers: vec![],
            },
        ];

        for case in cases {
            let before = case.items.clone();
            let decision = plan_route(case.verb, &case.locator, snapshot(&case.items, &case.edges));
            assert_eq!(decision.action, case.expected_action, "{}", case.name);
            assert_eq!(decision.reason, case.expected_reason, "{}", case.name);
            assert_eq!(decision.target, case.expected_target, "{}", case.name);
            assert_eq!(decision.blocker_ids, case.expected_blockers, "{}", case.name);
            assert_eq!(decision.priority_write, None, "{}", case.name);
            assert_eq!(case.items, before, "planner mutated input for {}", case.name);
        }
    }
}
