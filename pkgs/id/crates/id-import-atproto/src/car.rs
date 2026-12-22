//! CAR v1 reading (`com.atproto.sync.getRepo` output).
//!
//! Layout: a varint-length-prefixed DAG-CBOR header
//! (`{roots: [CID], version: 1}`), then sections of
//! `varint(len) || cid-bytes || block-bytes` where `len` covers the CID
//! and block together. This reader parses the structure only; whether a
//! block's bytes actually hash to its CID is the ingest step's check
//! ([`crate::repo`]), so a lying CAR is caught there, not assumed away
//! here.

use std::collections::BTreeMap;

use crate::cbor::Value;
use crate::cid::{Cid, read_varint};
use crate::error::{Error, Result};

/// A parsed CAR v1 archive.
#[derive(Debug, Clone)]
pub struct CarArchive {
    /// The header's root CIDs (for a repo CAR: the commit block's CID).
    pub roots: Vec<Cid>,
    /// All blocks, in file order.
    pub blocks: Vec<(Cid, Vec<u8>)>,
}

impl CarArchive {
    /// Parse CAR v1 bytes.
    ///
    /// # Errors
    /// Returns [`Error::Car`] on any structural problem: bad header,
    /// wrong version, truncated or overlong sections.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut pos = 0usize;
        let header_len = read_varint(bytes, &mut pos)
            .map_err(|e| Error::Car(format!("bad header length: {e}")))?;
        let header_len =
            usize::try_from(header_len).map_err(|_| Error::Car("header too long".to_string()))?;
        let header_end = pos
            .checked_add(header_len)
            .ok_or_else(|| Error::Car("header length overflow".to_string()))?;
        let header_bytes = bytes
            .get(pos..header_end)
            .ok_or_else(|| Error::Car("truncated CAR header".to_string()))?;
        let header = Value::decode_exact(header_bytes)
            .map_err(|e| Error::Car(format!("bad CAR header: {e}")))?;
        pos = header_end;

        let version = header
            .get("version")
            .ok_or_else(|| Error::Car("CAR header has no version".to_string()))?
            .as_int()
            .map_err(|e| Error::Car(format!("bad CAR version: {e}")))?;
        if version != 1 {
            return Err(Error::Car(format!("unsupported CAR version {version}")));
        }
        let roots = match header.get("roots") {
            Some(Value::Array(items)) => {
                let mut roots = Vec::with_capacity(items.len());
                for item in items {
                    roots.push(
                        item.as_link()
                            .map_err(|e| Error::Car(format!("bad CAR root: {e}")))?,
                    );
                }
                roots
            }
            _ => return Err(Error::Car("CAR header roots is not an array".to_string())),
        };

        let mut blocks = Vec::new();
        while pos < bytes.len() {
            let section_len = read_varint(bytes, &mut pos)
                .map_err(|e| Error::Car(format!("bad section length: {e}")))?;
            let section_len = usize::try_from(section_len)
                .map_err(|_| Error::Car("section too long".to_string()))?;
            let section_end = pos
                .checked_add(section_len)
                .ok_or_else(|| Error::Car("section length overflow".to_string()))?;
            let section = bytes
                .get(pos..section_end)
                .ok_or_else(|| Error::Car("truncated CAR section".to_string()))?;
            // CAR sections address repository blocks, which are always
            // dag-cbor: the repo reader rejects a raw blob CID here
            // instead of letting it pose as a block address.
            let (cid, cid_len) = Cid::read_from_repo(section)
                .map_err(|e| Error::Car(format!("bad section CID: {e}")))?;
            let block = section
                .get(cid_len..)
                .ok_or_else(|| Error::Car("section shorter than its CID".to_string()))?;
            blocks.push((cid, block.to_vec()));
            pos = section_end;
        }
        Ok(Self { roots, blocks })
    }

    /// Look up one block by CID.
    #[must_use]
    pub fn block(&self, cid: &Cid) -> Option<&[u8]> {
        self.blocks
            .iter()
            .find(|(c, _)| c == cid)
            .map(|(_, b)| b.as_slice())
    }

    /// Number of blocks in the archive.
    #[must_use]
    pub const fn block_count(&self) -> usize {
        self.blocks.len()
    }

    /// True when the archive contains no blocks.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    /// Total payload byte count across all blocks in the archive.
    #[must_use]
    pub fn total_block_bytes(&self) -> usize {
        self.blocks.iter().map(|(_, block)| block.len()).sum()
    }

    /// All blocks as a CID → bytes map (later duplicates win, matching
    /// content-addressing: duplicates with the same CID are the same
    /// block or a forgery the ingest hash check will catch).
    #[must_use]
    pub fn block_map(&self) -> BTreeMap<Cid, &[u8]> {
        self.blocks
            .iter()
            .map(|(cid, block)| (*cid, block.as_slice()))
            .collect()
    }

    /// Serialize blocks back to CAR v1 bytes (used by tests and by any
    /// caller re-exporting a verified repo slice).
    ///
    /// # Errors
    /// Returns [`Error::Car`] if the header cannot be encoded (it always
    /// can for well-formed roots; the error type is shared).
    pub fn write(roots: &[Cid], blocks: &[(Cid, Vec<u8>)]) -> Result<Vec<u8>> {
        let header = Value::Map(vec![
            (
                "roots".to_string(),
                Value::Array(roots.iter().map(|c| Value::Link(*c)).collect()),
            ),
            ("version".to_string(), Value::Int(1)),
        ]);
        let header_bytes = header
            .encode_canonical()
            .map_err(|e| Error::Car(format!("cannot encode CAR header: {e}")))?;
        // Pre-allocate for varint length prefixes (up to 10 bytes each),
        // 36-byte CIDv1 headers, and all block payloads to avoid repeated
        // reallocations on large repo exports.
        let blocks_cap = blocks.iter().fold(0usize, |acc, (_, block)| {
            acc.saturating_add(46).saturating_add(block.len())
        });
        let mut out = Vec::with_capacity(
            10usize
                .saturating_add(header_bytes.len())
                .saturating_add(blocks_cap),
        );
        crate::cid::write_varint(&mut out, header_bytes.len() as u64);
        out.extend_from_slice(&header_bytes);
        for (cid, block) in blocks {
            let cid_bytes = cid.to_bytes();
            crate::cid::write_varint(&mut out, (cid_bytes.len() + block.len()) as u64);
            out.extend_from_slice(&cid_bytes);
            out.extend_from_slice(block);
        }
        Ok(out)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Oracle: a CAR written by [`CarArchive::write`] parses back to the
    /// same roots and blocks.
    #[test]
    fn car_write_read_roundtrip() {
        let a = Cid::for_bytes(b"block a");
        let b = Cid::for_bytes(b"block b");
        let bytes =
            CarArchive::write(&[a], &[(a, b"block a".to_vec()), (b, b"block b".to_vec())]).unwrap();
        let car = CarArchive::read(&bytes).unwrap();
        assert_eq!(car.roots, vec![a]);
        assert_eq!(car.block(&a), Some(b"block a".as_slice()));
        assert_eq!(car.block(&b), Some(b"block b".as_slice()));
        assert_eq!(car.block(&Cid::for_bytes(b"absent")), None);
    }

    /// Oracle: truncated and wrong-version archives are rejected.
    #[test]
    fn car_rejects_truncated_and_wrong_version() {
        let a = Cid::for_bytes(b"block a");
        let bytes = CarArchive::write(&[a], &[(a, b"block a".to_vec())]).unwrap();
        assert!(CarArchive::read(&bytes[..bytes.len() - 2]).is_err());
        assert!(CarArchive::read(&[]).is_err());
        // Header claiming version 2.
        let header = Value::Map(vec![
            ("roots".to_string(), Value::Array(vec![Value::Link(a)])),
            ("version".to_string(), Value::Int(2)),
        ]);
        let header_bytes = header.encode_canonical().unwrap();
        let mut v2 = Vec::new();
        crate::cid::write_varint(&mut v2, header_bytes.len() as u64);
        v2.extend_from_slice(&header_bytes);
        assert!(CarArchive::read(&v2).is_err());
    }

    /// Oracle: empty and populated CAR archives report accurate block
    /// count, emptiness, and total payload bytes after round-tripping.
    #[test]
    fn car_metrics_and_empty_archive_roundtrip() {
        let empty_bytes = CarArchive::write(&[], &[]).unwrap();
        let empty = CarArchive::read(&empty_bytes).unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty.block_count(), 0);
        assert_eq!(empty.total_block_bytes(), 0);

        let a = Cid::for_bytes(b"alpha");
        let b = Cid::for_bytes(b"beta-block");
        let bytes = CarArchive::write(
            &[a],
            &[(a, b"alpha".to_vec()), (b, b"beta-block".to_vec())],
        )
        .unwrap();
        let car = CarArchive::read(&bytes).unwrap();
        assert!(!car.is_empty());
        assert_eq!(car.block_count(), 2);
        assert_eq!(car.total_block_bytes(), b"alpha".len() + b"beta-block".len());
    }

    /// Oracle: `block_map` keeps the later block when a CAR contains
    /// duplicate entries for the same CID.
    #[test]
    fn car_block_map_later_duplicate_wins() {
        let a = Cid::for_bytes(b"canonical");
        let bytes = CarArchive::write(
            &[a],
            &[(a, b"first".to_vec()), (a, b"second".to_vec())],
        )
        .unwrap();
        let car = CarArchive::read(&bytes).unwrap();
        assert_eq!(car.block_count(), 2);
        let map = car.block_map();
        assert_eq!(map.len(), 1);
        assert_eq!(map.get(&a).copied(), Some(b"second".as_slice()));
    }
}
