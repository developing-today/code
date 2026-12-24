#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_registry_pkarr::{
    GALLERY_RECORD_LABEL, GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched,
    sign_pointers,
};

#[test]
fn pkarr_pointer_roundtrips_signs_and_verifies_fetched_bundle() {
    let author = SigningKey::from_bytes(&[17; 32]);
    let bundle = export(
        b"\0asm\x01\0\0\0pkarr-demo".to_vec(),
        ProgramSpec {
            name: "beacon",
            version: 3,
            licence: Some("MIT"),
            description: None,
            categories: &[],
            http_fetch_sources: &[],
            level: None,
        },
        &author,
    )
    .unwrap();

    let ptr = GalleryPkarrPointer::from_manifest(bundle.manifest());
    assert_eq!(ptr.identity(), bundle.identity());
    assert_eq!(GALLERY_RECORD_LABEL, "_idg");

    let encoded = ptr.encode().unwrap();
    let decoded = GalleryPkarrPointer::decode(&encoded).unwrap();
    assert_eq!(decoded, ptr);

    let item = sign_pointers(&author, &[ptr.clone()], 1_795_000_000_000_000).unwrap();
    assert!(item.dns_packet.len() <= PKARR_MAX_PACKET_BYTES);

    check_fetched(&ptr, &bundle).unwrap();
}
