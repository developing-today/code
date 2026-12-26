//! Reading a central value under its row envelope (code#13318, design §9,
//! §11, D011, D015).
//!
//! A `kv:raw-v1` head's bytes are the value. A `kv:ref-v1` head holds a
//! published blob reference: the reader asks the trusted door for a
//! short-lived read capability minted from the key's live reference and
//! streams the bytes it names, which this client verifies against the
//! reference's length and digest before it reports success. An envelope
//! this client does not know is refused, never read as bytes.

use std::io::{Read, Write};

use crate::blob::{self, BlobError, Envelope, KvBlobRefV1};
use crate::central::{self, Address, CentralError};

/// The read side of the blob door: opens the published bytes of the blob
/// `reference` names, where `reference` is `address`'s live head. The
/// stream is checked by the caller; an implementation only fetches.
pub trait BlobReader {
    fn open(&self, address: &Address, reference: &KvBlobRefV1) -> central::Result<Box<dyn Read>>;
}

/// The read side of the blob door for an archive reference (#18773):
/// opens the published bytes of the blob `reference` names, where
/// `reference` comes from a survival-archive row, not a key's live
/// head. The door mints the capability only under the archive row's
/// own scope: `address` is built from the row's `blob_scope_id` and
/// `blob_registry_id` and its namespace, and the door derives the
/// reference from that row — holding a digest is not enough. The
/// stream is checked by the caller against the reference, exactly as
/// for a live head.
pub trait ArchiveBlobReader {
    fn open_archive(
        &self,
        address: &Address,
        reference: &KvBlobRefV1,
    ) -> central::Result<Box<dyn Read>>;
}

/// Why a central value could not be read.
#[derive(Debug)]
pub enum ValueError {
    Central(CentralError),
    Blob(BlobError),
}

impl From<CentralError> for ValueError {
    fn from(error: CentralError) -> Self {
        Self::Central(error)
    }
}

impl From<BlobError> for ValueError {
    fn from(error: BlobError) -> Self {
        Self::Blob(error)
    }
}

/// Writes the value a stored head stands for to `out` and returns its
/// length: inline bytes as they are, a blob reference through `blobs`,
/// verified. With no blob reader a reference is refused as
/// `central_not_configured`. On a verification failure some bytes may
/// already be in `out`; the caller reports the refusal and the reader
/// discards them.
pub fn write_value(
    envelope: &str,
    stored: &[u8],
    address: &Address,
    blobs: Option<&dyn BlobReader>,
    out: &mut dyn Write,
) -> Result<u64, ValueError> {
    match Envelope::from_row(envelope, stored)? {
        Envelope::Raw(bytes) => {
            out.write_all(&bytes).map_err(BlobError::Io)?;
            Ok(bytes.len() as u64)
        }
        Envelope::Ref(reference) => {
            if reference.locator.trim().is_empty()
                || reference.locator.chars().any(char::is_control)
                || reference.locator.contains("..")
            {
                return Err(BlobError::MalformedRef("locator").into());
            }
            let blobs = blobs.ok_or_else(|| {
                CentralError::NotConfigured(
                    "this value is a blob; reading it needs the blob door beside FLEET_KV_URL"
                        .into(),
                )
            })?;
            let mut stream = blobs.open(address, &reference)?;
            Ok(blob::verify_copy(&reference, &mut stream, out)?)
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::blob::{Partition, RAW_ENVELOPE, REF_ENVELOPE};

    struct Fixed(Vec<u8>);

    impl BlobReader for Fixed {
        fn open(
            &self,
            _address: &Address,
            _reference: &KvBlobRefV1,
        ) -> central::Result<Box<dyn Read>> {
            Ok(Box::new(std::io::Cursor::new(self.0.clone())))
        }
    }

    fn reference(bytes: &[u8]) -> KvBlobRefV1 {
        KvBlobRefV1 {
            digest: blake3::hash(bytes).to_hex().to_string(),
            bytes_len: bytes.len() as u64,
            partition: Partition::new("eu", "standard"),
            locator: "r2:kv/blobs/eu/standard/x".to_string(),
        }
    }

    fn address() -> Address {
        Address::new("shared:team", "status", "big")
    }

    #[test]
    fn raw_values_are_their_bytes_and_references_are_read_and_verified() {
        let mut out = Vec::new();
        let len = write_value(RAW_ENVELOPE, b"inline", &address(), None, &mut out).unwrap();
        assert_eq!((len, out.as_slice()), (6, &b"inline"[..]));

        let bytes = b"the blob's own bytes".to_vec();
        let encoded = reference(&bytes).encode();
        let door = Fixed(bytes.clone());
        let mut out = Vec::new();
        let len = write_value(REF_ENVELOPE, &encoded, &address(), Some(&door), &mut out).unwrap();
        assert_eq!(len, bytes.len() as u64);
        assert_eq!(out, bytes);
    }

    #[test]
    fn a_reference_is_never_read_as_bytes() {
        let encoded = reference(b"x").encode();
        // No blob door: refused, nothing written.
        let mut out = Vec::new();
        let error = write_value(REF_ENVELOPE, &encoded, &address(), None, &mut out).unwrap_err();
        assert!(
            matches!(error, ValueError::Central(CentralError::NotConfigured(_))),
            "{error:?}"
        );
        assert!(out.is_empty());
        // Bytes that differ from the reference are refused.
        let liar = Fixed(b"y".to_vec());
        let error = write_value(
            REF_ENVELOPE,
            &encoded,
            &address(),
            Some(&liar),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(
            matches!(error, ValueError::Blob(BlobError::DigestMismatch { .. })),
            "{error:?}"
        );
        let short = Fixed(Vec::new());
        let error = write_value(
            REF_ENVELOPE,
            &encoded,
            &address(),
            Some(&short),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(
            matches!(error, ValueError::Blob(BlobError::LengthMismatch { .. })),
            "{error:?}"
        );
        // An envelope this client does not know.
        let error = write_value("kv:list-v9", b"x", &address(), None, &mut Vec::new()).unwrap_err();
        assert!(
            matches!(error, ValueError::Blob(BlobError::UnknownEnvelope(_))),
            "{error:?}"
        );
    }

    #[test]
    fn oversized_blob_stream_fails_with_length_mismatch() {
        let bytes = b"expected-payload";
        let encoded = reference(bytes).encode();
        let mut extended = bytes.to_vec();
        extended.push(b'!');
        let door = Fixed(extended);
        let err = write_value(
            REF_ENVELOPE,
            &encoded,
            &address(),
            Some(&door),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(
            matches!(err, ValueError::Blob(BlobError::LengthMismatch { .. })),
            "{err:?}"
        );
    }

    #[test]
    fn malformed_envelope_and_unsafe_locator_fail_before_opening_blob_door() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CountingDoor(AtomicUsize);
        impl BlobReader for CountingDoor {
            fn open(
                &self,
                _address: &Address,
                _reference: &KvBlobRefV1,
            ) -> central::Result<Box<dyn Read>> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(std::io::Cursor::new(Vec::new())))
            }
        }

        let door = CountingDoor(AtomicUsize::new(0));
        let err = write_value(
            REF_ENVELOPE,
            b"not-a-valid-ref",
            &address(),
            Some(&door),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(matches!(err, ValueError::Blob(BlobError::MalformedRef(_))));

        // The traversal locator survives encoding and is rejected by the
        // locator check itself.
        let mut bad_ref = reference(b"ok");
        bad_ref.locator = "r2:kv/../escape".to_string();
        let encoded = bad_ref.encode();
        let err = write_value(
            REF_ENVELOPE,
            &encoded,
            &address(),
            Some(&door),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(
            matches!(err, ValueError::Blob(BlobError::MalformedRef("locator"))),
            "expected MalformedRef(locator) for traversal locator, got {err:?}"
        );
        // Control characters corrupt the reference encoding, so those
        // locators are rejected as malformed references at decode time;
        // either way the rejection lands before the blob door opens.
        for bad_locator in ["r2:kv/line\ninjected", "r2:kv/nul\0byte"] {
            let mut bad_ref = reference(b"ok");
            bad_ref.locator = bad_locator.to_string();
            let encoded = bad_ref.encode();
            let err = write_value(
                REF_ENVELOPE,
                &encoded,
                &address(),
                Some(&door),
                &mut Vec::new(),
            )
            .unwrap_err();
            assert!(
                matches!(err, ValueError::Blob(BlobError::MalformedRef(_))),
                "expected MalformedRef for {bad_locator:?}, got {err:?}"
            );
        }
        assert_eq!(door.0.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn empty_blob_reference_verifies_empty_stream_and_rejects_nonempty_stream() {
        let encoded = reference(b"").encode();
        let empty_door = Fixed(Vec::new());
        let mut out = Vec::new();
        let len = write_value(
            REF_ENVELOPE,
            &encoded,
            &address(),
            Some(&empty_door),
            &mut out,
        )
        .unwrap();
        assert_eq!((len, out.len()), (0, 0));

        let extra_door = Fixed(b"unexpected".to_vec());
        let err = write_value(
            REF_ENVELOPE,
            &encoded,
            &address(),
            Some(&extra_door),
            &mut Vec::new(),
        )
        .unwrap_err();
        assert!(matches!(
            err,
            ValueError::Blob(BlobError::LengthMismatch { .. })
        ));
    }
}
