use fleet_queue::work::contracts::WorkRef;
use fleet_queue::work::operations::Verb;
use fleet_queue::work::operations::resolution::{
    Locator, ManualClaimAuthorization, RouteAction, RouteReason, Snapshot, WorkItem, plan_route,
};
use fleet_queue::work::relations::{ExternalRef, Provider, ResourceKind};

fn sample_item(number: &str, manual_only: bool) -> WorkItem {
    WorkItem {
        external: ExternalRef {
            provider: Provider::Github,
            repository: "developing-today/code".to_string(),
            resource_kind: ResourceKind::Issue,
            number: number.to_string(),
            node_id: Some(format!("I_{number}")),
        },
        work: WorkRef::new("local", number).unwrap(),
        task_id: Some(number.parse::<i64>().unwrap()),
        manual_only,
        priority: Some(25),
        bound_session: None,
    }
}

#[test]
fn plan_route_blocks_when_target_not_found() {
    let snapshot = Snapshot {
        items: &[],
        edges: &[],
        relations_complete: true,
        manual_claim: ManualClaimAuthorization { allowed: false },
    };
    let decision = plan_route(Verb::Start, &Locator::Number("999".to_string()), snapshot);
    assert_eq!(decision.action, RouteAction::Blocked);
    assert_eq!(decision.reason, RouteReason::NotFound);
}

#[test]
fn plan_route_inspects_status_and_starts_ready_item() {
    let items = [sample_item("10192", false)];
    let snapshot = Snapshot {
        items: &items,
        edges: &[],
        relations_complete: true,
        manual_claim: ManualClaimAuthorization { allowed: false },
    };

    let status = plan_route(
        Verb::Status,
        &Locator::Number("10192".to_string()),
        snapshot,
    );
    assert_eq!(status.action, RouteAction::Inspect);
    assert_eq!(status.reason, RouteReason::StatusRequested);

    let start = plan_route(Verb::Start, &Locator::Number("10192".to_string()), snapshot);
    assert_eq!(start.action, RouteAction::DirectStart);
    assert_eq!(start.reason, RouteReason::DirectStartRequested);
    assert_eq!(start.task_id, Some(10192));
}

#[test]
fn plan_route_blocks_manual_only_and_incomplete_relations() {
    let manual_items = [sample_item("50", true)];
    let manual_snap = Snapshot {
        items: &manual_items,
        edges: &[],
        relations_complete: true,
        manual_claim: ManualClaimAuthorization { allowed: false },
    };
    let d1 = plan_route(Verb::Start, &Locator::Number("50".to_string()), manual_snap);
    assert_eq!(d1.action, RouteAction::Blocked);
    assert_eq!(d1.reason, RouteReason::ManualOnly);

    let open_items = [sample_item("51", false)];
    let incomplete_snap = Snapshot {
        items: &open_items,
        edges: &[],
        relations_complete: false,
        manual_claim: ManualClaimAuthorization { allowed: false },
    };
    let d2 = plan_route(
        Verb::Start,
        &Locator::Number("51".to_string()),
        incomplete_snap,
    );
    assert_eq!(d2.action, RouteAction::Blocked);
    assert_eq!(d2.reason, RouteReason::RelationsIncomplete);
}
