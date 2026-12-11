use fleet_queue::work::contracts::WorkRef;
use fleet_queue::work::relations::{
    DuplicateRole, EDGE_SCHEMA, EdgeEnd, ExternalRef, LOCAL_AUTHORITY_ID, Provider, Relation,
    RelationSpelling, ResourceKind,
};

#[test]
fn relation_constants_and_closed_enums_roundtrip() {
    assert_eq!(EDGE_SCHEMA, "fleet.dependency_edge/v1");
    assert_eq!(LOCAL_AUTHORITY_ID, "local");
    assert_eq!(RelationSpelling::ALL.len(), 7);
    assert_eq!(Relation::ALL.len(), 5);
    assert_eq!(DuplicateRole::ALL.len(), 2);
    assert_eq!(ResourceKind::ALL.len(), 3);

    for spelling in RelationSpelling::ALL {
        assert_eq!(
            RelationSpelling::parse(spelling.as_str()).unwrap(),
            *spelling
        );
    }
    assert!(RelationSpelling::parse("depends_on").is_err());
}

#[test]
fn external_ref_and_edge_end_keys_follow_canonical_format() {
    assert_eq!(ResourceKind::Issue.key_prefix(), "issue");
    assert_eq!(ResourceKind::PullRequest.key_prefix(), "pr");
    assert_eq!(ResourceKind::ActionsRun.key_prefix(), "ci");

    let ext = ExternalRef {
        provider: Provider::Github,
        repository: "developing-today/code".to_string(),
        resource_kind: ResourceKind::Issue,
        number: "10192".to_string(),
        node_id: None,
    };
    assert_eq!(ext.key(), "issue:developing-today/code#10192");

    let local_end = EdgeEnd::FleetWork(WorkRef::new(LOCAL_AUTHORITY_ID, "42").unwrap());
    assert_eq!(local_end.key(), "task:42");

    let remote_end = EdgeEnd::FleetWork(WorkRef::new("remote-auth", "42").unwrap());
    assert_eq!(remote_end.key(), "work:remote-auth/42");

    let ext_end = EdgeEnd::External(ext);
    assert_eq!(ext_end.key(), "issue:developing-today/code#10192");
}
