//! Parity and boundary integration tests for Android remote world directory
//! shaping and joined-world blob upload/receipt framing.
//!
//! Refs #1831, #32081, #32029.

use base64::Engine as _;
use id_android_remote::blobs::{
    BlobReceipt, MAX_BLOB_BYTES, blob_hash, blob_put_frame, blob_receipt,
};
use id_android_remote::directory::{HostDirectory, ListedWorld, MAX_LISTED_WORLDS, host_directory};
use serde_json::json;

#[test]
fn host_directory_empty_entries_sets_more_false_and_preserves_default() {
    let dir = host_directory("lobby".to_owned(), Vec::new());
    assert_eq!(dir.default, "lobby");
    assert!(dir.worlds.is_empty());
    assert!(!dir.more);
}

#[test]
fn host_directory_filters_whitespace_only_and_control_char_names() {
    let entries = vec![
        (String::new(), true, 1),
        ("   ".to_owned(), true, 2),
        ("\t".to_owned(), false, 0),
        ("bad\nname".to_owned(), true, 3),
        ("bad\rname".to_owned(), true, 4),
        ("bad\0name".to_owned(), true, 5),
        ("valid".to_owned(), true, 7),
    ];
    let dir = host_directory("valid".to_owned(), entries);
    assert!(dir.more);
    assert_eq!(
        dir.worlds,
        vec![ListedWorld {
            name: "valid".to_owned(),
            open: true,
            presence: 7,
            default: true,
        }]
    );
}

#[test]
fn host_directory_enforces_exact_64_char_name_boundary_with_unicode() {
    let ascii_64 = "a".repeat(64);
    let unicode_64 = "é".repeat(64);
    let ascii_65 = "b".repeat(65);
    let unicode_65 = "é".repeat(65);

    let dir = host_directory(
        unicode_64.clone(),
        vec![
            (ascii_64.clone(), false, 0),
            (unicode_64.clone(), true, 2),
            (ascii_65, true, 1),
            (unicode_65, true, 1),
        ],
    );
    assert!(dir.more);
    assert_eq!(dir.worlds.len(), 2);
    assert_eq!(dir.worlds[0].name, ascii_64);
    assert!(!dir.worlds[0].default);
    assert_eq!(dir.worlds[1].name, unicode_64);
    assert!(dir.worlds[1].default);
}

#[test]
fn host_directory_caps_at_max_listed_worlds_and_preserves_order() {
    let exact: Vec<(String, bool, usize)> = (0..MAX_LISTED_WORLDS)
        .map(|i| (format!("world-{i:03}"), i % 2 == 0, i))
        .collect();
    let exact_dir = host_directory("missing-default".to_owned(), exact);
    assert_eq!(exact_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(!exact_dir.more);
    assert!(exact_dir.worlds.iter().all(|w| !w.default));
    assert_eq!(exact_dir.worlds[0].name, "world-000");
    assert_eq!(
        exact_dir.worlds[MAX_LISTED_WORLDS - 1].name,
        format!("world-{:03}", MAX_LISTED_WORLDS - 1)
    );

    let overflow: Vec<(String, bool, usize)> = (0..=MAX_LISTED_WORLDS)
        .map(|i| (format!("w-{i}"), false, i))
        .collect();
    let overflow_dir = host_directory("w-0".to_owned(), overflow);
    assert_eq!(overflow_dir.worlds.len(), MAX_LISTED_WORLDS);
    assert!(overflow_dir.more);
    assert!(overflow_dir.worlds[0].default);
}

#[test]
fn host_directory_serializes_expected_json_shape() -> anyhow::Result<()> {
    let dir: HostDirectory = host_directory(
        "home".to_owned(),
        vec![("home".to_owned(), true, 4), ("lab".to_owned(), false, 0)],
    );
    let value = serde_json::to_value(&dir)?;
    assert_eq!(
        value,
        json!({
            "default": "home",
            "more": false,
            "worlds": [
                {"name": "home", "open": true, "presence": 4, "default": true},
                {"name": "lab", "open": false, "presence": 0, "default": false}
            ]
        })
    );
    Ok(())
}

#[test]
fn blob_hash_is_deterministic_64_lowercase_hex() {
    let h1 = blob_hash(b"hello world");
    let h2 = blob_hash(b"hello world");
    let h3 = blob_hash(b"hello world!");
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);
    assert_eq!(h1.len(), 64);
    assert!(
        h1.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
}

#[test]
fn blob_put_frame_enforces_size_bounds_and_encodes_base64() -> anyhow::Result<()> {
    assert!(blob_put_frame(b"").is_err());

    let one_byte = blob_put_frame(b"x")?;
    assert_eq!(one_byte["type"], "blob_put");
    assert_eq!(one_byte["hash"], blob_hash(b"x"));
    let encoded = one_byte["data_base64"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("missing data_base64"))?;
    let decoded = base64::engine::general_purpose::STANDARD.decode(encoded)?;
    assert_eq!(decoded, b"x");

    let max_payload = vec![0x5Au8; MAX_BLOB_BYTES];
    let max_frame = blob_put_frame(&max_payload)?;
    assert_eq!(max_frame["type"], "blob_put");
    assert_eq!(max_frame["hash"], blob_hash(&max_payload));

    let too_big = vec![0x5Au8; MAX_BLOB_BYTES + 1];
    match blob_put_frame(&too_big) {
        Ok(_) => anyhow::bail!("expected oversize blob_put_frame to fail"),
        Err(err) => {
            let msg = err.to_string();
            assert!(msg.contains("4096"), "unexpected error: {msg}");
            assert!(msg.contains("4097"), "unexpected error: {msg}");
        }
    }
    Ok(())
}

#[test]
fn blob_receipt_parses_valid_frame_and_rejects_malformed_variants() -> anyhow::Result<()> {
    let valid = json!({
        "type": "blob_stored",
        "hash": blob_hash(b"abc"),
        "size": 3
    });
    let receipt = blob_receipt(&valid)?;
    assert_eq!(
        receipt,
        BlobReceipt {
            hash: blob_hash(b"abc"),
            size: 3,
        }
    );
    let serialized = serde_json::to_value(&receipt)?;
    assert_eq!(serialized["size"], 3);

    let zero = blob_receipt(&json!({"type": "blob_stored", "hash": "00", "size": 0}))?;
    assert_eq!(zero.size, 0);

    for bad in [
        json!({"type": "view", "hash": "ab", "size": 1}),
        json!({"type": "blob_stored", "size": 1}),
        json!({"type": "blob_stored", "hash": 123, "size": 1}),
        json!({"type": "blob_stored", "hash": "ab"}),
        json!({"type": "blob_stored", "hash": "ab", "size": -1}),
        json!({"type": "blob_stored", "hash": "ab", "size": "5"}),
    ] {
        assert!(blob_receipt(&bad).is_err(), "should reject {bad}");
    }
    Ok(())
}
