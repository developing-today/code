#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::seed_phrase::{decode, decode_key, encode, encode_key};

#[test]
fn encodes_and_decodes_16_and_32_byte_keys_round_trip() {
    let entropy16 = [0x11u8; 16];
    let phrase16 = encode(&entropy16).unwrap();
    assert_eq!(decode(&phrase16).unwrap().as_slice(), &entropy16);

    let key32 = [0x5au8; 32];
    let phrase32 = encode_key(&key32).unwrap();
    assert_eq!(*decode_key(&phrase32).unwrap(), key32);
}

#[test]
fn rejects_invalid_entropy_length_and_corrupted_phrase() {
    assert!(encode(&[1u8; 7]).is_err());
    assert!(decode("not a valid mnemonic phrase at all").is_err());
    assert!(decode_key("abandon abandon abandon").is_err());
}
