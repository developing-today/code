#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::graph::attribute::{
    ATTRIBUTE_DEFINITION_DOMAIN, AdmissionRule, AppendMode, AttributeDefinition, AttributeError,
    AttributeScope, Audience, DEFINITION_ID_PROFILE, TenantId, open,
};
use id_core::graph::space_binding::SpaceAddress;
use id_core::graph::term::ObjectRef;
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::{Body, Envelope, PayloadId, SUITE_ED25519};

fn sample_def() -> AttributeDefinition {
    AttributeDefinition {
        scope: AttributeScope {
            tenant: TenantId::parse("11111111111111111111111111111111").unwrap(),
            owner_space: SpaceAddress::for_key([1; 32]).unwrap(),
            target: ObjectRef::Content(
                ContentId::of_bytes(HashProfile::RawBlake3_256, b"target").unwrap(),
            ),
            name: "bio".to_owned(),
        },
        kind: "text".to_owned(),
        schema_ref: None,
        audience: Audience::Private,
        append_mode: AppendMode::Closed,
        admission_rule: AdmissionRule::OwnerOnly,
        retention_policy_id: "std".to_owned(),
        revision: 1,
    }
}

#[test]
fn sign_and_open_verify_domain_tenant_context_and_self_reference() {
    let dispatch = ProfileDispatch::default();
    let key = SigningKey::from_bytes(&[7; 32]);
    let def = sample_def();

    let opened = def.sign("owner", &key, None).unwrap();
    let reopened = open(opened.envelope.clone(), &dispatch).unwrap();
    assert_eq!(reopened.id, opened.id);
    assert_eq!(reopened.definition, def);

    // WrongDomain
    let payload = def.payload_bytes().unwrap();
    let wrong_domain_body = Body {
        domain: "id/other-domain".to_owned(),
        context: def.scope.tenant.as_str().to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "owner".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(DEFINITION_ID_PROFILE, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let bad_dom_env = Envelope::sign(wrong_domain_body, payload.clone(), &key).unwrap();
    assert!(matches!(
        open(bad_dom_env, &dispatch),
        Err(AttributeError::WrongDomain(_))
    ));

    // TenantMismatch: envelope context differs from payload tenant
    let mismatch_body = Body {
        domain: ATTRIBUTE_DEFINITION_DOMAIN.to_owned(),
        context: "22222222222222222222222222222222".to_owned(),
        subject: None,
        graph: None,
        predecessor: None,
        signer_id: "owner".to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(DEFINITION_ID_PROFILE, &payload).unwrap(),
        payload_length: payload.len() as u64,
    };
    let mismatch_env = Envelope::sign(mismatch_body, payload, &key).unwrap();
    assert_eq!(
        open(mismatch_env, &dispatch),
        Err(AttributeError::TenantMismatch)
    );

    // SelfReference check rejects definition naming its own envelope ID
    let mut self_ref = def;
    self_ref.scope.target = ObjectRef::Envelope(opened.id);
    assert_eq!(
        self_ref.check_not_self_referential(&opened.id, &opened.envelope.payload),
        Err(AttributeError::SelfReference)
    );
}
