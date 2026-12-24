#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_store::event_types::{Chain, FILE_NAME, StoreError, be_u64, corrupt, hash_of, seq_num};
use p2panda_core::Hash;

#[test]
fn chain_encode_decode_roundtrips_empty_and_populated() {
    assert_eq!(FILE_NAME, "events.redb");

    let empty = Chain::default();
    let encoded = empty.encode();
    assert_eq!(Chain::decode(&encoded).unwrap(), empty);

    let populated = Chain {
        next_seq: 42,
        head: Some(Hash::digest(b"head-event")),
        frozen: true,
    };
    let encoded_pop = populated.encode();
    assert_eq!(Chain::decode(&encoded_pop).unwrap(), populated);
}

#[test]
fn chain_decode_and_helpers_reject_corrupt_inputs() {
    assert!(matches!(
        Chain::decode(&[0u8; 10]),
        Err(StoreError::Corrupt(_))
    ));

    let mut bad_flag = Chain::default().encode();
    bad_flag[40] = 2;
    assert!(matches!(
        Chain::decode(&bad_flag),
        Err(StoreError::Corrupt(_))
    ));

    assert_eq!(be_u64(&[0, 0, 0, 0, 0, 0, 0, 9]).unwrap(), 9);
    assert!(matches!(be_u64(&[1, 2, 3]), Err(StoreError::Corrupt(_))));
    assert_eq!(seq_num(7).unwrap(), 7);

    let digest = Hash::digest(b"abc");
    assert_eq!(hash_of(digest.as_bytes()).unwrap(), digest);
    assert!(matches!(hash_of(&[0u8; 4]), Err(StoreError::Corrupt(_))));
    assert!(matches!(corrupt("bad"), StoreError::Corrupt(_)));
}
