//! Canonical work resolution and effect-free routing decisions — DSP-04
//! (developing-today/code#9446; design parent #9203, program #9196).
//!
//! This planner consumes already-read queue, relation and session facts.
//! It performs no I/O and returns a decision only; adapters remain
//! responsible for authorization, leases, effects and read-back. Call it
//! only after principal and operation authorization, so candidate
//! explanations are never returned to an unauthorized source.

use crate::work::contracts::WorkRef;
use crate::work::relations::{Edge, ExternalRef, LOCAL_AUTHORITY_ID, blockers};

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
    /// Existing task-bound session selected for delivery, if any.
    pub session_ref: Option<String>,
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
pub fn plan_route(verb: Verb, locator: &Locator, snapshot: Snapshot<'_>) -> RouteDecision {
    let mut candidates = snapshot
        .items
        .iter()
        .filter(|item| locator_matches(locator, &item.external))
        .collect::<Vec<_>>();
    candidates.sort_by_key(|item| candidate_ref(item));

    if candidates.is_empty() {
        let mut kind_mismatches = match locator {
            Locator::External(requested) => snapshot
                .items
                .iter()
                .filter(|item| {
                    item.external.provider == requested.provider
                        && item.external.repository == requested.repository
                        && item.external.number == requested.number
                        && item.external.resource_kind != requested.resource_kind
                })
                .collect::<Vec<_>>(),
            Locator::Number(_) => Vec::new(),
        };
        kind_mismatches.sort_by_key(|item| candidate_ref(item));
        if !kind_mismatches.is_empty() {
            return refused(
                RouteReason::ResourceKindMismatch,
                kind_mismatches
                    .iter()
                    .map(|item| candidate_ref(item))
                    .collect(),
            );
        }
        return refused(RouteReason::NotFound, Vec::new());
    }

    if candidates.len() > 1 {
        let reason = match locator {
            Locator::Number(_) => RouteReason::AmbiguousTarget,
            Locator::External(_) => RouteReason::DuplicateTasks,
        };
        return refused(
            reason,
            candidates.iter().map(|item| candidate_ref(item)).collect(),
        );
    }

    let item = candidates.remove(0);
    let target = Some(item.work.clone());
    let candidate_refs = vec![candidate_ref(item)];
    let Some(task_id) = item.task_id else {
        return refused_for(
            RouteReason::NoTask,
            target,
            None,
            candidate_refs,
            Vec::new(),
        );
    };

    match verb {
        Verb::Status | Verb::AgentStatus => {
            return selected(
                target,
                task_id,
                RouteAction::Inspect,
                RouteReason::StatusRequested,
                candidate_refs,
                Vec::new(),
            );
        }
        Verb::Triage => {
            return selected(
                target,
                task_id,
                RouteAction::Triage,
                RouteReason::TriageRequested,
                candidate_refs,
                Vec::new(),
            );
        }
        Verb::Start | Verb::Resume | Verb::Retry | Verb::DoNow => {}
        Verb::Park | Verb::Unblock | Verb::Priority | Verb::Merge => {
            return refused_for(
                RouteReason::OperationOwnedElsewhere,
                target,
                Some(task_id),
                candidate_refs,
                Vec::new(),
            );
        }
    }

    let target_key = if item.work.authority_id == LOCAL_AUTHORITY_ID {
        format!("task:{}", item.work.work_id)
    } else {
        format!("work:{}/{}", item.work.authority_id, item.work.work_id)
    };
    let blocker_view = blockers(&target_key, snapshot.edges, snapshot.relations_complete);
    if !snapshot.relations_complete {
        return refused_for(
            RouteReason::RelationsIncomplete,
            target,
            Some(task_id),
            candidate_refs,
            Vec::new(),
        );
    }
    if !blocker_view.holders.is_empty() {
        let mut blocker_ids = blocker_view
            .holders
            .into_iter()
            .map(|holder| holder.edge_id)
            .collect::<Vec<_>>();
        blocker_ids.sort_by_key(|id| (id.len(), id.clone()));
        return refused_for(
            RouteReason::HardDependency,
            target,
            Some(task_id),
            candidate_refs,
            blocker_ids,
        );
    }

    if item.manual_only && !snapshot.manual_claim.allowed {
        return refused_for(
            RouteReason::ManualOnly,
            target,
            Some(task_id),
            candidate_refs,
            Vec::new(),
        );
    }

    if let Some(session) = &item.bound_session {
        if session.active {
            if session.supports_send {
                return RouteDecision {
                    target,
                    task_id: Some(task_id),
                    session_ref: Some(session.reference.clone()),
                    action: RouteAction::ActiveSession,
                    reason: RouteReason::BoundSessionAvailable,
                    candidate_refs,
                    blocker_ids: Vec::new(),
                    priority_write: None,
                };
            }
            return refused_for(
                RouteReason::BoundSessionUnsupported,
                target,
                Some(task_id),
                candidate_refs,
                Vec::new(),
            );
        }
    }

    let reason = if verb == Verb::DoNow {
        RouteReason::DoNowRequested
    } else {
        RouteReason::DirectStartRequested
    };
    selected(
        target,
        task_id,
        RouteAction::DirectStart,
        reason,
        candidate_refs,
        Vec::new(),
    )
}

fn locator_matches(locator: &Locator, candidate: &ExternalRef) -> bool {
    match locator {
        Locator::External(requested) => {
            candidate.provider == requested.provider
                && candidate.repository == requested.repository
                && candidate.resource_kind == requested.resource_kind
                && candidate.number == requested.number
        }
        Locator::Number(number) => candidate.number == *number,
    }
}

fn candidate_ref(item: &WorkItem) -> String {
    let task = item
        .task_id
        .map(|id| format!(" task:{id}"))
        .unwrap_or_else(|| " task:none".to_string());
    format!(
        "{} -> {}{task}",
        item.external.key(),
        item.work.qualified_uri()
    )
}

fn refused(reason: RouteReason, candidate_refs: Vec<String>) -> RouteDecision {
    refused_for(reason, None, None, candidate_refs, Vec::new())
}

fn refused_for(
    reason: RouteReason,
    target: Option<WorkRef>,
    task_id: Option<i64>,
    candidate_refs: Vec<String>,
    blocker_ids: Vec<String>,
) -> RouteDecision {
    RouteDecision {
        target,
        task_id,
        session_ref: None,
        action: RouteAction::Blocked,
        reason,
        candidate_refs,
        blocker_ids,
        priority_write: None,
    }
}

fn selected(
    target: Option<WorkRef>,
    task_id: i64,
    action: RouteAction,
    reason: RouteReason,
    candidate_refs: Vec<String>,
    blocker_ids: Vec<String>,
) -> RouteDecision {
    RouteDecision {
        target,
        task_id: Some(task_id),
        session_ref: None,
        action,
        reason,
        candidate_refs,
        blocker_ids,
        priority_write: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work::relations::{
        Certainty, EdgeEnd, EdgeOrigin, EdgeStatus, Hardness, Provenance, Provider, Relation,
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

    fn hierarchy_edge(id: &str, source_id: &str, target_id: &str) -> Edge {
        let mut edge = edge(id, source_id, target_id, Hardness::Soft);
        edge.relation = Relation::Hierarchy;
        edge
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
    fn pmo_dsp_04_status_triage_and_bound_session_routes_are_explicit() {
        let locator = Locator::External(external("acme/code", ResourceKind::Issue, "7"));
        let items = [item("acme/code", ResourceKind::Issue, "7", Some(70), "70")];
        let hard_edge = [edge("8", "80", "70", Hardness::Hard)];

        let status = plan_route(Verb::Status, &locator, snapshot(&items, &hard_edge));
        assert_eq!(status.action, RouteAction::Inspect);
        assert_eq!(status.reason, RouteReason::StatusRequested);
        assert_eq!(status.blocker_ids, Vec::<String>::new());

        let triage = plan_route(Verb::Triage, &locator, snapshot(&items, &hard_edge));
        assert_eq!(triage.action, RouteAction::Triage);
        assert_eq!(triage.reason, RouteReason::TriageRequested);
        assert_eq!(triage.blocker_ids, Vec::<String>::new());

        let mut bound_items = items.clone();
        bound_items[0].bound_session = Some(BoundSession {
            reference: "session:bound-70".to_string(),
            active: true,
            supports_send: true,
        });
        let active = plan_route(Verb::Start, &locator, snapshot(&bound_items, &[]));
        assert_eq!(active.action, RouteAction::ActiveSession);
        assert_eq!(active.reason, RouteReason::BoundSessionAvailable);
        assert_eq!(active.session_ref.as_deref(), Some("session:bound-70"));
        assert_eq!(active.priority_write, None);

        bound_items[0].bound_session.as_mut().unwrap().supports_send = false;
        let unsupported = plan_route(Verb::Start, &locator, snapshot(&bound_items, &[]));
        assert_eq!(unsupported.action, RouteAction::Blocked);
        assert_eq!(unsupported.reason, RouteReason::BoundSessionUnsupported);
        assert_eq!(unsupported.session_ref, None);
    }

    #[test]
    fn pmo_dsp_04_incomplete_and_manual_claim_gates_fail_closed() {
        let locator = Locator::External(external("acme/code", ResourceKind::Issue, "7"));
        let mut item = item("acme/code", ResourceKind::Issue, "7", Some(70), "70");
        item.manual_only = true;
        let items = [item];

        let mut incomplete = snapshot(&items, &[]);
        incomplete.relations_complete = false;
        let unknown = plan_route(Verb::DoNow, &locator, incomplete);
        assert_eq!(unknown.action, RouteAction::Blocked);
        assert_eq!(unknown.reason, RouteReason::RelationsIncomplete);

        let authorized = plan_route(
            Verb::DoNow,
            &locator,
            Snapshot {
                items: &items,
                edges: &[],
                relations_complete: true,
                manual_claim: ManualClaimAuthorization { allowed: true },
            },
        );
        assert_eq!(authorized.action, RouteAction::DirectStart);
        assert_eq!(authorized.reason, RouteReason::DoNowRequested);
        assert_eq!(authorized.priority_write, None);
        assert!(items[0].manual_only, "manual-claim must not clear the gate");
    }

    /// Oracle: the DSP-04 decision table maps each source/task/relation
    /// fixture to its expected canonical target, route action and reason.
    /// Rejections are effect-free, candidate explanations are ordered,
    /// and `do-now` leaves the input priority untouched.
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
            expected_candidate_count: usize,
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
                    item("acme/fork", issue, "7", Some(71), "71"),
                    item("acme/code", issue, "7", Some(70), "70"),
                ],
                edges: vec![],
                expected_action: RouteAction::Blocked,
                expected_reason: RouteReason::AmbiguousTarget,
                expected_target: None,
                expected_blockers: vec![],
                expected_candidate_count: 2,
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
                expected_candidate_count: 1,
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
                expected_candidate_count: 1,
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
                expected_candidate_count: 2,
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
                expected_candidate_count: 1,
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
                expected_candidate_count: 1,
            },
            Case {
                name: "hierarchy does not become a dependency blocker",
                verb: Verb::Start,
                locator: Locator::External(external("acme/code", issue, "7")),
                items: vec![item("acme/code", issue, "7", Some(70), "70")],
                edges: vec![hierarchy_edge("10", "100", "70")],
                expected_action: RouteAction::DirectStart,
                expected_reason: RouteReason::DirectStartRequested,
                expected_target: Some(WorkRef::new("local", "70").unwrap()),
                expected_blockers: vec![],
                expected_candidate_count: 1,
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
                expected_candidate_count: 1,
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
                expected_candidate_count: 1,
            },
        ];

        for case in cases {
            let before = case.items.clone();
            let decision = plan_route(case.verb, &case.locator, snapshot(&case.items, &case.edges));
            assert_eq!(decision.action, case.expected_action, "{}", case.name);
            assert_eq!(decision.reason, case.expected_reason, "{}", case.name);
            assert_eq!(decision.target, case.expected_target, "{}", case.name);
            assert_eq!(
                decision.blocker_ids, case.expected_blockers,
                "{}",
                case.name
            );
            assert_eq!(
                decision.candidate_refs.len(),
                case.expected_candidate_count,
                "{}",
                case.name
            );
            assert!(
                decision
                    .candidate_refs
                    .windows(2)
                    .all(|pair| pair[0] <= pair[1]),
                "candidate explanations must be ordered for {}",
                case.name
            );
            assert_eq!(decision.priority_write, None, "{}", case.name);
            assert_eq!(
                case.items, before,
                "planner mutated input for {}",
                case.name
            );
        }
    }
}
