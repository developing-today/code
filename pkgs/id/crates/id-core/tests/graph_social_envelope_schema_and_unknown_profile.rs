#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::{EnvelopeError, SOCIAL_SCHEMA_VERSION};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

#[test]
fn unsupported_schema_and_unknown_profile_fail_closed() {
    let base = SocialObject {
        object_id: cref(1),
        kind: SocialObjectKind::Profile,
        author: "alice".to_owned(),
        created_claim: 1,
        parent_ref: None,
        content_ref: cref(2),
        schema_version: SOCIAL_SCHEMA_VERSION,
        succeeds_ref: None,
        target_ref: None,
    };

    for bad_ver in [0_u64, SOCIAL_SCHEMA_VERSION + 1, u64::MAX] {
        let mut obj = base.clone();
        obj.schema_version = bad_ver;
        let err = obj.validate().unwrap_err();
        assert_eq!(err, EnvelopeError::UnsupportedSchema(bad_ver));
        assert_eq!(err.class(), "unsupported");

        let Value::Map(mut entries) = base.to_value().unwrap() else {
            panic!("expected map");
        };
        for (k, v) in &mut entries {
            if *k == Value::Text("schema_version".to_owned()) {
                *v = Value::UInt(bad_ver);
            }
        }
        let raw = encode_canonical(&Value::Map(entries)).unwrap();
        assert_eq!(
            SocialObject::from_bytes(&raw),
            Err(EnvelopeError::UnsupportedSchema(bad_ver))
        );
    }

    let Value::Map(mut entries) = base.to_value().unwrap() else {
        panic!("expected map");
    };
    for (k, v) in &mut entries {
        if *k == Value::Text("profile".to_owned()) {
            *v = Value::Text("unknown-kind".to_owned());
        }
    }
    let raw = encode_canonical(&Value::Map(entries)).unwrap();
    let err = SocialObject::from_bytes(&raw).unwrap_err();
    assert_eq!(err, EnvelopeError::UnknownProfile);
    assert_eq!(err.class(), "unsupported");
}
