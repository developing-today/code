#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{
    AbiDescriptor, BUNDLE_MAGIC, ProgramBundle, ProgramSpec, export, fork, is_portable_category,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

#[test]
fn export_decode_verify_and_fork_lineage() {
    let author = key(1);
    let forker = key(2);
    let payload = b"\0asm\x01\0\0\0bundle-v1".to_vec();

    let bundle = export(
        payload.clone(),
        ProgramSpec {
            name: "counter".into(),
            version: 1,
            licence: Some("MIT"),
            description: Some("Minimal counter"),
            categories: &["game"],
            http_fetch_sources: &[],
            level: None,
        },
        &author,
    )
    .unwrap();

    assert_eq!(bundle.manifest().abi, AbiDescriptor::plaza_v1());
    let wire = bundle.to_bytes();
    assert!(wire.starts_with(BUNDLE_MAGIC));

    let decoded = ProgramBundle::decode(&wire).unwrap();
    assert_eq!(decoded.payload(), payload.as_slice());

    let record = decoded.record();
    assert!(record.describes(&decoded));
    let verified_manifest = record.verify().unwrap();
    assert_eq!(verified_manifest.identity(), decoded.identity());

    let forked = fork(
        &decoded,
        b"\0asm\x01\0\0\0bundle-v2".to_vec(),
        ProgramSpec {
            name: "counter-plus",
            version: 1,
            licence: Some("MIT"),
            description: None,
            categories: &["game"],
            http_fetch_sources: &[],
            level: None,
        },
        &forker,
    )
    .unwrap();

    assert_eq!(forked.manifest().parent(), Some(&decoded.identity()));
    assert!(is_portable_category("game"));
}
