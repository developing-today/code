//! Integration tests pinning `id_core::graph::view::term_label` formatting
//! across UTF-8 text, control characters, truncation, binary hex, and object refs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::term::{ObjectRef, Term};
use id_core::graph::view::{LABEL_CHARS, term_label};
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;

#[test]
fn term_label_formats_text_control_truncation_hex_and_objects() {
    assert_eq!(LABEL_CHARS, 48);
    assert_eq!(term_label(&Term::typed(1, b"hello".to_vec())), "\"hello\"");
    assert_eq!(
        term_label(&Term::typed(1, b"a\nb".to_vec())),
        "\"a\u{FFFD}b\""
    );

    let exact = "x".repeat(LABEL_CHARS);
    assert_eq!(
        term_label(&Term::typed(1, exact.as_bytes().to_vec())),
        format!("\"{exact}\"")
    );

    let over = "y".repeat(LABEL_CHARS + 5);
    let expected_cut = "y".repeat(LABEL_CHARS - 1);
    assert_eq!(
        term_label(&Term::typed(1, over.as_bytes().to_vec())),
        format!("\"{expected_cut}…\"")
    );

    // Empty bytes and invalid UTF-8 render as hex.
    assert_eq!(term_label(&Term::typed(1, vec![])), "0x");
    assert_eq!(term_label(&Term::typed(1, vec![0xff, 0x01])), "0xff01");
    let long_bin = vec![0xff; 20];
    assert_eq!(
        term_label(&Term::typed(1, long_bin)),
        format!("0x{}…", "ff".repeat(16))
    );

    let cid = ContentId::new(HashProfile::RawBlake3_256, [0x11; 32]);
    assert_eq!(
        term_label(&Term::Object(ObjectRef::Content(cid))),
        cid.to_string()
    );
    assert_eq!(
        term_label(&Term::Object(ObjectRef::Envelope(
            EnvelopeId::from_content_id(cid)
        ))),
        cid.to_string()
    );
}
