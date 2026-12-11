#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::{SigningKey, VerifyingKey};
use id_core::graph::attribute::{
    AdmissionRule, AppendMode, AttributeDefinition, AttributeError, AttributeScope, Audience,
    AuthorityOp, TenantAuthority, TenantId, authorize_definition,
};
use id_core::graph::space_binding::SpaceAddress;
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

struct RoleAuthority {
    allow_define: Option<VerifyingKey>,
    allow_edit: Option<VerifyingKey>,
}

impl TenantAuthority for RoleAuthority {
    fn authorize(&self, _tenant: &TenantId, principal: &VerifyingKey, op: AuthorityOp) -> bool {
        match op {
            AuthorityOp::Define => self.allow_define.as_ref() == Some(principal),
            AuthorityOp::EditPolicy => self.allow_edit.as_ref() == Some(principal),
        }
    }

    fn tenant_of_reference(&self, _reference: &ObjectRef) -> Option<TenantId> {
        None
    }
}

fn def_with_rev(revision: u64) -> AttributeDefinition {
    AttributeDefinition {
        scope: AttributeScope {
            tenant: TenantId::parse("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap(),
            owner_space: SpaceAddress::for_key([1; 32]).unwrap(),
            target: ObjectRef::Content(
                ContentId::of_bytes(HashProfile::RawBlake3_256, b"t").unwrap(),
            ),
            name: "tags".to_owned(),
        },
        kind: "append-list".to_owned(),
        schema_ref: None,
        audience: Audience::Public,
        append_mode: AppendMode::Open,
        admission_rule: AdmissionRule::Admins,
        retention_policy_id: "default".to_owned(),
        revision,
    }
}

#[test]
fn authorize_definition_distinguishes_define_from_edit_policy() {
    let definer = SigningKey::from_bytes(&[1; 32]);
    let editor = SigningKey::from_bytes(&[2; 32]);
    let auth = RoleAuthority {
        allow_define: Some(definer.verifying_key()),
        allow_edit: Some(editor.verifying_key()),
    };

    let rev1_by_definer = def_with_rev(1).sign("definer", &definer, None).unwrap();
    assert!(authorize_definition(&auth, &rev1_by_definer).is_ok());

    let rev1_by_editor = def_with_rev(1).sign("editor", &editor, None).unwrap();
    assert_eq!(
        authorize_definition(&auth, &rev1_by_editor),
        Err(AttributeError::TenantDenied)
    );

    // Revision 2 or non-None predecessor requires EditPolicy.
    let rev2_by_definer = def_with_rev(2)
        .sign("definer", &definer, Some(rev1_by_definer.id))
        .unwrap();
    assert_eq!(
        authorize_definition(&auth, &rev2_by_definer),
        Err(AttributeError::UnauthorizedPolicyEdit)
    );

    let rev2_by_editor = def_with_rev(2)
        .sign("editor", &editor, Some(rev1_by_definer.id))
        .unwrap();
    assert!(authorize_definition(&auth, &rev2_by_editor).is_ok());
}
