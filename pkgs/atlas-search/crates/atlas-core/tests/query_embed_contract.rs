//! Contract tests for `atlas_core::query_embed`.

use atlas_core::disclosure::DisclosureContext;
use atlas_core::filters::Sensitivity;
use atlas_core::query_embed::{QUERY_EMBED_SCHEMA, embed_id_for, query_embed_classification};

#[test]
fn query_embed_schema_classification_and_id_determinism() {
    assert_eq!(QUERY_EMBED_SCHEMA, "atlas-query-embed/v1");

    assert!(query_embed_classification(DisclosureContext::PublicSurface) >= Sensitivity::Internal);
    assert!(query_embed_classification(DisclosureContext::LocalOwner) >= Sensitivity::Internal);

    let id1 = embed_id_for("hash-abc", "model-v1");
    let id2 = embed_id_for("hash-abc", "model-v1");
    let id3 = embed_id_for("hash-abc", "model-v2");
    assert_eq!(id1, id2);
    assert_ne!(id1, id3);
    assert!(id1.starts_with("qe-"));
}
