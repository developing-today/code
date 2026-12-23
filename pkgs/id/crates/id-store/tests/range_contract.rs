#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::mem::size_of;

use id_store::range::{Id, KEY_LEN, Key};

#[test]
fn range_key_and_id_sizes_match_wire_contract() {
    assert_eq!(KEY_LEN, 72);
    assert_eq!(size_of::<Key>(), 72);
    assert_eq!(size_of::<Id>(), 32);

    let key: Key = [0u8; KEY_LEN];
    let id: Id = [0u8; 32];
    assert_eq!(key.len(), KEY_LEN);
    assert_eq!(id.len(), 32);
}
