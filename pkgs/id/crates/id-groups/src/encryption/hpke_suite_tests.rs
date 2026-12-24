//! HPKE ciphersuite pinning and sequence-limit harness (#26480).
//!
//! The history answer (P4.6) is the one place this crate seals with
//! HPKE (RFC 9180). These tests pin the three properties an HPKE
//! integration has to get right, so a change to the vendored suite
//! or to how the answer is sealed fails here rather than in the
//! field:
//!
//! 1. **Suite pinning.** The RFC 9180 appendix A.2.1 vector for
//!    mode Base, DHKEM(X25519, HKDF-SHA256) (kem 0x0020),
//!    HKDF-SHA256 (kdf 0x0001) and ChaCha20Poly1305 (aead 0x0003)
//!    opens through the same `hpke_open` the answer uses. Any other
//!    KEM, KDF, AEAD or mode derives other keys and the vector
//!    fails to open.
//! 2. **Domain separation.** Answers are sealed under the info
//!    string `id/history-answer/v1` and bound to the request as
//!    AAD; a ciphertext opens under neither another info string nor
//!    another request.
//! 3. **Sequence limit.** RFC 9180 section 5.2 caps one context at
//!    `2^96 - 1` messages (`MessageLimitReachedError`). Every seal
//!    here sets up a fresh single-shot context and encrypts at
//!    sequence number 0, so the counter never advances and the limit
//!    is unreachable by construction; the appendix's sequence 1
//!    ciphertext refusing to open through the single-shot path is
//!    the evidence that no message is sealed past sequence 0.

use p2panda_encryption::crypto::hpke::{HpkeCiphertext, hpke_open, hpke_seal};
use p2panda_encryption::crypto::x25519::SecretKey;

use super::scheme::HISTORY_INFO;

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn array32(text: &str) -> [u8; 32] {
    unhex(text).try_into().unwrap()
}

// RFC 9180 appendix A.2.1 (Base setup) and A.2.1.1 (encryptions).
const INFO: &str = "4f6465206f6e2061204772656369616e2055726e";
const PK_RM: &str = "4310ee97d88cc1f088a5576c77ab0cf5c3ac797f3d95139c6c84b5429c59662a";
const SK_RM: &str = "8057991eef8f1f1af18f4a9491d16a1ce333f695d4db8e38da75975c4478e0fb";
const ENC: &str = "1afa08d3dec047a643885163f1180476fa7ddb54c6a8029ea33f95796bf2ac4a";
const PT: &str = "4265617574792069732074727574682c20747275746820626561757479";
const AAD_0: &str = "436f756e742d30";
const CT_0: &str =
    "1c5250d8034ec2b784ba2cfd69dbdb8af406cfe3ff938e131f0def8c8b60b4db21993c62ce81883d2dd1b51a28";
const AAD_1: &str = "436f756e742d31";
const CT_1: &str =
    "6b53c051e4199c518de79594e1c4ab18b96f081549d45ce015be002090bb119e85285337cc95ba5f59992dc98c";

fn receiver() -> SecretKey {
    SecretKey::from_bytes(array32(SK_RM))
}

fn vector(ct: &str) -> HpkeCiphertext {
    HpkeCiphertext {
        kem_output: unhex(ENC),
        ciphertext: unhex(ct),
    }
}

#[test]
fn the_receiver_key_is_x25519() {
    let public = receiver().verifying_key().unwrap();
    assert_eq!(public.as_bytes(), &array32(PK_RM));
}

#[test]
fn the_rfc_9180_chacha20poly1305_vector_opens() {
    let opened = hpke_open(
        &vector(CT_0),
        &receiver(),
        Some(&unhex(INFO)),
        Some(&unhex(AAD_0)),
    );
    assert_eq!(
        opened.unwrap(),
        unhex(PT),
        "suite drifted from the pinned one"
    );
}

#[test]
fn a_tampered_vector_does_not_open() {
    let mut tampered = vector(CT_0);
    if let Some(last) = tampered.ciphertext.last_mut() {
        *last ^= 1;
    }
    assert!(
        hpke_open(
            &tampered,
            &receiver(),
            Some(&unhex(INFO)),
            Some(&unhex(AAD_0))
        )
        .is_err()
    );
    assert!(hpke_open(&vector(CT_0), &receiver(), None, Some(&unhex(AAD_0))).is_err());
}

#[test]
fn nothing_is_sealed_past_sequence_zero() {
    // The sequence-1 ciphertext was sealed under nonce base_nonce ^ 1.
    // The single-shot path only ever uses sequence 0, so it cannot
    // open it, and by the same token never seals with it.
    let opened = hpke_open(
        &vector(CT_1),
        &receiver(),
        Some(&unhex(INFO)),
        Some(&unhex(AAD_1)),
    );
    assert!(opened.is_err());
}

#[test]
fn every_seal_sets_up_a_fresh_context() {
    let secret = SecretKey::from_bytes([7; 32]);
    let public = secret.verifying_key().unwrap();
    let first = hpke_seal(&public, Some(HISTORY_INFO), Some(b"req"), b"same").unwrap();
    let second = hpke_seal(&public, Some(HISTORY_INFO), Some(b"req"), b"same").unwrap();
    assert_ne!(
        first.kem_output, second.kem_output,
        "fresh ephemeral key per seal"
    );
    assert_ne!(first.ciphertext, second.ciphertext);
    assert_eq!(first.kem_output.len(), 32, "X25519 encapsulation");
    assert_eq!(
        first.ciphertext.len(),
        b"same".len() + 16,
        "ChaCha20Poly1305 tag"
    );
    for sealed in [first, second] {
        let opened = hpke_open(&sealed, &secret, Some(HISTORY_INFO), Some(b"req")).unwrap();
        assert_eq!(opened, b"same");
    }
}

#[test]
fn history_answers_are_domain_separated() {
    assert_eq!(HISTORY_INFO, b"id/history-answer/v1");
    let secret = SecretKey::from_bytes([9; 32]);
    let public = secret.verifying_key().unwrap();
    let sealed = hpke_seal(&public, Some(HISTORY_INFO), Some(b"request-a"), b"secrets").unwrap();
    assert!(hpke_open(&sealed, &secret, None, Some(b"request-a")).is_err());
    assert!(
        hpke_open(
            &sealed,
            &secret,
            Some(b"id/history-answer/v2"),
            Some(b"request-a")
        )
        .is_err()
    );
    assert!(hpke_open(&sealed, &secret, Some(HISTORY_INFO), Some(b"request-b")).is_err());
    assert_eq!(
        hpke_open(&sealed, &secret, Some(HISTORY_INFO), Some(b"request-a")).unwrap(),
        b"secrets"
    );
}
