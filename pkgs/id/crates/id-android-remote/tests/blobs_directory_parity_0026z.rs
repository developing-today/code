//! Additive parity tests for `id-android-remote` world blobs (#32029) and
//! host public world directory (#32081) (Refs #1831, Refs #32029, Refs #32081).

use id_android_remote::{
    blobs::{BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt},
    directory::{ListedWorld, MAX_LISTED_WORLDS, host_directory},
};
use serde_json::json;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn blob_hash_and_blob_put_frame_enforce_exact_size_boundaries() -> TestResult {
    let sample = b"android-super-roc-blob";
    let hash_a = blob_hash(sample);
    let hash_b = blob_hash(sample);
    assert_eq!(hash_a, hash_b);
    assert_eq!(hash_a.len(), 64);
    assert!(
        hash_a
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );

    // 1-byte and exact MAX_BLOB_BYTES (4096) payloads succeed.
    let one = blob_put_frame(b"x")?;
    assert_eq!(one["type"], "blob_put");
    assert_eq!(one["hash"], blob_hash(b"x"));
    assert_eq!(one["data_base64"], "eA==");

    let max_payload = vec![0x5au8; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_payload)?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&max_payload));

    // Empty (0 bytes) and MAX_BLOB_BYTES + 1 (4097 bytes) fail closed before send.
    assert!(blob_put_frame(b"").is_err());
    let oversize = vec![0x5au8; MAX_BLOB_BYTES + 1];
    assert!(blob_put_frame(&oversize).is_err());
    Ok(())
}

#[test]
fn blob_receipt_parses_valid_replies_and_rejects_malformed_frames() -> TestResult {
    let valid = json!({
        "type": "blob_stored",
        "hash": blob_hash(b"ok"),
        "size": 2u64,
    });
    let receipt = blob_receipt(&valid)?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: blob_hash(b"ok"),
            size: 2,
        }
    );

    assert!(blob_receipt(&json!({"type": "other", "hash": "ab", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "size": 1})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab"})).is_err());
    assert!(blob_receipt(&json!({"type": "blob_stored", "hash": "ab", "size": -1})).is_err());
    Ok(())
}

#[test]
fn host_directory_filters_invalid_names_counts_unicode_chars_and_caps_list() {
    let exact_64_unicode = "é".repeat(64);
    let over_64_unicode = "é".repeat(65);

    let entries = vec![
        ("   ".to_owned(), true, 1),
        ("bad\r\nworld".to_owned(), true, 2),
        ("tab\tworld".to_owned(), false, 0),
        (over_64_unicode, false, 0),
        (exact_64_unicode.clone(), true, 4),
        ("home".to_owned(), true, 7),
    ];

    let dir = host_directory("home".to_owned(), entries);
    assert_eq!(dir.default, "home");
    assert!(dir.more);
    assert_eq!(
        dir.worlds,
        vec![
            ListedWorld {
                name: exact_64_unicode,
                open: true,
                presence: 4,
                default: false,
            },
            ListedWorld {
                name: "home".to_owned(),
                open: true,
                presence: 7,
                default: true,
            },
        ]
    );

    // Exact MAX_LISTED_WORLDS entries sets more = false; +1 sets more = true.
    let exact_entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i}"), i == 0, i))
        .collect();
    let exact_dir = host_directory("missing-default".to_owned(), exact_entries.clone());
    assert_eq!(exact_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact_dir.more);
    assert!(exact_dir.worlds.iter().all(|w| !w.default));

    let mut overflow_entries = exact_entries;
    overflow_entries.push(("world-overflow".to_owned(), false, 0));
    let overflow_dir = host_directory("world-0".to_owned(), overflow_entries);
    assert_eq!(overflow_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(overflow_dir.more);
    assert!(overflow_dir.worlds[0].default);
}
