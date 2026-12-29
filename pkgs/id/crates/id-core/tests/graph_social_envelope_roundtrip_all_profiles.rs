#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::{ALL_PROFILES, Requirement, SOCIAL_SCHEMA_VERSION};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

const fn env_ref(n: u8) -> ObjectRef {
    ObjectRef::Envelope(EnvelopeId::from_content_id(ContentId::new(
        HashProfile::RawBlake3_256,
        [n; 32],
    )))
}

#[test]
fn all_five_profiles_round_trip_with_and_without_succeeds_ref() {
    for kind in ALL_PROFILES {
        let rule = kind.rule();
        let mut obj = SocialObject {
            object_id: env_ref(1),
            kind,
            author: "alice".to_owned(),
            created_claim: 1_700_000_000,
            parent_ref: (rule.parent == Requirement::Required).then(|| env_ref(2)),
            content_ref: ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [3; 32])),
            schema_version: SOCIAL_SCHEMA_VERSION,
            succeeds_ref: None,
            target_ref: (rule.target == Requirement::Required).then(|| env_ref(4)),
        };

        let bytes = obj.to_bytes().unwrap();
        assert_eq!(SocialObject::from_bytes(&bytes).unwrap(), obj);
        let val = obj.to_value().unwrap();
        assert_eq!(SocialObject::from_value(&val).unwrap(), obj);

        obj.succeeds_ref = Some(env_ref(9));
        let bytes_v2 = obj.to_bytes().unwrap();
        assert_ne!(bytes, bytes_v2);
        assert_eq!(SocialObject::from_bytes(&bytes_v2).unwrap(), obj);
    }
}
