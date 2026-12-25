#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_import_atproto::car::CarArchive;
use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;

#[test]
fn car_archive_write_and_read_roundtrip() {
    let b1 = Value::Text("root-block".to_string())
        .encode_canonical()
        .unwrap();
    let c1 = Cid::for_bytes(&b1);
    let b2 = Value::Int(99).encode_canonical().unwrap();
    let c2 = Cid::for_bytes(&b2);

    let car_bytes = CarArchive::write(&[c1], &[(c1, b1.clone()), (c2, b2.clone())]).unwrap();
    let archive = CarArchive::read(&car_bytes).unwrap();

    assert_eq!(archive.roots, vec![c1]);
    assert_eq!(archive.blocks.len(), 2);
    assert_eq!(archive.block(&c1), Some(b1.as_slice()));
    assert_eq!(archive.block(&c2), Some(b2.as_slice()));
    assert_eq!(archive.block(&Cid::for_bytes(b"absent")), None);
}

#[test]
fn car_archive_block_map_indexes_all_blocks() {
    let b1 = Value::Bool(true).encode_canonical().unwrap();
    let c1 = Cid::for_bytes(&b1);
    let car_bytes = CarArchive::write(&[c1], &[(c1, b1.clone())]).unwrap();
    let archive = CarArchive::read(&car_bytes).unwrap();

    let map = archive.block_map();
    assert_eq!(map.len(), 1);
    assert_eq!(map.get(&c1).copied(), Some(b1.as_slice()));
}

#[test]
fn car_archive_rejects_empty_and_corrupted_bytes() {
    assert!(CarArchive::read(&[]).is_err());
    assert!(CarArchive::read(&[0xff, 0xff, 0xff]).is_err());
}
