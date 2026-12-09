#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_core::canonical_cbor::{Value, encode_canonical};
use id_store::sidecar_snapshot::{
    HEAD_DOMAIN, HEAD_FILE_NAME, MAX_LABEL_BYTES, RECORD_VERSION, decode_view, encode_view,
};

#[test]
fn sidecar_snapshot_view_round_trips_and_rejects_non_map() {
    assert_eq!(RECORD_VERSION, 1);
    assert_eq!(HEAD_FILE_NAME, "hash.metadata");
    assert!(!HEAD_DOMAIN.is_empty());
    assert!(MAX_LABEL_BYTES >= 64);

    let mut view = BTreeMap::new();
    view.insert("title".to_owned(), Value::Text("Atlas".to_owned()));
    view.insert("rev".to_owned(), Value::Unsigned(3));

    let bytes = encode_view(&view).unwrap();
    let decoded = decode_view(&bytes).unwrap();
    assert_eq!(decoded, view);

    let non_map = encode_canonical(&Value::Array(vec![Value::Unsigned(1)])).unwrap();
    let err = decode_view(&non_map).unwrap_err();
    assert!(!err.class().is_empty());
}
