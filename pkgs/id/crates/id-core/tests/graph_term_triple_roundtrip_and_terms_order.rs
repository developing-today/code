#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term, Triple};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

#[test]
fn triple_roundtrips_and_exposes_terms_in_spo_order() {
    let s = Term::Object(ObjectRef::Envelope(EnvelopeId::from_content_id(
        ContentId::new(HashProfile::RawBlake3_256, [0x01; 32]),
    )));
    let p = Term::typed(1, b"id/succeeds".to_vec());
    let o = Term::Object(ObjectRef::Content(ContentId::new(
        HashProfile::RawBlake3_256,
        [0x02; 32],
    )));

    let triple = Triple::new(s.clone(), p.clone(), o.clone());
    assert_eq!(triple.terms(), [&s, &p, &o]);

    let bytes = triple.to_bytes().unwrap();
    let decoded = Triple::from_bytes(&bytes).unwrap();
    assert_eq!(decoded, triple);
    assert_eq!(decoded.to_bytes().unwrap(), bytes);
}
