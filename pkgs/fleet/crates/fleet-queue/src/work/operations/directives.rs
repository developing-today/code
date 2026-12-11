//! Directives, owner authority and reauthorization — DSP-08
//! (developing-today/code#9448; design parent #9203, program #9196;
//! record `doc/2026-11-25T21-52-00Z_design_dsp08_directives_owner_authority/`).
//!
//! This is the offline slice the record allows now: the versioned
//! policy table, the `do-now` directive's life, the parked and
//! manual-only start rules, the live-owner rules, reauthorization at
//! every checkpoint, the merge recheck and the receipt each decision
//! leaves. It is a pure model like its `operations` siblings: it reads
//! facts the adapter already holds and returns decisions. It wires no
//! floor into the projector or PM Stack, takes no lease, sends nothing
//! and stores nothing outside the values it returns.
//!
//! Two rules carry the whole design (§2):
//!
//! 1. The DSP-01 Fleet grant is necessary for every action from every
//!    source; no role, permission or holder status replaces it.
//! 2. A source floor is an extra condition, never a grant.
//!
//! No row, `owner` included, turns a hard-ineligible task eligible,
//! and `do-now` changes only its own directive (§4, §5).

use std::collections::BTreeMap;

use crate::work::contracts::WorkRef;

use super::{AuthorizationError, AuthorizationPolicy, Principal, ResourceRef, Verb};

/// The policy table version this module ships. Changing a floor is a
/// policy change with its own version, not a code edit to `decide`.
pub const POLICY_VERSION: &str = "dsp-08/v1";

/// Where a request came from. Each source adds only the floor its own
/// identity system already has (§2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// A PM Stack action, checked against the identity registry role.
    PmStack,
    /// A GitHub comment, checked against the author's repository
    /// permission.
    GitHub,
    /// A CLI or service call: the grant alone decides.
    Service,
}

impl Source {
    /// Every source, in table order.
    pub const ALL: [Source; 3] = [Source::PmStack, Source::GitHub, Source::Service];

    /// Stable token used in receipts.
    pub fn token(self) -> &'static str {
        match self {
            Source::PmStack => "pm-stack",
            Source::GitHub => "github",
            Source::Service => "service",
        }
    }
}

/// PM Stack identity registry roles that exist on main (#9604),
/// ordered from least to most authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RegistryRole {
    ReadOnly,
    Agent,
    Orchestrator,
    Owner,
}

/// GitHub repository permission of a comment author, ordered from
/// least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GitHubPermission {
    None,
    Read,
    Triage,
    Write,
    Maintain,
    Admin,
}

/// Severity class of an action (§3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// Changes nothing.
    Read,
    /// Asks for triage.
    Advisory,
    /// Reserves, starts, parks or releases.
    Work,
    /// Changes stored priority.
    Value,
    /// Cannot be undone.
    Irreversible,
}

/// One row key of the policy table: a DSP-01 verb, or one of the two
/// owner operations that ride with `start` (#9178).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// A `/fleet` verb.
    Verb(Verb),
    /// #9178 manual-claim override, used with `start`.
    ManualClaimOverride,
    /// #9178 explicit takeover of a live holder.
    Takeover,
}

impl Action {
    /// Every action the table must cover.
    pub const ALL: [Action; 13] = [
        Action::Verb(Verb::Status),
        Action::Verb(Verb::AgentStatus),
        Action::Verb(Verb::Triage),
        Action::Verb(Verb::Start),
        Action::Verb(Verb::Resume),
        Action::Verb(Verb::Retry),
        Action::Verb(Verb::DoNow),
        Action::Verb(Verb::Park),
        Action::Verb(Verb::Unblock),
        Action::Verb(Verb::Priority),
        Action::Verb(Verb::Merge),
        Action::ManualClaimOverride,
        Action::Takeover,
    ];

    /// The DSP-01 verb whose grant this action needs. The owner
    /// operations ride with `start`, so they need a `start` grant.
    pub fn granted_verb(self) -> Verb {
        match self {
            Action::Verb(verb) => verb,
            Action::ManualClaimOverride | Action::Takeover => Verb::Start,
        }
    }

    /// Whether this action starts work on the task.
    fn starts_work(self) -> bool {
        matches!(
            self,
            Action::Verb(Verb::Start | Verb::Resume | Verb::Retry | Verb::DoNow)
                | Action::ManualClaimOverride
                | Action::Takeover
        )
    }
}

/// The floor a source adds on top of the grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Floor {
    /// No floor: the grant alone decides (service source).
    None,
    /// A PM Stack registry role at least this high.
    Registry(RegistryRole),
    /// A GitHub repository permission at least this high.
    GitHub(GitHubPermission),
}

/// When a row needs an explicit confirmation before it may act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirmation {
    /// Never.
    Never,
    /// Always.
    Always,
    /// Only when the target is parked or manual-only (§5).
    WhenParkedOrManualOnly,
    /// Decided by PRI-01 (#9200), not here.
    PerPriorityPolicy,
}

/// One row of the §3 table for one action and one source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PolicyRow {
    /// The action this row decides.
    pub action: Action,
    /// The source this row decides for.
    pub source: Source,
    /// Severity class.
    pub severity: Severity,
    /// Floor the source adds.
    pub floor: Floor,
    /// Confirmation rule.
    pub confirmation: Confirmation,
    /// `park` only: the live holder itself may park without the floor.
    pub holder_exempt: bool,
}

/// The versioned policy table. It is data: the owner may change any
/// floor by publishing a new version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyTable {
    /// Version written into every receipt.
    pub version: String,
    /// One row per action and source.
    pub rows: Vec<PolicyRow>,
}

impl PolicyTable {
    /// The record's proposed defaults over existing role names (§3).
    pub fn proposed_default() -> Self {
        let mut rows = Vec::with_capacity(Action::ALL.len() * Source::ALL.len());
        for action in Action::ALL {
            let (severity, role, permission, confirmation) = proposed_row(action);
            for source in Source::ALL {
                let floor = match source {
                    Source::PmStack => Floor::Registry(role),
                    Source::GitHub => Floor::GitHub(permission),
                    Source::Service => Floor::None,
                };
                rows.push(PolicyRow {
                    action,
                    source,
                    severity,
                    floor,
                    confirmation,
                    holder_exempt: action == Action::Verb(Verb::Park),
                });
            }
        }
        PolicyTable {
            version: POLICY_VERSION.to_string(),
            rows,
        }
    }

    /// The row for one action and source, if the table has one.
    pub fn row(&self, action: Action, source: Source) -> Option<&PolicyRow> {
        self.rows
            .iter()
            .find(|row| row.action == action && row.source == source)
    }
}

fn proposed_row(action: Action) -> (Severity, RegistryRole, GitHubPermission, Confirmation) {
    use Confirmation as C;
    use GitHubPermission as G;
    use RegistryRole as R;
    match action {
        Action::Verb(Verb::Status | Verb::AgentStatus) => {
            (Severity::Read, R::ReadOnly, G::Read, C::Never)
        }
        Action::Verb(Verb::Triage) => (Severity::Advisory, R::Agent, G::Triage, C::Never),
        Action::Verb(Verb::Start) => (
            Severity::Work,
            R::Orchestrator,
            G::Write,
            C::WhenParkedOrManualOnly,
        ),
        Action::Verb(Verb::Resume) => (Severity::Work, R::Orchestrator, G::Write, C::Always),
        Action::Verb(Verb::Retry | Verb::DoNow | Verb::Park | Verb::Unblock) => {
            (Severity::Work, R::Orchestrator, G::Write, C::Never)
        }
        Action::Verb(Verb::Priority) => (
            Severity::Value,
            R::Orchestrator,
            G::Maintain,
            C::PerPriorityPolicy,
        ),
        Action::Verb(Verb::Merge) => (Severity::Irreversible, R::Owner, G::Maintain, C::Always),
        Action::ManualClaimOverride | Action::Takeover => {
            (Severity::Work, R::Owner, G::Admin, C::Always)
        }
    }
}

/// Who is asking, as the adapter read it at this checkpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    /// The DSP-01 principal.
    pub principal: Principal,
    /// Where the request came from.
    pub source: Source,
    /// Registry role, when the source is PM Stack.
    pub registry_role: Option<RegistryRole>,
    /// Repository permission, when the source is GitHub.
    pub github_permission: Option<GitHubPermission>,
}

impl Actor {
    /// Whether this identity may only run read actions (§2): registry
    /// `read-only`, or GitHub `read` or none.
    fn read_only(&self) -> bool {
        match self.source {
            Source::PmStack => self
                .registry_role
                .is_none_or(|role| role == RegistryRole::ReadOnly),
            Source::GitHub => self
                .github_permission
                .is_none_or(|permission| permission <= GitHubPermission::Read),
            Source::Service => false,
        }
    }

    /// The floor this actor shows, for the receipt.
    fn observed(&self) -> Observed {
        match self.source {
            Source::PmStack => Observed::Registry(self.registry_role),
            Source::GitHub => Observed::GitHub(self.github_permission),
            Source::Service => Observed::None,
        }
    }

    fn meets(&self, floor: Floor) -> bool {
        match floor {
            Floor::None => true,
            Floor::Registry(required) => self.registry_role.is_some_and(|role| role >= required),
            Floor::GitHub(required) => self
                .github_permission
                .is_some_and(|permission| permission >= required),
        }
    }
}

/// The floor value an actor showed, as written into the receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Observed {
    /// Service source: no floor read.
    None,
    /// Registry role read for a PM Stack actor.
    Registry(Option<RegistryRole>),
    /// Repository permission read for a GitHub author.
    GitHub(Option<GitHubPermission>),
}

/// The read-only facts about the target task. Nothing in this module
/// returns a changed copy of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskFacts {
    /// Canonical work identity.
    pub work: WorkRef,
    /// An active hard dependency blocks the task.
    pub hard_blocked: bool,
    /// Queue eligibility gate.
    pub manual_only: bool,
    /// The task is parked (#9179).
    pub parked: bool,
    /// Numeric priority.
    pub priority: Option<i64>,
    /// Priority label.
    pub priority_label: Option<String>,
    /// Live lease holder (worker or lane), if any.
    pub live_holder: Option<String>,
    /// Live bound session that accepts instructions, if any.
    pub live_session: Option<String>,
}

impl TaskFacts {
    /// Whether ordinary selection may hand this task out: no hard
    /// blocker, not manual-only, not parked and no live holder.
    pub fn hard_eligible(&self) -> bool {
        !self.hard_blocked && !self.manual_only && !self.parked && self.live_holder.is_none()
    }
}

/// Where in an operation's life authority is checked (§7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checkpoint {
    /// Before any candidate or receipt is disclosed.
    Intake,
    /// When DSP-06 takes the reservation.
    Reservation,
    /// Before an external effect.
    Effect(EffectPoint),
    /// When a confirmation arrives.
    Confirmation,
}

/// The external effects a later stage takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectPoint {
    SessionCreate,
    PromptSend,
    MergeCall,
}

/// Why a decision denied the action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    /// The DSP-01 grant check refused.
    Grant(AuthorizationError),
    /// The grant passed but the source floor was not met.
    FloorNotMet,
    /// The table has no row for this action and source.
    NoRow,
    /// Authority held at an earlier checkpoint and no longer does.
    AuthorizationRevoked,
}

/// The four results a decision can have (§3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionResult {
    Allowed,
    Denied(DenyReason),
    ConfirmationRequired,
    Triage,
}

/// The `policy_decision` receipt entry (§9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyDecision {
    pub result: DecisionResult,
    pub action: Action,
    pub source: Source,
    pub policy_version: String,
    /// The DSP-01 grant outcome.
    pub grant: Result<(), AuthorizationError>,
    /// Floor the row required, if the table had a row.
    pub floor_required: Option<Floor>,
    /// Floor the actor showed.
    pub floor_observed: Observed,
    pub checkpoint: Checkpoint,
    pub decided_at: String,
}

/// Inputs to one decision.
#[derive(Debug, Clone, Copy)]
pub struct DecisionInput<'a> {
    pub table: &'a PolicyTable,
    pub grants: &'a AuthorizationPolicy,
    pub actor: &'a Actor,
    pub action: Action,
    pub resource: &'a ResourceRef,
    pub task: &'a TaskFacts,
    pub checkpoint: Checkpoint,
    pub decided_at: &'a str,
    /// The request is real but cannot be acted on automatically, for
    /// example low-confidence plain language.
    pub needs_triage: bool,
}

/// Decide one action at one checkpoint. Grant first, then floor, then
/// confirmation. A confirmation checkpoint that passes is `Allowed`.
pub fn decide(input: DecisionInput<'_>) -> PolicyDecision {
    let DecisionInput {
        table,
        grants,
        actor,
        action,
        resource,
        task,
        checkpoint,
        decided_at,
        needs_triage,
    } = input;
    let grant = grants.authorize(&actor.principal, action.granted_verb(), resource);
    let row = table.row(action, actor.source);
    let result = match (grant, row) {
        (Err(refusal), _) => DecisionResult::Denied(DenyReason::Grant(refusal)),
        (Ok(()), None) => DecisionResult::Denied(DenyReason::NoRow),
        (Ok(()), Some(row)) => {
            let holder_park = row.holder_exempt
                && task
                    .live_holder
                    .as_deref()
                    .is_some_and(|holder| holder == actor.principal.login);
            let read_blocked = row.severity != Severity::Read && actor.read_only();
            if read_blocked || !(holder_park || actor.meets(row.floor)) {
                DecisionResult::Denied(DenyReason::FloorNotMet)
            } else if needs_triage {
                DecisionResult::Triage
            } else if checkpoint != Checkpoint::Confirmation && needs_confirmation(row, task) {
                DecisionResult::ConfirmationRequired
            } else {
                DecisionResult::Allowed
            }
        }
    };
    PolicyDecision {
        result,
        action,
        source: actor.source,
        policy_version: table.version.clone(),
        grant,
        floor_required: row.map(|row| row.floor),
        floor_observed: actor.observed(),
        checkpoint,
        decided_at: decided_at.to_string(),
    }
}

fn needs_confirmation(row: &PolicyRow, task: &TaskFacts) -> bool {
    match row.confirmation {
        Confirmation::Never | Confirmation::PerPriorityPolicy => false,
        Confirmation::Always => true,
        Confirmation::WhenParkedOrManualOnly => task.parked || task.manual_only,
    }
}

/// The route an authorized action takes against the task (§5, §6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Read only.
    Inspect,
    /// Advisory triage.
    Triage,
    /// Deliver to the live bound session; never a second session.
    SendToSession(String),
    /// Request the validated direct-start path.
    DirectStart,
    /// #9179 explicit resume of parked work.
    Resume,
    /// #9178 manual-claim start; `manual_only` stays set.
    ManualClaimStart,
    /// #9178 explicit takeover of the named holder.
    Takeover(String),
    /// The live holder is named; nothing is stolen.
    Conflict(String),
    /// Handled by its own owner (park, unblock, priority, merge).
    OwnedElsewhere,
    /// No effect; the reason is answered to the requester.
    BlockedAnswer(BlockReason),
}

/// Why a start was answered rather than taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    /// An active hard dependency; no role overrides it.
    HardDependency,
    /// The task is manual-only and this is not the owner override.
    ManualOnly,
    /// The task is parked; only an explicit resume starts it.
    Parked,
    /// Resume was asked for work that is not parked.
    NotParked,
}

/// Route an action that `decide` already allowed. Hard blockers come
/// first and hold for every action and every role.
pub fn route(action: Action, task: &TaskFacts) -> Route {
    match action {
        Action::Verb(Verb::Status | Verb::AgentStatus) => return Route::Inspect,
        Action::Verb(Verb::Triage) => return Route::Triage,
        Action::Verb(Verb::Park | Verb::Unblock | Verb::Priority | Verb::Merge) => {
            return Route::OwnedElsewhere;
        }
        _ => {}
    }
    debug_assert!(action.starts_work());
    if task.hard_blocked {
        return Route::BlockedAnswer(BlockReason::HardDependency);
    }
    if action == Action::Takeover
        && let Some(holder) = &task.live_holder
    {
        return Route::Takeover(holder.clone());
    }
    if let Some(session) = &task.live_session {
        return Route::SendToSession(session.clone());
    }
    if let Some(holder) = &task.live_holder {
        return Route::Conflict(holder.clone());
    }
    if task.parked {
        return if action == Action::Verb(Verb::Resume) {
            Route::Resume
        } else {
            Route::BlockedAnswer(BlockReason::Parked)
        };
    }
    if action == Action::Verb(Verb::Resume) {
        return Route::BlockedAnswer(BlockReason::NotParked);
    }
    if task.manual_only {
        return if action == Action::ManualClaimOverride {
            Route::ManualClaimStart
        } else {
            Route::BlockedAnswer(BlockReason::ManualOnly)
        };
    }
    Route::DirectStart
}

/// The life of a `do-now` directive (§4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectiveState {
    Requested,
    Reserved,
    Consumed,
    Expired,
    Rejected,
}

impl DirectiveState {
    /// Whether the directive still holds its work.
    pub fn is_live(self) -> bool {
        matches!(self, DirectiveState::Requested | DirectiveState::Reserved)
    }
}

/// A one-shot `do-now` directive. It is stored with the operation,
/// never on the task's priority fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directive {
    pub work: WorkRef,
    /// The accepted operation that created it.
    pub operation_id: String,
    pub requested_by: String,
    pub state: DirectiveState,
    pub requested_at: u64,
    /// `None` when the policy sets no lifetime: the directive must
    /// reserve at once or it is rejected.
    pub expires_at: Option<u64>,
    /// Gate or reason recorded on rejection or expiry.
    pub reason: Option<String>,
}

/// The result of asking for a directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectiveOutcome {
    pub directive: Directive,
    /// True when an existing live directive (or the same operation's
    /// directive) was returned and nothing changed.
    pub duplicate: bool,
}

/// Why a directive transition was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectiveError {
    /// No directive holds that work.
    NotFound,
    /// The directive is not in the state the transition needs.
    WrongState(DirectiveState),
}

/// Directives by work, one live per work. Pure: callers persist it
/// inside the operation record REL-03/REL-04 own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DirectiveBook {
    by_work: BTreeMap<String, Vec<Directive>>,
}

impl DirectiveBook {
    /// Ask for a `do-now`. `gate` is the routing gate read now: an
    /// `Err` names the gate and rejects the directive. A second
    /// request while one is live, or a redelivery of the same
    /// operation, returns the existing directive unchanged.
    pub fn request(
        &mut self,
        task: &TaskFacts,
        operation_id: &str,
        requested_by: &str,
        lifetime: Option<u64>,
        now: u64,
        gate: Result<(), &str>,
    ) -> DirectiveOutcome {
        let list = self.by_work.entry(task.work.qualified_uri()).or_default();
        if let Some(existing) = list
            .iter()
            .find(|d| d.state.is_live() || d.operation_id == operation_id)
        {
            return DirectiveOutcome {
                directive: existing.clone(),
                duplicate: true,
            };
        }
        let (state, reason) = match gate {
            Ok(()) => (DirectiveState::Requested, None),
            Err(gate) => (DirectiveState::Rejected, Some(gate.to_string())),
        };
        let directive = Directive {
            work: task.work.clone(),
            operation_id: operation_id.to_string(),
            requested_by: requested_by.to_string(),
            state,
            requested_at: now,
            expires_at: lifetime.map(|life| now.saturating_add(life)),
            reason,
        };
        list.push(directive.clone());
        DirectiveOutcome {
            directive,
            duplicate: false,
        }
    }

    /// `requested → reserved` when DSP-06 takes the reservation. A
    /// directive with no lifetime may only reserve at the instant it
    /// was requested.
    pub fn reserve(&mut self, work: &WorkRef, now: u64) -> Result<Directive, DirectiveError> {
        self.expire(now);
        self.transition(work, DirectiveState::Requested, DirectiveState::Reserved)
    }

    /// `reserved → consumed` when the launch reaches `task_bound`.
    pub fn consume(&mut self, work: &WorkRef) -> Result<Directive, DirectiveError> {
        self.transition(work, DirectiveState::Reserved, DirectiveState::Consumed)
    }

    /// `requested → rejected` when a later gate refuses.
    pub fn reject(&mut self, work: &WorkRef, gate: &str) -> Result<Directive, DirectiveError> {
        let directive = self.live_mut(work)?;
        if directive.state != DirectiveState::Requested
            && directive.state != DirectiveState::Reserved
        {
            return Err(DirectiveError::WrongState(directive.state));
        }
        directive.state = DirectiveState::Rejected;
        directive.reason = Some(gate.to_string());
        Ok(directive.clone())
    }

    /// Expire requested directives whose time has passed. One with no
    /// lifetime that did not reserve at once is rejected instead.
    pub fn expire(&mut self, now: u64) {
        for directive in self.by_work.values_mut().flatten() {
            if directive.state != DirectiveState::Requested {
                continue;
            }
            match directive.expires_at {
                Some(at) if now >= at => {
                    directive.state = DirectiveState::Expired;
                    directive.reason = Some("expired_before_reservation".to_string());
                }
                None if now > directive.requested_at => {
                    directive.state = DirectiveState::Rejected;
                    directive.reason = Some("no_directive_lifetime".to_string());
                }
                _ => {}
            }
        }
    }

    /// The live directive for a work, if any.
    pub fn live(&self, work: &WorkRef) -> Option<&Directive> {
        self.by_work
            .get(&work.qualified_uri())?
            .iter()
            .find(|d| d.state.is_live())
    }

    fn live_mut(&mut self, work: &WorkRef) -> Result<&mut Directive, DirectiveError> {
        self.by_work
            .get_mut(&work.qualified_uri())
            .and_then(|list| list.iter_mut().find(|d| d.state.is_live()))
            .ok_or(DirectiveError::NotFound)
    }

    fn transition(
        &mut self,
        work: &WorkRef,
        from: DirectiveState,
        to: DirectiveState,
    ) -> Result<Directive, DirectiveError> {
        let directive = self.live_mut(work)?;
        if directive.state != from {
            return Err(DirectiveError::WrongState(directive.state));
        }
        directive.state = to;
        Ok(directive.clone())
    }
}

/// Authority read at each checkpoint of one operation (§7). Every
/// check appends one receipt entry; once a later check fails the
/// operation is stopped and takes no further effect.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OperationAuthority {
    /// One `policy_decision` per checkpoint, in order.
    pub receipts: Vec<PolicyDecision>,
    /// The checkpoint that stopped the operation, if any.
    pub stopped_at: Option<Checkpoint>,
}

impl OperationAuthority {
    /// Check authority at one checkpoint and return whether the
    /// operation may go on. A denial after an earlier pass, or a
    /// policy version that moved since intake, is recorded as
    /// `authorization_revoked`.
    pub fn check(&mut self, input: DecisionInput<'_>) -> bool {
        if self.stopped_at.is_some() {
            return false;
        }
        let mut decision = decide(input);
        let earlier = self.receipts.first();
        let version_moved =
            earlier.is_some_and(|first| first.policy_version != decision.policy_version);
        if earlier.is_some()
            && (version_moved || matches!(decision.result, DecisionResult::Denied(_)))
        {
            decision.result = DecisionResult::Denied(DenyReason::AuthorizationRevoked);
        }
        let proceed = !matches!(decision.result, DecisionResult::Denied(_));
        if !proceed {
            self.stopped_at = Some(decision.checkpoint);
        }
        self.receipts.push(decision);
        proceed
    }
}

/// What the merge confirmation was shown (§8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePreview {
    pub resource: ResourceRef,
    pub head_sha: String,
}

impl MergePreview {
    /// The digest a confirmation must name.
    pub fn digest(&self) -> String {
        format!(
            "merge:{}#{}@{}",
            self.resource.repo, self.resource.number, self.head_sha
        )
    }
}

/// Pull request facts read at the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullFacts {
    pub head_sha: String,
    pub required_checks_green: bool,
    pub required_reviews_present: bool,
    pub mergeable: bool,
}

/// Why a merge was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeRefusal {
    /// The `merge` row did not allow the principal at this moment.
    Authorization,
    /// The confirmation names another preview.
    DigestMismatch,
    /// The head moved since the preview; the confirmation is void.
    HeadChanged,
    ChecksNotGreen,
    ReviewsMissing,
    NotMergeable,
}

/// The §8 gate, run at confirmation and again just before the merge
/// call. `decision` is this checkpoint's `merge` decision.
pub fn merge_gate(
    preview: &MergePreview,
    confirmed_digest: &str,
    pull: &PullFacts,
    decision: &PolicyDecision,
) -> Result<(), MergeRefusal> {
    if decision.action != Action::Verb(Verb::Merge) || decision.result != DecisionResult::Allowed {
        return Err(MergeRefusal::Authorization);
    }
    if confirmed_digest != preview.digest() {
        return Err(MergeRefusal::DigestMismatch);
    }
    if pull.head_sha != preview.head_sha {
        return Err(MergeRefusal::HeadChanged);
    }
    if !pull.required_checks_green {
        return Err(MergeRefusal::ChecksNotGreen);
    }
    if !pull.required_reviews_present {
        return Err(MergeRefusal::ReviewsMissing);
    }
    if !pull.mergeable {
        return Err(MergeRefusal::NotMergeable);
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
