//! Integration oracle verifying that `IdBundleV1::to_bytes` and
//! `IdBundleV1::from_bytes_verified` round-trip empty and populated archives.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::idbundle::IdBundleV1;

#[test]
fn empty_and_populated_bundles_round_trip_verbatim() {
    let empty = IdBundleV1::pack("empty-1", "bob", Vec::new()).expect("pack empty");
    let empty_bytes = empty.to_bytes().expect("serialize empty");
    assert_eq!(
        IdBundleV1::from_bytes_verified(&empty_bytes).expect("verify empty"),
        empty
    );

    let populated = IdBundleV1::pack(
        "pop-1",
        "bob",
        vec![
            (
                String::from("meta/info.json"),
                String::from("application/json"),
                b"{}".to_vec(),
            ),
            (
                String::from("blobs/raw.bin"),
                String::from("application/octet-stream"),
                vec![0, 255, 42],
            ),
        ],
    )
    .expect("pack populated");
    let bytes = populated.to_bytes().expect("serialize populated");
    assert_eq!(
        IdBundleV1::from_bytes_verified(&bytes).expect("verify populated"),
        populated
    );
}
