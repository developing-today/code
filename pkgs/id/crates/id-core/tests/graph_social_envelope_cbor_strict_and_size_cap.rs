#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::canonical_cbor::{Value, encode_canonical};
use id_core::graph::social::{SocialObject, SocialObjectKind};
use id_core::graph::social_envelope::{EnvelopeError, MAX_ENVELOPE_BYTES, SOCIAL_SCHEMA_VERSION};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn cref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

#[test]
fn strict_cbor_and_envelope_size_limit_reject_malformed_inputs() {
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

    assert_eq!(
        SocialObject::from_bytes(&vec![0_u8; MAX_ENVELOPE_BYTES + 1]),
        Err(EnvelopeError::Field {
            field: "envelope",
            problem: "is too large",
        })
    );

    let mut trailing = base.to_bytes().unwrap();
    trailing.push(0x00);
    assert_eq!(
        SocialObject::from_bytes(&trailing),
        Err(EnvelopeError::Field {
            field: "envelope",
            problem: "is not canonical CBOR",
        })
    );

    assert_eq!(
        SocialObject::from_value(&Value::Array(Vec::new())),
        Err(EnvelopeError::Field {
            field: "envelope",
            problem: "is not a map",
        })
    );

    let Value::Map(mut entries) = base.to_value().unwrap() else {
        panic!("expected map");
    };
    let mut with_unknown = entries.clone();
    with_unknown.push((Value::Text("extra".to_owned()), Value::UInt(1)));
    assert_eq!(
        SocialObject::from_bytes(&encode_canonical(&Value::Map(with_unknown)).unwrap()),
        Err(EnvelopeError::Field {
            field: "envelope",
            problem: "carries an unknown field",
        })
    );

    entries.retain(|(k, _)| *k != Value::Text("content_ref".to_owned()));
    assert_eq!(
        SocialObject::from_bytes(&encode_canonical(&Value::Map(entries)).unwrap()),
        Err(EnvelopeError::Field {
            field: "content_ref",
            problem: "is missing",
        })
    );
}
