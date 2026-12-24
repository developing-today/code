//! Audit oracle for password-derived secrets in the ID core.
//!
//! The reviewed production paths are OPAQUE account passwords and the local
//! identity-key envelope. OPAQUE delegates its password KSF to Argon2id; the
//! envelope uses Argon2id directly. Neither path uses HKDF as a password hash.

const KEY_ENVELOPE_SOURCE: &str = include_str!("../src/key_envelope.rs");
const OPAQUE_LOGIN_SOURCE: &str = include_str!("../src/opaque_login.rs");

#[test]
fn key_envelope_passphrase_kdf_is_argon2id() {
    // Oracle: the two production derivations (write and read) both construct
    // RustCrypto Argon2id v=19 and feed the passphrase to that KDF.
    let argon2id_constructions = KEY_ENVELOPE_SOURCE
        .matches("Argon2::new(Algorithm::Argon2id, Version::V0x13, params)")
        .count();
    assert_eq!(argon2id_constructions, 2);
    assert_eq!(
        KEY_ENVELOPE_SOURCE
            .matches(".hash_password_into(passphrase,")
            .count(),
        2
    );
    assert!(KEY_ENVELOPE_SOURCE.contains("const KDF_ARGON2ID: u8 = 1;"));
    assert!(!KEY_ENVELOPE_SOURCE.contains("Hkdf"));
}

#[test]
fn opaque_account_password_uses_argon2id_ksf() {
    // Oracle: opaque-ke 4.0.1's `argon2` KSF is Argon2id (the suite docs
    // name the algorithm), and this suite binds it as the password KSF.
    assert!(OPAQUE_LOGIN_SOURCE.contains("Argon2id (default parameters)"));
    assert!(OPAQUE_LOGIN_SOURCE.contains("type Ksf = opaque_ke::argon2::Argon2<'static>;"));
    assert!(!OPAQUE_LOGIN_SOURCE.contains("Hkdf"));
}
