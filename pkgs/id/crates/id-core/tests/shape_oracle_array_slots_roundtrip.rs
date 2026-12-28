// ABI scope: pure Rust id-core shape oracle test (`id_core::id_shape::{ArrayId, Id, IdShape}`).
// Outside the Wasm32 guest FFI boundaries in `pkgs/id/examples/roc-world/ABI.md`
// (Plaza ABI v1) and `pkgs/id/examples/roc-web-wasm/ABI.md` (Web Wasm ABI v1);
// defines no FFI exports, host shims, or Roc platform bindings.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::id_shape::{ArrayId, Id, IdShape};

#[test]
fn array_id_preserves_null_empty_and_data_slots_in_bytes_and_text() {
    let arr = ArrayId::new(vec![None, Some(Vec::new()), Some(b"slot-data".to_vec())]).unwrap();
    let id = Id::Array(arr);
    assert_eq!(id.shape(), IdShape::Array);

    let from_bytes = Id::parse_bytes(&id.to_bytes()).unwrap();
    assert_eq!(from_bytes, id);

    let text = id.to_text();
    let from_text = Id::parse_text(&text).unwrap();
    assert_eq!(from_text, id);
}
