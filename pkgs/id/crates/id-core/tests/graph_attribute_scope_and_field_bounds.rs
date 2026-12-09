#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::attribute::{
    AdmissionRule, AppendMode, AttributeDefinition, AttributeError, AttributeScope, Audience,
    MAX_KIND_BYTES, MAX_NAME_BYTES, MAX_POLICY_ID_BYTES, TenantId,
};
use id_core::graph::space_binding::SpaceAddress;
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

fn base_def() -> AttributeDefinition {
    let target = ObjectRef::Content(
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"target-obj").unwrap(),
    );
    AttributeDefinition {
        scope: AttributeScope {
            tenant: TenantId::parse("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap(),
            owner_space: SpaceAddress::for_key([1; 32]).unwrap(),
            target,
            name: "comments".to_owned(),
        },
        kind: "append-list".to_owned(),
        schema_ref: None,
        audience: Audience::Public,
        append_mode: AppendMode::Moderated,
        admission_rule: AdmissionRule::OwnerOnly,
        retention_policy_id: "default-retention".to_owned(),
        revision: 1,
    }
}

#[test]
fn scope_name_and_definition_field_bounds_are_enforced() {
    let mut def = base_def();
    assert!(def.validate().is_ok());

    def.scope.name = "a".repeat(MAX_NAME_BYTES);
    assert!(def.scope.validate().is_ok());
    def.scope.name = "a".repeat(MAX_NAME_BYTES + 1);
    assert!(matches!(
        def.scope.validate(),
        Err(AttributeError::MalformedScope(_))
    ));
    def.scope.name = String::new();
    assert!(matches!(
        def.scope.validate(),
        Err(AttributeError::MalformedScope(_))
    ));
    def.scope.name = "a/b".to_owned();
    assert!(matches!(
        def.scope.validate(),
        Err(AttributeError::MalformedScope(_))
    ));

    let mut def = base_def();
    def.kind = "k".repeat(MAX_KIND_BYTES);
    assert!(def.validate().is_ok());
    def.kind = "k".repeat(MAX_KIND_BYTES + 1);
    assert!(matches!(
        def.validate(),
        Err(AttributeError::Field { field: "kind", .. })
    ));
    def.kind = String::new();
    assert!(matches!(
        def.validate(),
        Err(AttributeError::Field { field: "kind", .. })
    ));

    let mut def = base_def();
    def.retention_policy_id = "r".repeat(MAX_POLICY_ID_BYTES);
    assert!(def.validate().is_ok());
    def.retention_policy_id = "r".repeat(MAX_POLICY_ID_BYTES + 1);
    assert!(matches!(
        def.validate(),
        Err(AttributeError::Field {
            field: "retention_policy",
            ..
        })
    ));

    let mut def = base_def();
    def.revision = 0;
    assert!(matches!(
        def.validate(),
        Err(AttributeError::Field {
            field: "revision",
            ..
        })
    ));
}

#[test]
fn references_yields_target_then_optional_schema_ref() {
    let mut def = base_def();
    assert_eq!(def.references().collect::<Vec<_>>(), vec![def.scope.target]);
    let schema = ObjectRef::Content(
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"schema-obj").unwrap(),
    );
    def.schema_ref = Some(schema);
    assert_eq!(
        def.references().collect::<Vec<_>>(),
        vec![def.scope.target, schema]
    );
}
