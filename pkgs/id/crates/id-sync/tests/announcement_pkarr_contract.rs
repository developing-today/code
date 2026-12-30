//! ABI.md drift audit (2026-12-28T16:21:38Z, base 62812c5e8a4b, Refs #20792, Refs #20785):
//! Pure Rust integration test suite exercising `pkgs/id/crates/id-sync/src/announcement_pkarr.rs`.
//! Contains zero `extern "C"`, `#[no_mangle]`, `roc_fx_*`, or `#[repr(C)]` FFI symbols;
//! no drift against `pkgs/id/examples/roc-world/ABI.md` or `pkgs/id/examples/roc-web-wasm/ABI.md`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::announcement_pkarr::{
    DEFAULT_LIFETIME_SECONDS, MAX_DNS_PACKET_BYTES, PkarrItem, RECORD_LABEL, RECORD_TTL_SECONDS,
    announcement_records, dns_packet, dns_packet_len, max_signed_announcement_bytes, z32_encode,
};

#[test]
fn pkarr_z32_and_dns_packet_roundtrip() {
    assert_eq!(MAX_DNS_PACKET_BYTES, 1_000);
    assert_eq!(RECORD_LABEL, "_ida");
    assert_eq!(RECORD_TTL_SECONDS, 300);
    assert_eq!(DEFAULT_LIFETIME_SECONDS, 3 * 60 * 60);

    let key = [3u8; 32];
    let z32 = z32_encode(&key);
    assert_eq!(z32.len(), 52);

    let payload = b"signed-announcement-bytes";
    let pkt = dns_packet(&key, payload).unwrap();
    assert_eq!(pkt.len(), dns_packet_len(payload.len()));
    assert!(max_signed_announcement_bytes() > 800);

    let records = announcement_records(&pkt, &key).unwrap();
    assert_eq!(records, vec![payload.to_vec()]);
    assert!(dns_packet(&key, &[]).is_err());
}

#[test]
fn pkarr_item_sign_payload_and_verify_roundtrip() {
    let key = SigningKey::from_bytes(&[9u8; 32]);
    let world_id = key.verifying_key().to_bytes();
    let ann = Announcement {
        world_id,
        name: "Pkarr World".to_owned(),
        description: "DNS backed".to_owned(),
        subject: Subject::Program {
            content_hash: [4u8; 32],
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: 10_000,
        expires_at: 20_000,
        seq: 1,
        facts_hash: None,
    };
    let signed = SignedAnnouncement::sign(&key, ann).unwrap();
    let item = PkarrItem::sign(&key, &signed).unwrap();
    assert!(item.verify(&world_id).is_ok());

    let wire = item.to_relay_payload();
    let parsed = PkarrItem::from_relay_payload(&wire).unwrap();
    assert_eq!(parsed, item);
}
