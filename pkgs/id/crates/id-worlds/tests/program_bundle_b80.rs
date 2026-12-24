#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    AbiDescriptor, BUNDLE_MAGIC, BundleError, ProgramBundle, ProgramSpec, export,
    export_with_changelog, fork, is_portable_category,
};

const PAYLOAD: &[u8] = b"\0asm\x01\0\0\0 batch80 bundle payload";

fn spec(name: &'static str, version: u64) -> ProgramSpec<'static> {
    ProgramSpec {
        name,
        version,
        licence: Some("MIT"),
        description: Some("Batch 80 test program"),
        categories: &["utility"],
        http_fetch_sources: &[],
        level: None,
    }
}

#[test]
fn export_decode_and_fork_preserve_identity_and_lineage() {
    let author = SigningKey::from_bytes(&[21_u8; 32]);
    let b1 =
        export_with_changelog(PAYLOAD.to_vec(), spec("demo", 1), Some("initial"), &author).unwrap();
    let bytes = b1.to_bytes();
    assert!(bytes.starts_with(BUNDLE_MAGIC));

    let decoded = ProgramBundle::decode(&bytes).unwrap();
    assert_eq!(decoded.identity(), b1.identity());
    assert_eq!(decoded.manifest().abi, AbiDescriptor::plaza_v1());
    assert!(decoded.record().describes(&decoded));
    assert!(decoded.record().verify().is_ok());
    assert!(is_portable_category("utility"));

    let forker = SigningKey::from_bytes(&[22_u8; 32]);
    let b2 = fork(
        &decoded,
        b"\0asm\x01\0\0\0 forked".to_vec(),
        spec("demo-fork", 1),
        &forker,
    )
    .unwrap();
    assert_eq!(b2.manifest().parent(), Some(&b1.identity()));
    assert!(!b2.identity().same_channel(&b1.identity()));
}

#[test]
fn rejects_corrupted_payload_or_bad_magic() {
    let err = ProgramBundle::decode(b"not-a-bundle").unwrap_err();
    assert_eq!(err.check(), "framing");

    let author = SigningKey::from_bytes(&[23_u8; 32]);
    let b = export(PAYLOAD.to_vec(), spec("tamper", 1), &author).unwrap();
    let mut raw = b.to_bytes();
    let last = raw.len() - 1;
    raw[last] ^= 0xff;
    let decode_err = ProgramBundle::decode(&raw).unwrap_err();
    assert!(matches!(
        decode_err,
        BundleError::ContentHash { .. } | BundleError::BundleSignature
    ));
}
