#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_registry::{
    AdmitAll, AdmitAuthors, ListQuery, Registry, RegistryError, provenance_conflicts,
    sign_unpublish,
};

fn build(author: &SigningKey, name: &'static str, version: u64, payload: &[u8]) -> Vec<u8> {
    export(
        payload.to_vec(),
        ProgramSpec {
            name,
            version,
            licence: None,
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
fn enforces_author_admission_and_provenance_uniqueness() {
    let allowed = SigningKey::from_bytes(&[27_u8; 32]);
    let stranger = SigningKey::from_bytes(&[28_u8; 32]);
    let mut reg = Registry::in_memory(AdmitAuthors::new([allowed.verifying_key()]));

    let stranger_bytes = build(&stranger, "app", 1, b"\0asm\x01\0\0\0 s1");
    let err = reg.publish(&stranger_bytes).unwrap_err();
    assert!(matches!(err, RegistryError::NotAdmitted(_)));
    assert_eq!(err.code(), "not_admitted");

    let v1a = build(&allowed, "app", 1, b"\0asm\x01\0\0\0 a1");
    let rec1 = reg.publish(&v1a).unwrap();
    let m1 = rec1.verify().unwrap();
    assert_eq!(reg.len(), 1);
    assert!(reg.fetch(&m1.content_hash).is_some());

    // Publishing a different payload under the same (author, name, version) triggers ProvenanceViolation.
    let v1b = build(&allowed, "app", 1, b"\0asm\x01\0\0\0 a2");
    let conflict = reg.publish(&v1b).unwrap_err();
    assert!(matches!(
        conflict,
        RegistryError::ProvenanceViolation { .. }
    ));

    // Unpublish with valid author signature prevents republishing the withdrawn hash.
    let sig = sign_unpublish(&m1.content_hash, &allowed);
    reg.unpublish(&m1.content_hash, &sig).unwrap();
    assert!(reg.is_empty());
    assert!(matches!(
        reg.publish(&v1a),
        Err(RegistryError::Withdrawn(_))
    ));
}

#[test]
fn detects_provenance_conflicts_across_records() {
    let author = SigningKey::from_bytes(&[29_u8; 32]);
    let mut r1 = Registry::in_memory(AdmitAll);
    let mut r2 = Registry::in_memory(AdmitAll);
    let a = r1
        .publish(&build(&author, "dup", 2, b"\0asm\x01\0\0\0 x"))
        .unwrap();
    let b = r2
        .publish(&build(&author, "dup", 2, b"\0asm\x01\0\0\0 y"))
        .unwrap();
    let conflicts = provenance_conflicts(&[a, b]);
    assert_eq!(conflicts.len(), 1);
    assert_eq!(
        r1.list(&ListQuery {
            author: None,
            name: Some("dup".to_owned())
        })
        .len(),
        1
    );
}
