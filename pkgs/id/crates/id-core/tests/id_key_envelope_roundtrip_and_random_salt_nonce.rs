#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::key_envelope::{MIN_PASSPHRASE_BYTES, decrypt, encrypt};

#[test]
fn encrypt_and_decrypt_roundtrip_with_distinct_random_salt_and_nonce() {
    assert_eq!(MIN_PASSPHRASE_BYTES, 8);
    let key = [0x42u8; 32];
    let pass = b"passphrase-one";

    let env1 = encrypt(pass, &key).unwrap();
    let env2 = encrypt(pass, &key).unwrap();

    assert_eq!(env1.len(), 108);
    assert_eq!(env2.len(), 108);
    assert_eq!(&env1[..5], b"IDKEY");
    assert_eq!(&env1[5..8], &[1, 1, 1]);
    assert_ne!(env1, env2);

    assert_eq!(decrypt(pass, &env1).unwrap(), key);
    assert_eq!(decrypt(pass, &env2).unwrap(), key);
}
