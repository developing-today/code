#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_store::bucket_locator::{BucketKey, Fetched, LocatorBook, LocatorError};

#[test]
fn locator_book_isolates_tenants_and_rotates_keys() {
    let mut book = LocatorBook::new();
    book.register_tenant("tenant-a", BucketKey::from_bytes([1u8; 32]))
        .unwrap();
    book.register_tenant("tenant-b", BucketKey::from_bytes([2u8; 32]))
        .unwrap();
    assert_eq!(book.key_epoch("tenant-a").unwrap(), 0);

    let content_id = [9u8; 32];
    let locator = book.put("tenant-a", content_id, b"secret payload").unwrap();
    assert_eq!(book.locator_for("tenant-a", &content_id), Some(&locator));
    assert_eq!(book.resolve("tenant-a", &locator).unwrap(), content_id);

    // Owner decrypts plaintext; co-tenant sees only ciphertext or foreign-locator error.
    match book.fetch("tenant-a", &locator).unwrap() {
        Fetched::Plaintext(bytes) => assert_eq!(bytes, b"secret payload"),
        Fetched::CiphertextOnly(_) => panic!("expected plaintext for owning tenant"),
    }
    assert!(matches!(
        book.resolve("tenant-b", &locator),
        Err(LocatorError::ForeignLocator { .. })
    ));

    let next_epoch = book
        .rotate_key("tenant-a", BucketKey::from_bytes([3u8; 32]))
        .unwrap();
    assert_eq!(next_epoch, 1);
    assert_eq!(book.key_epoch("tenant-a").unwrap(), 1);
    assert!(matches!(
        book.key_epoch("unknown-tenant"),
        Err(LocatorError::UnknownTenant(_))
    ));
}
