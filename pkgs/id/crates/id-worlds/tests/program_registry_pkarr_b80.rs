#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_worlds::program_bundle::{ProgramSpec, export};
use id_worlds::program_registry_pkarr::{
    GALLERY_RECORD_LABEL, GalleryPkarrPointer, PKARR_MAX_PACKET_BYTES, check_fetched,
    resolve_pointers, sign_pointers,
};

#[test]
fn encodes_signs_resolves_and_checks_gallery_pkarr_pointers() {
    let author = SigningKey::from_bytes(&[30_u8; 32]);
    let bundle = export(
        b"\0asm\x01\0\0\0 pkarr-demo".to_vec(),
        ProgramSpec {
            name: "pkarr-app",
            version: 4,
            licence: None,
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
    assert_eq!(PKARR_MAX_PACKET_BYTES, 1000);

    let encoded = ptr.encode().unwrap();
    let decoded = GalleryPkarrPointer::decode(&encoded).unwrap();
    assert_eq!(decoded, ptr);

    let ts = 1_795_000_000_000_000_u64;
    let item = sign_pointers(&author, &[ptr.clone()], ts).unwrap();
    let relay_payload = item.to_relay_payload();
    let pubkey = author.verifying_key().to_bytes();
    let (resolved_ts, resolved_ptrs) = resolve_pointers(&pubkey, &relay_payload).unwrap();
    assert_eq!(resolved_ts, ts);
    assert_eq!(resolved_ptrs, vec![ptr.clone()]);

    assert!(check_fetched(&ptr, &bundle).is_ok());
}
