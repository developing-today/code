//! Small blobs put into a joined world from the Android shell (#32029):
//! the TUI's `blob_put` on the phone.
//!
//! A joined session may store up to 4096 bytes of content in its world's
//! private blob store (shell contract revision 28). The host checks the
//! claimed Iroh content hash against the bytes, then applies the world's
//! `blob.put` capability and its limits, and answers `blob_stored` with
//! the hash and size it computed.
//!
//! - [`blob_put_frame`] builds the frame for a file's bytes: the Iroh
//!   content hash and the base64 body, refused before anything is sent
//!   when the file is empty or larger than [`MAX_BLOB_BYTES`], and checked
//!   against the embedded shell contract.
//! - [`blob_receipt`] reads the host's `blob_stored` reply as the hash and
//!   size the app shows.

use anyhow::{Context, Result, ensure};
use base64::Engine as _;
use serde::Serialize;
use serde_json::{Value, json};

/// Most bytes one `blob_put` carries (shell contract revision 28).
pub const MAX_BLOB_BYTES: usize = 4096;

/// The Iroh content hash of `bytes`, as the lowercase hex the host
/// checks a `blob_put` against.
#[must_use]
pub fn blob_hash(bytes: &[u8]) -> String {
    iroh_blobs::Hash::new(bytes).to_string()
}

/// The `blob_put` frame for `bytes`.
///
/// # Errors
///
/// When `bytes` is empty or longer than [`MAX_BLOB_BYTES`], or the shell
/// contract rejects the frame.
pub fn blob_put_frame(bytes: &[u8]) -> Result<Value> {
    ensure!(!bytes.is_empty(), "the file is empty");
    ensure!(
        bytes.len() <= MAX_BLOB_BYTES,
        "a world blob is at most {MAX_BLOB_BYTES} bytes; this file is {}",
        bytes.len()
    );
    let frame = json!({
        "type": "blob_put",
        "hash": blob_hash(bytes),
        "data_base64": base64::engine::general_purpose::STANDARD.encode(bytes),
    });
    let kind = crate::check_client_frame(&frame)?;
    ensure!(kind == "blob_put", "built a {kind} frame for a blob upload");
    Ok(frame)
}

/// A blob the world stored, as the app shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BlobReceipt {
    /// The host-computed Iroh content hash.
    pub hash: String,
    /// The stored size in bytes.
    pub size: u64,
}

/// Read the host's `blob_stored` reply.
///
/// # Errors
///
/// When the frame is not a `blob_stored` reply with a hash and a size.
pub fn blob_receipt(frame: &Value) -> Result<BlobReceipt> {
    ensure!(
        frame.get("type").and_then(Value::as_str) == Some("blob_stored"),
        "not a blob_stored reply"
    );
    Ok(BlobReceipt {
        hash: frame
            .get("hash")
            .and_then(Value::as_str)
            .context("blob_stored has no hash")?
            .to_owned(),
        size: frame
            .get("size")
            .and_then(Value::as_u64)
            .context("blob_stored has no size")?,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_blob_frame_carries_the_content_hash_and_its_bytes() {
        let frame = blob_put_frame(b"hello").unwrap();
        assert_eq!(frame["type"], "blob_put");
        assert_eq!(frame["hash"], blob_hash(b"hello"));
        assert_eq!(frame["hash"].as_str().unwrap().len(), 64);
        assert_eq!(frame["data_base64"], "aGVsbG8=");
        assert!(blob_put_frame(&[7; MAX_BLOB_BYTES]).is_ok());
    }

    #[test]
    fn an_empty_or_oversize_file_is_refused_before_sending() {
        assert!(blob_put_frame(b"").is_err());
        let error = blob_put_frame(&[0; MAX_BLOB_BYTES + 1]).unwrap_err();
        assert!(error.to_string().contains("4097"), "{error}");
    }

    #[test]
    fn a_receipt_reads_the_hosts_hash_and_size() {
        let frame = json!({"type": "blob_stored", "hash": "ab", "size": 5});
        assert_eq!(
            blob_receipt(&frame).unwrap(),
            BlobReceipt {
                hash: "ab".to_owned(),
                size: 5
            }
        );
        assert!(blob_receipt(&json!({"type": "records"})).is_err());
    }
}
