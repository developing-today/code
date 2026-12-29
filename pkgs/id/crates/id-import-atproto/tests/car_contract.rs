#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_import_atproto::car::CarArchive;
use id_import_atproto::cid::Cid;

#[test]
fn car_archive_write_and_read_preserves_roots_and_blocks() {
    let b1 = b"first-block-bytes".to_vec();
    let b2 = b"second-block-bytes".to_vec();
    let c1 = Cid::for_bytes(&b1);
    let c2 = Cid::for_bytes(&b2);

    let archive_bytes = CarArchive::write(&[c1], &[(c1, b1.clone()), (c2, b2.clone())]).unwrap();
    let parsed = CarArchive::read(&archive_bytes).unwrap();

    assert_eq!(parsed.roots, vec![c1]);
    assert_eq!(parsed.block(&c1), Some(b1.as_slice()));
    assert_eq!(parsed.block(&c2), Some(b2.as_slice()));
    assert_eq!(parsed.block(&Cid::for_bytes(b"missing")), None);

    let map = parsed.block_map();
    assert_eq!(map.len(), 2);
    assert_eq!(map.get(&c2).copied(), Some(b2.as_slice()));
}

#[test]
fn car_archive_read_rejects_empty_and_truncated_bytes() {
    assert!(CarArchive::read(&[]).is_err());
    assert!(CarArchive::read(&[0x05, 0x01, 0x02]).is_err());
}
