//! Contract tests for `id-android-remote` small-blob upload framing (`blobs`)
//! and public host world directory shaping (`directory`) (Refs #32029, #32081).

use std::error::Error;

use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};
use serde_json::json;

#[test]
fn blob_hash_is_deterministic_64_char_lowercase_hex() {
    let h1 = blob_hash(b"android-shell");
    let h2 = blob_hash(b"android-shell");
    let h3 = blob_hash(b"android-shell!");
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert_eq!(h1.len(), 64);
    assert!(
        h1.chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
}

#[test]
fn blob_put_frame_enforces_min_and_max_byte_bounds() -> Result<(), Box<dyn Error>> {
    assert!(blob_put_frame(b"").is_err());

    let one_byte = blob_put_frame(b"a")?;
    assert_eq!(one_byte["type"], "blob_put");
    assert_eq!(one_byte["hash"], blob_hash(b"a"));
    assert_eq!(one_byte["data_base64"], "YQ==");

    let exact_max = vec![0x5Au8; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&exact_max)?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&exact_max));

    let over_max = vec![0x5Au8; MAX_BLOB_BYTES + 1];
    let err = blob_put_frame(&over_max);
    assert!(err.is_err());
    if let Err(e) = err {
        let msg = format!("{e}");
        assert!(msg.contains("4097"), "unexpected error: {msg}");
    }
    Ok(())
}

#[test]
fn blob_receipt_parses_valid_reply_and_rejects_malformed_frames() -> Result<(), Box<dyn Error>> {
    let hash = blob_hash(b"payload");
    let ok_frame = json!({
        "type": "blob_stored",
        "hash": hash,
        "size": 7u64,
    });
    assert_eq!(
        blob_receipt(&ok_frame)?,
        BlobReceipt {
            hash: blob_hash(b"payload"),
            size: 7,
        }
    );

    let bad_frames = [
        json!({"type": "view", "hash": "aa", "size": 1}),
        json!({"type": "blob_stored", "size": 1}),
        json!({"type": "blob_stored", "hash": 123, "size": 1}),
        json!({"type": "blob_stored", "hash": "aa"}),
        json!({"type": "blob_stored", "hash": "aa", "size": -1}),
        json!({"type": "blob_stored", "hash": "aa", "size": "7"}),
    ];
    for frame in bad_frames {
        assert!(blob_receipt(&frame).is_err(), "expected error for {frame}");
    }
    Ok(())
}

#[test]
fn host_directory_preserves_order_marks_default_and_handles_missing_default() {
    let dir = host_directory(
        "main".to_owned(),
        vec![
            ("alpha".to_owned(), true, 2),
            ("main".to_owned(), false, 0),
            ("beta".to_owned(), true, 5),
        ],
    );
    assert_eq!(
        dir,
        HostDirectory {
            default: "main".to_owned(),
            worlds: vec![
                ListedWorld {
                    name: "alpha".to_owned(),
                    open: true,
                    presence: 2,
                    default: false,
                },
                ListedWorld {
                    name: "main".to_owned(),
                    open: false,
                    presence: 0,
                    default: true,
                },
                ListedWorld {
                    name: "beta".to_owned(),
                    open: true,
                    presence: 5,
                    default: false,
                },
            ],
            more: false,
        }
    );

    let missing_default = host_directory("ghost".to_owned(), vec![("alpha".to_owned(), true, 1)]);
    assert_eq!(missing_default.default, "ghost");
    assert_eq!(missing_default.worlds.len(), 1);
    assert!(!missing_default.worlds[0].default);
    assert!(!missing_default.more);
}

#[test]
fn host_directory_filters_invalid_names_and_caps_at_max_listed_worlds() {
    let exact_64 = "w".repeat(64);
    let too_long_65 = "w".repeat(65);
    let filtered = host_directory(
        exact_64.clone(),
        vec![
            ("".to_owned(), true, 1),
            ("   ".to_owned(), true, 1),
            ("line1\nline2".to_owned(), true, 1),
            ("tab\tname".to_owned(), true, 1),
            (too_long_65, true, 1),
            (exact_64.clone(), true, 4),
        ],
    );
    assert_eq!(filtered.worlds.len(), 1);
    assert_eq!(filtered.worlds[0].name, exact_64);
    assert!(filtered.worlds[0].default);
    assert!(filtered.more);

    let entries: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS + 10)
        .map(|i| (format!("world-{i}"), i % 2 == 0, i))
        .collect();
    let capped = host_directory("world-0".to_owned(), entries);
    assert_eq!(capped.worlds.len(), MAX_LISTED_WORLDS);
    assert_eq!(capped.worlds[0].name, "world-0");
    assert!(capped.worlds[0].default);
    assert!(capped.more);
}
