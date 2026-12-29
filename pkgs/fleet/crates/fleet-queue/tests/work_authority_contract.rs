use fleet_queue::work::authority::{
    FIELD_AUTHORITY_SCHEMA_VERSION, FieldClass, FieldOwner, FieldOwnershipPolicy,
    FieldOwnershipRequest, OwnershipDisposition, OwnershipRefusal, check_field_ownership,
};
use fleet_queue::work::contracts::AuthenticatedPrincipal;

fn principal(name: &str) -> AuthenticatedPrincipal {
    AuthenticatedPrincipal {
        principal_ref: name.to_string(),
        capabilities: vec!["work.write".to_string()],
    }
}

#[test]
fn schema_version_and_refusal_codes_are_stable() {
    assert_eq!(FIELD_AUTHORITY_SCHEMA_VERSION, "fleet.field-authority/v1");
    assert!(!OwnershipRefusal::Unauthenticated.code().is_empty());
    assert!(!OwnershipRefusal::OperationIdRequired.code().is_empty());
    assert!(!OwnershipRefusal::FieldUnclassified.code().is_empty());
    assert!(!OwnershipRefusal::ProvenanceWriteOnce.code().is_empty());
    assert!(!OwnershipRefusal::ProjectSoleWriter.code().is_empty());
}

#[test]
fn unauthenticated_and_unclassified_requests_are_refused() {
    let policy = FieldOwnershipPolicy {
        project_writer_principal_ref: Some("principal:project-bot"),
    };
    let unauth = check_field_ownership(
        &policy,
        &FieldOwnershipRequest {
            principal: None,
            operation_id: Some("op-1"),
            field_class: Some(FieldClass::FleetLifecycle),
            at_creation: false,
            dry_run: false,
        },
    );
    assert_eq!(unauth.matrix_version, FIELD_AUTHORITY_SCHEMA_VERSION);
    assert_eq!(
        unauth.disposition,
        OwnershipDisposition::Refused(OwnershipRefusal::Unauthenticated)
    );

    let p = principal("principal:user");
    let unclassified = check_field_ownership(
        &policy,
        &FieldOwnershipRequest {
            principal: Some(&p),
            operation_id: Some("op-2"),
            field_class: None,
            at_creation: false,
            dry_run: false,
        },
    );
    assert_eq!(
        unclassified.disposition,
        OwnershipDisposition::Refused(OwnershipRefusal::FieldUnclassified)
    );
}

#[test]
fn specialized_field_classes_route_to_their_owners() {
    let policy = FieldOwnershipPolicy {
        project_writer_principal_ref: Some("principal:project-bot"),
    };
    let p = principal("principal:user");
    for (class, expected_owner) in [
        (FieldClass::FleetLifecycle, FieldOwner::Lifecycle),
        (FieldClass::FleetPriority, FieldOwner::Priority),
        (FieldClass::FleetRelation, FieldOwner::Relations),
        (FieldClass::GitHubManagedSection, FieldOwner::ManagedSection),
        (FieldClass::GitHubManagedComment, FieldOwner::ManagedComment),
    ] {
        let decision = check_field_ownership(
            &policy,
            &FieldOwnershipRequest {
                principal: Some(&p),
                operation_id: Some("op-route"),
                field_class: Some(class),
                at_creation: false,
                dry_run: false,
            },
        );
        assert_eq!(
            decision.disposition,
            OwnershipDisposition::Routed(expected_owner)
        );
    }
}

#[test]
fn creation_provenance_is_write_once_and_project_field_enforces_sole_writer() {
    let policy = FieldOwnershipPolicy {
        project_writer_principal_ref: Some("principal:project-bot"),
    };
    let user = principal("principal:user");
    let refused = check_field_ownership(
        &policy,
        &FieldOwnershipRequest {
            principal: Some(&user),
            operation_id: Some("op-prov"),
            field_class: Some(FieldClass::CreationProvenance),
            at_creation: false,
            dry_run: false,
        },
    );
    assert_eq!(
        refused.disposition,
        OwnershipDisposition::Refused(OwnershipRefusal::ProvenanceWriteOnce)
    );

    let wrong_writer = check_field_ownership(
        &policy,
        &FieldOwnershipRequest {
            principal: Some(&user),
            operation_id: Some("op-proj"),
            field_class: Some(FieldClass::ProjectField),
            at_creation: false,
            dry_run: false,
        },
    );
    assert_eq!(
        wrong_writer.disposition,
        OwnershipDisposition::Refused(OwnershipRefusal::ProjectSoleWriter)
    );
}
