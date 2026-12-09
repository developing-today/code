#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_core::graph::attribute::{
    AdmissionRule, AppendMode, AttributeDefinition, AttributeError, AttributeScope, Audience,
    AuthorityOp, TenantAuthority, TenantId, authorize_definition,
};
use id_core::graph::space_binding::SpaceAddress;
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

struct CrossTenantAuth {
    foreign_ref: ObjectRef,
    foreign_tenant: TenantId,
    allow_share: bool,
}

impl TenantAuthority for CrossTenantAuth {
    fn authorize(&self, _tenant: &TenantId, _principal: &VerifyingKey, _op: AuthorityOp) -> bool {
        true
    }

    fn tenant_of_reference(&self, reference: &ObjectRef) -> Option<TenantId> {
        (*reference == self.foreign_ref).then(|| self.foreign_tenant.clone())
    }

    fn allows_shared_reference(&self, _from: &TenantId, _to: &TenantId) -> bool {
        self.allow_share
    }
}

#[test]
fn cross_tenant_schema_reference_denied_by_default_and_allowed_when_shared() {
    let key = SigningKey::from_bytes(&[5; 32]);
    let home = TenantId::parse("11111111111111111111111111111111").unwrap();
    let foreign = TenantId::parse("22222222222222222222222222222222").unwrap();
    let target = ObjectRef::Content(
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"home-target").unwrap(),
    );
    let foreign_schema = ObjectRef::Content(
        ContentId::of_bytes(HashProfile::RawBlake3_256, b"foreign-schema").unwrap(),
    );

    let def = AttributeDefinition {
        scope: AttributeScope {
            tenant: home,
            owner_space: SpaceAddress::for_key(key.verifying_key().to_bytes()).unwrap(),
            target,
            name: "meta".to_owned(),
        },
        kind: "json".to_owned(),
        schema_ref: Some(foreign_schema),
        audience: Audience::Private,
        append_mode: AppendMode::Closed,
        admission_rule: AdmissionRule::OwnerOnly,
        retention_policy_id: "default".to_owned(),
        revision: 1,
    };
    let opened = def.sign("owner", &key, None).unwrap();

    let deny_auth = CrossTenantAuth {
        foreign_ref: foreign_schema,
        foreign_tenant: foreign.clone(),
        allow_share: false,
    };
    assert_eq!(
        authorize_definition(&deny_auth, &opened),
        Err(AttributeError::CrossTenantReference)
    );

    let allow_auth = CrossTenantAuth {
        foreign_ref: foreign_schema,
        foreign_tenant: foreign,
        allow_share: true,
    };
    assert!(authorize_definition(&allow_auth, &opened).is_ok());

    assert_eq!(AttributeError::TenantMismatch.class(), "malformed");
    assert_eq!(AttributeError::UnsupportedSchema(2).class(), "unsupported");
    assert_eq!(
        AttributeError::CrossTenantReference.class(),
        "authorization"
    );
    assert_eq!(AttributeError::RevisionMismatch.class(), "conflict");
    assert_eq!(AttributeError::SelfReference.class(), "self_reference");
}
