//! Integration oracle verifying that two `key_envelope::encrypt` calls with
//! identical inputs produce distinct salt/nonce envelopes that both decrypt.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::key_envelope::{decrypt, encrypt};

#[test]
fn repeated_encrypt_produces_distinct_envelopes_for_same_key() {
    let key = [0x19_u8; 32];
    let pass = b"shared-passphrase-1234";
    let env_a = encrypt(pass, &key).expect("encrypt a");
    let env_b = encrypt(pass, &key).expect("encrypt b");

    assert_ne!(env_a, env_b);
    assert_ne!(&env_a[20..36], &env_b[20..36]);
    assert_ne!(&env_a[36..60], &env_b[36..60]);
    assert_eq!(decrypt(pass, &env_a).expect("decrypt a"), key);
    assert_eq!(decrypt(pass, &env_b).expect("decrypt b"), key);
}
