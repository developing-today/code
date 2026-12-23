#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_registry::{
    AdmitAuthors, ListQuery, Registry, provenance_conflicts,
};

fn make_bundle(author: &SigningKey, name: &str, version: u64, tag: &[u8]) -> Vec<u8> {
    let mut payload = b"\0asm\x01\0\0\0".to_vec();
    payload.extend_from_slice(tag);
    export(
        payload,
        ProgramSpec {
            name,
            version,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        author,
    )
    .unwrap()
    .to_bytes()
}

#[test]
fn registry_enforces_author_allowlist_and_reloads_from_disk() {
    let allowed = SigningKey::from_bytes(&[15; 32]);
    let outsider = SigningKey::from_bytes(&[16; 32]);
    let dir = tempfile::tempdir().unwrap();

    let mut reg = Registry::open_dir(dir.path(), AdmitAuthors::new([allowed.verifying_key()]))
        .unwrap();
    assert!(reg.is_empty());

    let outsider_bytes = make_bundle(&outsider, "rogue", 1, b"rogue");
    assert!(reg.publish(&outsider_bytes).is_err());

    let ok_bytes = make_bundle(&allowed, "legit", 1, b"legit");
    let rec = reg.publish(&ok_bytes).unwrap();
    assert_eq!(reg.len(), 1);
    assert!(provenance_conflicts(&[rec]).is_empty());

    let reopened = Registry::open_dir(dir.path(), AdmitAuthors::new([allowed.verifying_key()]))
        .unwrap();
    assert_eq!(reopened.list(&ListQuery::default()).len(), 1);
}
