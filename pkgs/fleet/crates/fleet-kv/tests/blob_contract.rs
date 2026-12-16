#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::blob::{
    CHUNK, Envelope, KvBlobRefV1, PARTITION_CEILING_START, PROFILE, PUBLISHED, Partition,
    Placement, RAW_ENVELOPE, REF_ENVELOPE, RESIDENT_BUDGET, check_inline, digest,
    effective_threshold, place, valid_digest, valid_label,
};

#[test]
fn blob_constants_digest_and_placement() {
    assert_eq!(PROFILE, "raw-blake3-256");
    assert_eq!(RAW_ENVELOPE, "kv:raw-v1");
    assert_eq!(REF_ENVELOPE, "kv:ref-v1");
    assert_eq!(PUBLISHED, "published");
    assert_eq!(CHUNK, 64 * 1024);
    assert_eq!(RESIDENT_BUDGET, 1 << 20);
    assert_eq!(PARTITION_CEILING_START, 16 * 1024);

    assert!(valid_label("us-central"));
    assert!(!valid_label(""));

    let mut cursor = std::io::Cursor::new(b"fleet-kv-blob-bytes".as_slice());
    let d = digest(&mut cursor).unwrap();
    assert_eq!(d.bytes_len, 19);
    assert!(valid_digest(&d.digest));

    let eff = effective_threshold(1024, Some(512));
    assert_eq!(eff, 512);
    assert!(matches!(place(256, eff, false), Placement::Inline));
    assert!(matches!(place(256, eff, true), Placement::Blob));
    assert!(matches!(place(1024, eff, false), Placement::Blob));
    check_inline(512, 512).unwrap();
    assert!(check_inline(513, 512).is_err());
}

#[test]
fn blob_ref_and_envelope_round_trip() {
    let mut cursor = std::io::Cursor::new(b"hello-blob".as_slice());
    let d = digest(&mut cursor).unwrap();
    let part = Partition::new("us", "hot");
    let other_part = Partition::new("eu", "hot");

    let blob_ref = KvBlobRefV1 {
        digest: d.digest,
        bytes_len: d.bytes_len,
        partition: part.clone(),
        locator: "blobs/hello".to_owned(),
    };
    let encoded = blob_ref.encode();
    let decoded = KvBlobRefV1::decode(&encoded).unwrap();
    assert_eq!(decoded.bytes_len, 10);
    assert_eq!(decoded.locator, "blobs/hello");
    assert!(decoded.resolve_in(&part).is_ok());
    assert!(decoded.resolve_in(&other_part).is_err());

    let env = Envelope::Raw(b"inline".to_vec());
    let (ver, bytes) = env.to_row();
    assert_eq!(ver, RAW_ENVELOPE);
    assert_eq!(env.value_len(), 6);
    let round = Envelope::from_row(ver, &bytes).unwrap();
    assert_eq!(round.value_len(), 6);
}
