//! ABI.md drift audit (2026-12-27, base 3155d8d717ff):
//! Audited against pkgs/id/examples/roc-world/ABI.md and
//! pkgs/id/examples/roc-web-wasm/ABI.md.
//! Pure safe Rust contract tests for id_store::documents;
//! zero unsafe, FFI exports, or Roc host ABI shims.
//! Status: zero ABI drift (Refs #20792, Refs #20785).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::documents::{
    DOCUMENT_KIND, DocumentError, DocumentRef, MAX_MEDIA_TYPE_BYTES, REMOVAL_KIND,
    is_document_kind, is_removal_kind,
};

#[test]
fn document_kind_helpers_match_constants() {
    assert_eq!(DOCUMENT_KIND, "document.put");
    assert_eq!(REMOVAL_KIND, "document.remove");
    assert!(is_document_kind(DOCUMENT_KIND));
    assert!(!is_document_kind(REMOVAL_KIND));
    assert!(is_removal_kind(REMOVAL_KIND));
    assert!(!is_removal_kind(DOCUMENT_KIND));
}

#[test]
fn document_ref_validates_media_type_and_verifies_content() {
    let body = b"document bytes";
    let doc = DocumentRef::for_bytes("text/plain", body).unwrap();
    assert_eq!(doc.size, u64::try_from(body.len()).unwrap());
    assert!(doc.check().is_ok());
    assert!(doc.verify_content(body).is_ok());
    assert_eq!(doc.blob_hash().as_bytes(), doc.content.as_bytes());

    assert_eq!(
        doc.verify_content(b"short"),
        Err(DocumentError::Size {
            named: doc.size,
            actual: 5,
        })
    );
    assert_eq!(
        doc.verify_content(b"document BYTE!"),
        Err(DocumentError::Hash)
    );

    assert!(matches!(
        DocumentRef::for_bytes("", body),
        Err(DocumentError::MediaType(_))
    ));
    assert!(matches!(
        DocumentRef::for_bytes(&"a".repeat(MAX_MEDIA_TYPE_BYTES + 1), body),
        Err(DocumentError::MediaType(_))
    ));
}
