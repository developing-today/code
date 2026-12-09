use fleet_queue::work::contracts::WorkRef;
use fleet_queue::work::relations::{
    EdgeEnd, ExternalRef, NativeImportMode, NativeLink, Provenance, Provider, ResourceKind,
    LOCAL_AUTHORITY_ID,
};
use fleet_queue::work::relations_import::{
    import_native_links, FixtureNativeSource, ImportContext, NativeRelationSource,
};

fn task_end(id: &str) -> EdgeEnd {
    EdgeEnd::FleetWork(WorkRef::new(LOCAL_AUTHORITY_ID, id).unwrap())
}

fn blocker_ext(num: &str) -> EdgeEnd {
    EdgeEnd::External(ExternalRef {
        provider: Provider::Github,
        repository: "developing-today/code".to_string(),
        resource_kind: ResourceKind::Issue,
        number: num.to_string(),
        node_id: Some(format!("I_{num}")),
    })
}

fn import_ctx() -> ImportContext {
    ImportContext {
        provenance: Provenance {
            principal_ref: "principal:importer".to_string(),
            actor_ref: None,
            session_ref: None,
            operation_id: Some("op-import-1".to_string()),
            source_ref: Some("github:developing-today/code#10192".to_string()),
        },
        at: "2026-12-09T00:00:00Z".to_string(),
        first_edge_id: 1,
    }
}

#[test]
fn fixture_native_source_returns_registered_links() {
    let task = task_end("10192");
    let blocker = blocker_ext("20785");
    let mut source = FixtureNativeSource::new();
    source.add(&task, vec![NativeLink::BlockedBy(blocker.clone())]);

    let links = source.native_links(&task).expect("registered links");
    assert_eq!(links, vec![NativeLink::BlockedBy(blocker)]);
    assert!(source.native_links(&task_end("99999")).unwrap().is_empty());
}

#[test]
fn import_native_links_respects_off_and_shadow_modes() {
    let task = task_end("10192");
    let blocker = blocker_ext("20785");
    let mut source = FixtureNativeSource::new();
    source.add(&task, vec![NativeLink::BlockedBy(blocker)]);

    let off_report = import_native_links(
        &[],
        &task,
        &source,
        NativeImportMode::Off,
        &import_ctx(),
    )
    .expect("off mode succeeds");
    assert!(off_report.admitted.is_empty());

    let shadow_report = import_native_links(
        &[],
        &task,
        &source,
        NativeImportMode::Shadow,
        &import_ctx(),
    )
    .expect("shadow mode succeeds");
    assert_eq!(shadow_report.admitted.len(), 1);
    assert!(shadow_report.rejected.is_empty());
}
