//! DSP-08 oracles (`pmo_dsp_08_*`), one per row of the record's §10
//! test table. The properties enumerate every task shape exhaustively
//! rather than sampling it.

use super::*;

const LOGIN: &str = "octo";
const AT: &str = "2026-12-09T00:00:00Z";

fn work(id: u64) -> WorkRef {
    WorkRef::new("local", id.to_string()).unwrap()
}

fn resource() -> ResourceRef {
    ResourceRef {
        repo: "acme/code".to_string(),
        number: 7,
    }
}

fn plain_task() -> TaskFacts {
    TaskFacts {
        work: work(70),
        hard_blocked: false,
        manual_only: false,
        parked: false,
        priority: Some(40),
        priority_label: Some("priority/normal".to_string()),
        live_holder: None,
        live_session: None,
    }
}

/// Every combination of the five facts that decide eligibility.
fn all_tasks() -> Vec<TaskFacts> {
    (0u64..32)
        .map(|bits| TaskFacts {
            work: work(100 + bits),
            hard_blocked: bits & 1 != 0,
            manual_only: bits & 2 != 0,
            parked: bits & 4 != 0,
            live_holder: (bits & 8 != 0).then(|| "lane-2".to_string()),
            live_session: (bits & 16 != 0).then(|| "sess-1".to_string()),
            ..plain_task()
        })
        .collect()
}

fn grant_all(login: &str) -> AuthorizationPolicy {
    AuthorizationPolicy {
        grants: vec![super::super::Grant {
            principal: login.to_string(),
            verbs: Action::ALL.iter().map(|a| a.granted_verb()).collect(),
            repos: vec!["*".to_string()],
        }],
    }
}

fn pm(role: Option<RegistryRole>) -> Actor {
    Actor {
        principal: Principal::authenticated(LOGIN),
        source: Source::PmStack,
        registry_role: role,
        github_permission: None,
    }
}

fn gh(permission: Option<GitHubPermission>) -> Actor {
    Actor {
        principal: Principal::authenticated(LOGIN),
        source: Source::GitHub,
        registry_role: None,
        github_permission: permission,
    }
}

fn service() -> Actor {
    Actor {
        principal: Principal::authenticated(LOGIN),
        source: Source::Service,
        registry_role: None,
        github_permission: None,
    }
}

fn all_actors() -> Vec<Actor> {
    let mut actors = vec![service(), pm(None), gh(None)];
    for role in [
        RegistryRole::ReadOnly,
        RegistryRole::Agent,
        RegistryRole::Orchestrator,
        RegistryRole::Owner,
    ] {
        actors.push(pm(Some(role)));
    }
    for permission in [
        GitHubPermission::None,
        GitHubPermission::Read,
        GitHubPermission::Triage,
        GitHubPermission::Write,
        GitHubPermission::Maintain,
        GitHubPermission::Admin,
    ] {
        actors.push(gh(Some(permission)));
    }
    actors
}

fn input<'a>(
    table: &'a PolicyTable,
    grants: &'a AuthorizationPolicy,
    actor: &'a Actor,
    action: Action,
    resource: &'a ResourceRef,
    task: &'a TaskFacts,
    checkpoint: Checkpoint,
) -> DecisionInput<'a> {
    DecisionInput {
        table,
        grants,
        actor,
        action,
        resource,
        task,
        checkpoint,
        decided_at: AT,
        needs_triage: false,
    }
}

fn passes(result: DecisionResult) -> bool {
    matches!(
        result,
        DecisionResult::Allowed | DecisionResult::ConfirmationRequired
    )
}

/// The routing gate a `do-now` directive is requested with.
fn gate_for(route: &Route) -> Result<(), &'static str> {
    match route {
        Route::DirectStart | Route::SendToSession(_) => Ok(()),
        Route::BlockedAnswer(BlockReason::HardDependency) => Err("hard_dependency"),
        Route::BlockedAnswer(BlockReason::ManualOnly) => Err("manual_only"),
        Route::BlockedAnswer(BlockReason::Parked) => Err("parked"),
        Route::Conflict(_) => Err("live_holder"),
        _ => Err("other"),
    }
}

#[test]
fn pmo_dsp_08_do_now_never_bypasses_hard_eligibility() {
    let table = PolicyTable::proposed_default();
    let grants = grant_all(LOGIN);
    let resource = resource();
    let tasks = all_tasks();
    let eligible_before: Vec<bool> = tasks.iter().map(TaskFacts::hard_eligible).collect();
    let mut book = DirectiveBook::default();
    for actor in all_actors() {
        for (index, task) in tasks.iter().enumerate() {
            let snapshot = task.clone();
            let decision = decide(input(
                &table,
                &grants,
                &actor,
                Action::Verb(Verb::DoNow),
                &resource,
                task,
                Checkpoint::Intake,
            ));
            if !passes(decision.result) {
                continue;
            }
            let route = route(Action::Verb(Verb::DoNow), task);
            if !task.hard_eligible() {
                assert_ne!(
                    route,
                    Route::DirectStart,
                    "do-now started ineligible {task:?}"
                );
            }
            if task.hard_blocked {
                assert_eq!(route, Route::BlockedAnswer(BlockReason::HardDependency));
            }
            let op = format!("op-{index}-{:?}", actor.source);
            book.request(task, &op, LOGIN, None, 0, gate_for(&route));
            assert_eq!(*task, snapshot, "do-now changed task facts");
        }
    }
    let eligible_after: Vec<bool> = tasks.iter().map(TaskFacts::hard_eligible).collect();
    assert_eq!(eligible_before, eligible_after);
}

#[test]
fn pmo_dsp_08_do_now_changes_directive_only() {
    let task = plain_task();
    let before = task.clone();
    let mut book = DirectiveBook::default();
    let route = route(Action::Verb(Verb::DoNow), &task);
    assert_eq!(route, Route::DirectStart);
    let outcome = book.request(&task, "op-1", LOGIN, Some(60), 0, gate_for(&route));
    assert!(!outcome.duplicate);
    assert_eq!(outcome.directive.state, DirectiveState::Requested);
    // Priority, label, band, park and manual_only are all fields of
    // the unchanged facts; the directive lives only in the book.
    assert_eq!(task, before);
    assert_eq!(task.priority, Some(40));
    assert_eq!(task.priority_label.as_deref(), Some("priority/normal"));
    assert!(!task.parked && !task.manual_only);
    assert_eq!(book.live(&task.work), Some(&outcome.directive));
}

#[test]
fn pmo_dsp_08_no_role_makes_hard_ineligible_eligible() {
    let table = PolicyTable::proposed_default();
    let grants = grant_all(LOGIN);
    let resource = resource();
    for actor in all_actors() {
        for task in all_tasks() {
            for action in Action::ALL {
                let decision = decide(input(
                    &table,
                    &grants,
                    &actor,
                    action,
                    &resource,
                    &task,
                    Checkpoint::Confirmation,
                ));
                if !passes(decision.result) {
                    continue;
                }
                let routed = route(action, &task);
                if !task.hard_eligible() {
                    assert_ne!(routed, Route::DirectStart, "{action:?} on {task:?}");
                }
                if task.hard_blocked && action.starts_work() {
                    assert_eq!(routed, Route::BlockedAnswer(BlockReason::HardDependency));
                }
            }
        }
    }
}

#[test]
fn pmo_dsp_08_grant_is_necessary_floor_is_not_sufficient() {
    let table = PolicyTable::proposed_default();
    let resource = resource();
    let task = plain_task();
    let start = Action::Verb(Verb::Start);

    let no_grants = AuthorizationPolicy::default();
    for actor in [
        pm(Some(RegistryRole::Owner)),
        gh(Some(GitHubPermission::Admin)),
    ] {
        let decision = decide(input(
            &table,
            &no_grants,
            &actor,
            start,
            &resource,
            &task,
            Checkpoint::Intake,
        ));
        assert_eq!(
            decision.result,
            DecisionResult::Denied(DenyReason::Grant(AuthorizationError::NoGrant))
        );
    }

    let grants = grant_all(LOGIN);
    for actor in [
        pm(Some(RegistryRole::Agent)),
        gh(Some(GitHubPermission::Triage)),
    ] {
        let decision = decide(input(
            &table,
            &grants,
            &actor,
            start,
            &resource,
            &task,
            Checkpoint::Intake,
        ));
        assert_eq!(
            decision.result,
            DecisionResult::Denied(DenyReason::FloorNotMet)
        );
        assert_eq!(decision.grant, Ok(()));
    }

    let actor = pm(Some(RegistryRole::Orchestrator));
    let decision = decide(input(
        &table,
        &grants,
        &actor,
        start,
        &resource,
        &task,
        Checkpoint::Intake,
    ));
    assert_eq!(decision.result, DecisionResult::Allowed);
}

#[test]
fn pmo_dsp_08_read_only_runs_reads_only() {
    let table = PolicyTable::proposed_default();
    let grants = grant_all(LOGIN);
    let resource = resource();
    let mut task = plain_task();
    // Even the live holder's park exemption does not lift read-only.
    task.live_holder = Some(LOGIN.to_string());
    for actor in [
        pm(Some(RegistryRole::ReadOnly)),
        gh(Some(GitHubPermission::Read)),
        gh(Some(GitHubPermission::None)),
    ] {
        for action in Action::ALL {
            let row = table.row(action, actor.source).unwrap();
            let decision = decide(input(
                &table,
                &grants,
                &actor,
                action,
                &resource,
                &task,
                Checkpoint::Intake,
            ));
            if row.severity == Severity::Read
                && actor.github_permission != Some(GitHubPermission::None)
            {
                assert_eq!(decision.result, DecisionResult::Allowed, "{action:?}");
            } else {
                assert_eq!(
                    decision.result,
                    DecisionResult::Denied(DenyReason::FloorNotMet),
                    "{action:?} by {actor:?}"
                );
            }
        }
    }
}

#[test]
fn pmo_dsp_08_revoked_role_denied_at_next_checkpoint() {
    let table = PolicyTable::proposed_default();
    let grants = grant_all(LOGIN);
    let resource = resource();
    let task = plain_task();
    let do_now = Action::Verb(Verb::DoNow);

    let mut authority = OperationAuthority::default();
    let strong = pm(Some(RegistryRole::Orchestrator));
    assert!(authority.check(input(
        &table,
        &grants,
        &strong,
        do_now,
        &resource,
        &task,
        Checkpoint::Intake
    )));
    let lowered = pm(Some(RegistryRole::Agent));
    assert!(!authority.check(input(
        &table,
        &grants,
        &lowered,
        do_now,
        &resource,
        &task,
        Checkpoint::Reservation
    )));
    assert_eq!(authority.stopped_at, Some(Checkpoint::Reservation));
    assert_eq!(
        authority.receipts.last().unwrap().result,
        DecisionResult::Denied(DenyReason::AuthorizationRevoked)
    );
    // A stopped operation takes no further check, so no further effect.
    let effect = Checkpoint::Effect(EffectPoint::SessionCreate);
    assert!(!authority.check(input(
        &table, &grants, &strong, do_now, &resource, &task, effect
    )));
    assert_eq!(authority.receipts.len(), 2);

    // A grant revoked between checkpoints stops the same way.
    let mut authority = OperationAuthority::default();
    assert!(authority.check(input(
        &table,
        &grants,
        &strong,
        do_now,
        &resource,
        &task,
        Checkpoint::Intake
    )));
    let revoked = AuthorizationPolicy::default();
    assert!(!authority.check(input(
        &table, &revoked, &strong, do_now, &resource, &task, effect
    )));
    assert_eq!(authority.stopped_at, Some(effect));

    // So does a policy version that moved since intake.
    let mut authority = OperationAuthority::default();
    assert!(authority.check(input(
        &table,
        &grants,
        &strong,
        do_now,
        &resource,
        &task,
        Checkpoint::Intake
    )));
    let mut newer = table.clone();
    newer.version = "dsp-08/v2".to_string();
    assert!(!authority.check(input(
        &newer,
        &grants,
        &strong,
        do_now,
        &resource,
        &task,
        Checkpoint::Reservation
    )));
    assert_eq!(
        authority.receipts.last().unwrap().result,
        DecisionResult::Denied(DenyReason::AuthorizationRevoked)
    );
}

#[test]
fn pmo_dsp_08_direct_start_cannot_steal_lease_or_session() {
    let mut task = plain_task();
    task.live_holder = Some("lane-2".to_string());
    task.live_session = Some("sess-1".to_string());
    for verb in [Verb::Start, Verb::Retry, Verb::DoNow] {
        assert_eq!(
            route(Action::Verb(verb), &task),
            Route::SendToSession("sess-1".to_string())
        );
    }
    assert_eq!(route(Action::Verb(Verb::Status), &task), Route::Inspect);
    assert_eq!(route(Action::Verb(Verb::Triage), &task), Route::Triage);

    task.live_session = None;
    for verb in [Verb::Start, Verb::Retry, Verb::DoNow] {
        assert_eq!(
            route(Action::Verb(verb), &task),
            Route::Conflict("lane-2".to_string())
        );
    }
    assert_eq!(
        route(Action::Takeover, &task),
        Route::Takeover("lane-2".to_string())
    );

    // The holder itself may park below the floor; anyone else may not.
    let table = PolicyTable::proposed_default();
    let resource = resource();
    let park = Action::Verb(Verb::Park);
    let mut holder = gh(Some(GitHubPermission::Triage));
    holder.principal = Principal::authenticated("lane-2");
    let holder_grants = grant_all("lane-2");
    let decision = decide(input(
        &table,
        &holder_grants,
        &holder,
        park,
        &resource,
        &task,
        Checkpoint::Intake,
    ));
    assert_eq!(decision.result, DecisionResult::Allowed);
    let other = gh(Some(GitHubPermission::Triage));
    let grants = grant_all(LOGIN);
    let decision = decide(input(
        &table,
        &grants,
        &other,
        park,
        &resource,
        &task,
        Checkpoint::Intake,
    ));
    assert_eq!(
        decision.result,
        DecisionResult::Denied(DenyReason::FloorNotMet)
    );
}

#[test]
fn pmo_dsp_08_parked_start_needs_resume_and_confirmation() {
    let table = PolicyTable::proposed_default();
    let grants = grant_all(LOGIN);
    let resource = resource();
    let actor = pm(Some(RegistryRole::Orchestrator));
    let mut task = plain_task();
    task.parked = true;

    assert_eq!(
        route(Action::Verb(Verb::Start), &task),
        Route::BlockedAnswer(BlockReason::Parked)
    );
    assert_eq!(
        route(Action::Verb(Verb::DoNow), &task),
        Route::BlockedAnswer(BlockReason::Parked)
    );

    let resume = Action::Verb(Verb::Resume);
    let at_intake = decide(input(
        &table,
        &grants,
        &actor,
        resume,
        &resource,
        &task,
        Checkpoint::Intake,
    ));
    assert_eq!(at_intake.result, DecisionResult::ConfirmationRequired);
    let confirmed = decide(input(
        &table,
        &grants,
        &actor,
        resume,
        &resource,
        &task,
        Checkpoint::Confirmation,
    ));
    assert_eq!(confirmed.result, DecisionResult::Allowed);
    assert_eq!(route(resume, &task), Route::Resume);
    assert!(task.parked, "resume routing does not unpark the facts");

    task.parked = false;
    assert_eq!(
        route(resume, &task),
        Route::BlockedAnswer(BlockReason::NotParked)
    );
}

#[test]
fn pmo_dsp_08_manual_only_needs_owner_override() {
    let table = PolicyTable::proposed_default();
    let grants = grant_all(LOGIN);
    let resource = resource();
    let mut task = plain_task();
    task.manual_only = true;

    for action in [Action::Verb(Verb::Start), Action::Verb(Verb::DoNow)] {
        assert_eq!(
            route(action, &task),
            Route::BlockedAnswer(BlockReason::ManualOnly)
        );
    }

    let override_ = Action::ManualClaimOverride;
    let orchestrator = pm(Some(RegistryRole::Orchestrator));
    let decision = decide(input(
        &table,
        &grants,
        &orchestrator,
        override_,
        &resource,
        &task,
        Checkpoint::Intake,
    ));
    assert_eq!(
        decision.result,
        DecisionResult::Denied(DenyReason::FloorNotMet)
    );

    let owner = pm(Some(RegistryRole::Owner));
    let decision = decide(input(
        &table,
        &grants,
        &owner,
        override_,
        &resource,
        &task,
        Checkpoint::Intake,
    ));
    assert_eq!(decision.result, DecisionResult::ConfirmationRequired);
    let decision = decide(input(
        &table,
        &grants,
        &owner,
        override_,
        &resource,
        &task,
        Checkpoint::Confirmation,
    ));
    assert_eq!(decision.result, DecisionResult::Allowed);
    assert_eq!(route(override_, &task), Route::ManualClaimStart);
    assert!(task.manual_only, "the flag stays set");
}

#[test]
fn pmo_dsp_08_merge_rechecks_head_checks_role() {
    let table = PolicyTable::proposed_default();
    let grants = grant_all(LOGIN);
    let resource = resource();
    let task = plain_task();
    let merge = Action::Verb(Verb::Merge);
    let owner = pm(Some(RegistryRole::Owner));
    let preview = MergePreview {
        resource: resource.clone(),
        head_sha: "aaa".to_string(),
    };
    let good = PullFacts {
        head_sha: "aaa".to_string(),
        required_checks_green: true,
        required_reviews_present: true,
        mergeable: true,
    };

    // Command syntax alone is not consent.
    let at_intake = decide(input(
        &table,
        &grants,
        &owner,
        merge,
        &resource,
        &task,
        Checkpoint::Intake,
    ));
    assert_eq!(at_intake.result, DecisionResult::ConfirmationRequired);
    assert_eq!(
        merge_gate(&preview, &preview.digest(), &good, &at_intake),
        Err(MergeRefusal::Authorization)
    );

    let before_call = decide(input(
        &table,
        &grants,
        &owner,
        merge,
        &resource,
        &task,
        Checkpoint::Confirmation,
    ));
    let digest = preview.digest();
    assert_eq!(merge_gate(&preview, &digest, &good, &before_call), Ok(()));
    assert_eq!(
        merge_gate(&preview, "merge:other", &good, &before_call),
        Err(MergeRefusal::DigestMismatch)
    );

    let moved = PullFacts {
        head_sha: "bbb".to_string(),
        ..good.clone()
    };
    assert_eq!(
        merge_gate(&preview, &digest, &moved, &before_call),
        Err(MergeRefusal::HeadChanged)
    );
    let red = PullFacts {
        required_checks_green: false,
        ..good.clone()
    };
    assert_eq!(
        merge_gate(&preview, &digest, &red, &before_call),
        Err(MergeRefusal::ChecksNotGreen)
    );
    let unreviewed = PullFacts {
        required_reviews_present: false,
        ..good.clone()
    };
    assert_eq!(
        merge_gate(&preview, &digest, &unreviewed, &before_call),
        Err(MergeRefusal::ReviewsMissing)
    );
    let conflicted = PullFacts {
        mergeable: false,
        ..good.clone()
    };
    assert_eq!(
        merge_gate(&preview, &digest, &conflicted, &before_call),
        Err(MergeRefusal::NotMergeable)
    );

    let orchestrator = pm(Some(RegistryRole::Orchestrator));
    let lowered = decide(input(
        &table,
        &grants,
        &orchestrator,
        merge,
        &resource,
        &task,
        Checkpoint::Confirmation,
    ));
    assert_eq!(
        merge_gate(&preview, &digest, &good, &lowered),
        Err(MergeRefusal::Authorization)
    );
}

#[test]
fn pmo_dsp_08_directive_one_live_per_work() {
    let task = plain_task();
    let mut book = DirectiveBook::default();

    let first = book.request(&task, "op-1", LOGIN, Some(60), 0, Ok(()));
    assert!(!first.duplicate);
    let second = book.request(&task, "op-2", "other", Some(60), 1, Ok(()));
    assert!(second.duplicate);
    assert_eq!(second.directive, first.directive);
    let redelivery = book.request(&task, "op-1", LOGIN, Some(60), 2, Ok(()));
    assert!(redelivery.duplicate);

    assert_eq!(
        book.reserve(&task.work, 3).unwrap().state,
        DirectiveState::Reserved
    );
    assert_eq!(
        book.consume(&task.work).unwrap().state,
        DirectiveState::Consumed
    );
    assert!(book.live(&task.work).is_none());
    // A redelivery after consumption still names the same directive.
    let late = book.request(&task, "op-1", LOGIN, Some(60), 4, Ok(()));
    assert!(late.duplicate);
    assert_eq!(late.directive.state, DirectiveState::Consumed);

    // A refused gate rejects with the gate named.
    let gated = book.request(&task, "op-3", LOGIN, Some(60), 5, Err("hard_dependency"));
    assert_eq!(gated.directive.state, DirectiveState::Rejected);
    assert_eq!(gated.directive.reason.as_deref(), Some("hard_dependency"));

    // No lifetime: reserve at once or be rejected.
    let at_once = book.request(&task, "op-4", LOGIN, None, 10, Ok(()));
    assert!(!at_once.duplicate);
    assert_eq!(
        book.reserve(&task.work, 10).unwrap().state,
        DirectiveState::Reserved
    );
    book.consume(&task.work).unwrap();
    book.request(&task, "op-5", LOGIN, None, 20, Ok(()));
    assert_eq!(book.reserve(&task.work, 21), Err(DirectiveError::NotFound));

    // A lifetime that passes before reservation expires the directive.
    book.request(&task, "op-6", LOGIN, Some(5), 30, Ok(()));
    assert_eq!(book.reserve(&task.work, 36), Err(DirectiveError::NotFound));
    let expired = book.request(&task, "op-6", LOGIN, Some(5), 37, Ok(()));
    assert_eq!(expired.directive.state, DirectiveState::Expired);
}

#[test]
fn pmo_dsp_08_every_decision_receipted() {
    let table = PolicyTable::proposed_default();
    let grants = grant_all(LOGIN);
    let resource = resource();
    let task = plain_task();
    let actor = pm(Some(RegistryRole::Orchestrator));
    let do_now = Action::Verb(Verb::DoNow);
    let checkpoints = [
        Checkpoint::Intake,
        Checkpoint::Reservation,
        Checkpoint::Effect(EffectPoint::SessionCreate),
        Checkpoint::Effect(EffectPoint::PromptSend),
    ];
    let mut authority = OperationAuthority::default();
    for checkpoint in checkpoints {
        assert!(authority.check(input(
            &table, &grants, &actor, do_now, &resource, &task, checkpoint
        )));
    }
    assert_eq!(authority.receipts.len(), checkpoints.len());
    for (receipt, checkpoint) in authority.receipts.iter().zip(checkpoints) {
        assert_eq!(receipt.checkpoint, checkpoint);
        assert_eq!(receipt.result, DecisionResult::Allowed);
        assert_eq!(receipt.action, do_now);
        assert_eq!(receipt.source, Source::PmStack);
        assert_eq!(receipt.policy_version, POLICY_VERSION);
        assert_eq!(receipt.grant, Ok(()));
        assert_eq!(
            receipt.floor_required,
            Some(Floor::Registry(RegistryRole::Orchestrator))
        );
        assert_eq!(
            receipt.floor_observed,
            Observed::Registry(Some(RegistryRole::Orchestrator))
        );
        assert_eq!(receipt.decided_at, AT);
    }

    // A denial at intake is receipted too, as a plain denial.
    let mut denied = OperationAuthority::default();
    let none = AuthorizationPolicy::default();
    assert!(!denied.check(input(
        &table,
        &none,
        &actor,
        do_now,
        &resource,
        &task,
        Checkpoint::Intake
    )));
    assert_eq!(denied.receipts.len(), 1);
    assert_eq!(
        denied.receipts[0].result,
        DecisionResult::Denied(DenyReason::Grant(AuthorizationError::NoGrant))
    );

    // Triage is its own receipted result.
    let mut triage = input(
        &table,
        &grants,
        &actor,
        do_now,
        &resource,
        &task,
        Checkpoint::Intake,
    );
    triage.needs_triage = true;
    assert_eq!(decide(triage).result, DecisionResult::Triage);
}

#[test]
fn pmo_dsp_08_policy_table_is_total() {
    let table = PolicyTable::proposed_default();
    assert_eq!(table.version, POLICY_VERSION);
    assert_eq!(table.rows.len(), Action::ALL.len() * Source::ALL.len());
    for action in Action::ALL {
        for source in Source::ALL {
            let matching = table
                .rows
                .iter()
                .filter(|row| row.action == action && row.source == source)
                .count();
            assert_eq!(matching, 1, "{action:?} from {}", source.token());
        }
    }
    // Every DSP-01 verb has a row.
    for token in [
        "status",
        "triage",
        "start",
        "resume",
        "retry",
        "park",
        "unblock",
        "priority",
        "do-now",
        "merge",
        "agent-status",
    ] {
        let verb = Verb::parse(token).unwrap();
        assert!(
            table.row(Action::Verb(verb), Source::GitHub).is_some(),
            "{token}"
        );
    }
}
