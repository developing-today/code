//! Parquet snapshot export per namespace (IDEA-0495).
//!
//! A namespace can emit its current records as one Parquet file: one
//! row per record key, with the BLAKE3 digest and length of the record
//! value, the journal sequence that last wrote it, and the journal head
//! the snapshot was taken at. The file is for export and measurement
//! only. It is never a write path: nothing reads a snapshot back into a
//! store.
//!
//! Every snapshot is rebuildable from the journal. [`verify_rebuild`]
//! takes the rows a journal replay produces at the snapshot's head and
//! refuses the snapshot unless they match exactly, and the bytes hash to
//! the digest recorded at export.
//!
//! Export is deterministic: rows are sorted by key and the writer
//! properties are pinned (no `created_by`, uncompressed, plain encoding,
//! no dictionary), so the same records at the same head give the same
//! bytes, the convention of [`crate::vfs_snapshot`].

use std::collections::BTreeMap;
use std::sync::Arc;

use arrow_array::{Array, ArrayRef, Int64Array, RecordBatch, StringArray};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::arrow_writer::ArrowWriter;
use parquet::basic::{Compression, Encoding};
use parquet::file::properties::WriterProperties;

const COLUMNS: [&str; 6] = [
    "namespace",
    "key",
    "value_digest",
    "value_len",
    "last_seq",
    "journal_head",
];

/// One record of a namespace, as a snapshot row.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SnapshotRecord {
    /// The record key.
    pub key: String,
    /// Lowercase hex BLAKE3 of the record value.
    pub value_digest: String,
    /// The value's length in bytes.
    pub value_len: u64,
    /// The journal sequence that last wrote the record.
    pub last_seq: u64,
}

impl SnapshotRecord {
    /// The row for `key` holding `value`, last written at `last_seq`.
    #[must_use]
    pub fn of(key: impl Into<String>, value: &[u8], last_seq: u64) -> Self {
        Self {
            key: key.into(),
            value_digest: blake3::hash(value).to_hex().to_string(),
            value_len: u64::try_from(value.len()).unwrap_or(u64::MAX),
            last_seq,
        }
    }
}

/// An exported snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamespaceSnapshot {
    /// The namespace.
    pub namespace: String,
    /// The journal head the snapshot was taken at.
    pub journal_head: u64,
    /// The rows written.
    pub rows: usize,
    /// `blake3:` and the hex BLAKE3 of the file's bytes.
    pub digest: String,
    /// The Parquet file.
    pub bytes: Vec<u8>,
}

/// What a snapshot file holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotContents {
    /// The namespace.
    pub namespace: String,
    /// The journal head.
    pub journal_head: u64,
    /// The rows, in key order.
    pub records: Vec<SnapshotRecord>,
}

/// Why a snapshot could not be exported, read or verified.
#[derive(Debug, thiserror::Error)]
pub enum NamespaceSnapshotError {
    /// Two rows share a key.
    #[error("record key {0} appears twice")]
    DuplicateKey(String),
    /// A row was written after the head the snapshot claims.
    #[error("record {key} was written at {last_seq}, after the snapshot head {journal_head}")]
    AfterHead {
        /// The record key.
        key: String,
        /// The sequence that wrote it.
        last_seq: u64,
        /// The snapshot's head.
        journal_head: u64,
    },
    /// A number does not fit a Parquet INT64 column.
    #[error("{0} does not fit a signed 64-bit column")]
    TooLarge(&'static str),
    /// The file is not a namespace snapshot.
    #[error("not a namespace snapshot: {0}")]
    Shape(String),
    /// The bytes do not hash to the recorded digest.
    #[error("snapshot digest mismatch: bytes hash to {actual}, recorded {expected}")]
    DigestMismatch {
        /// The digest of the bytes.
        actual: String,
        /// The digest recorded at export.
        expected: String,
    },
    /// A journal replay at the snapshot's head gives other rows.
    #[error("snapshot does not match the journal rebuild at head {journal_head}")]
    RebuildMismatch {
        /// The snapshot's head.
        journal_head: u64,
    },
    /// A Parquet or Arrow error.
    #[error("parquet: {0}")]
    Parquet(String),
}

impl From<parquet::errors::ParquetError> for NamespaceSnapshotError {
    fn from(error: parquet::errors::ParquetError) -> Self {
        Self::Parquet(error.to_string())
    }
}

impl From<arrow_schema::ArrowError> for NamespaceSnapshotError {
    fn from(error: arrow_schema::ArrowError) -> Self {
        Self::Parquet(error.to_string())
    }
}

/// `blake3:` and the hex BLAKE3 of `bytes`.
#[must_use]
pub fn snapshot_digest(bytes: &[u8]) -> String {
    format!("blake3:{}", blake3::hash(bytes).to_hex())
}

fn int(value: u64, what: &'static str) -> Result<i64, NamespaceSnapshotError> {
    i64::try_from(value).map_err(|_error| NamespaceSnapshotError::TooLarge(what))
}

fn schema() -> Schema {
    Schema::new(vec![
        Field::new("namespace", DataType::Utf8, false),
        Field::new("key", DataType::Utf8, false),
        Field::new("value_digest", DataType::Utf8, false),
        Field::new("value_len", DataType::Int64, false),
        Field::new("last_seq", DataType::Int64, false),
        Field::new("journal_head", DataType::Int64, false),
    ])
}

/// Export `records` of `namespace` at `journal_head`.
///
/// # Errors
///
/// [`NamespaceSnapshotError`] for a repeated key, a record written after
/// `journal_head`, a number too large for INT64, or a writer error.
pub fn export(
    namespace: &str,
    journal_head: u64,
    records: &[SnapshotRecord],
) -> Result<NamespaceSnapshot, NamespaceSnapshotError> {
    let mut sorted = records.to_vec();
    sorted.sort();
    for pair in sorted.windows(2) {
        if pair[0].key == pair[1].key {
            return Err(NamespaceSnapshotError::DuplicateKey(pair[0].key.clone()));
        }
    }
    if let Some(late) = sorted.iter().find(|record| record.last_seq > journal_head) {
        return Err(NamespaceSnapshotError::AfterHead {
            key: late.key.clone(),
            last_seq: late.last_seq,
            journal_head,
        });
    }
    let head = int(journal_head, "journal_head")?;
    let lens = sorted
        .iter()
        .map(|record| int(record.value_len, "value_len"))
        .collect::<Result<Vec<_>, _>>()?;
    let seqs = sorted
        .iter()
        .map(|record| int(record.last_seq, "last_seq"))
        .collect::<Result<Vec<_>, _>>()?;
    let columns: Vec<ArrayRef> = vec![
        Arc::new(StringArray::from(vec![namespace; sorted.len()])),
        Arc::new(StringArray::from_iter_values(
            sorted.iter().map(|r| r.key.as_str()),
        )),
        Arc::new(StringArray::from_iter_values(
            sorted.iter().map(|r| r.value_digest.as_str()),
        )),
        Arc::new(Int64Array::from(lens)),
        Arc::new(Int64Array::from(seqs)),
        Arc::new(Int64Array::from(vec![head; sorted.len()])),
    ];
    let batch = RecordBatch::try_new(Arc::new(schema()), columns)?;
    let properties = WriterProperties::builder()
        .set_created_by(String::new())
        .set_compression(Compression::UNCOMPRESSED)
        .set_encoding(Encoding::PLAIN)
        .set_dictionary_enabled(false)
        .build();
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new(&mut bytes, batch.schema(), Some(properties))?;
    writer.write(&batch)?;
    writer.close()?;
    Ok(NamespaceSnapshot {
        namespace: namespace.to_owned(),
        journal_head,
        rows: sorted.len(),
        digest: snapshot_digest(&bytes),
        bytes,
    })
}

fn strings(batch: &RecordBatch, index: usize) -> Result<&StringArray, NamespaceSnapshotError> {
    let array = batch
        .column(index)
        .as_any()
        .downcast_ref::<StringArray>()
        .ok_or_else(|| NamespaceSnapshotError::Shape(format!("{} is not UTF-8", COLUMNS[index])))?;
    if array.null_count() > 0 {
        return Err(NamespaceSnapshotError::Shape(format!(
            "{} has NULLs",
            COLUMNS[index]
        )));
    }
    Ok(array)
}

fn ints(batch: &RecordBatch, index: usize) -> Result<&Int64Array, NamespaceSnapshotError> {
    let array = batch
        .column(index)
        .as_any()
        .downcast_ref::<Int64Array>()
        .ok_or_else(|| NamespaceSnapshotError::Shape(format!("{} is not INT64", COLUMNS[index])))?;
    if array.null_count() > 0 {
        return Err(NamespaceSnapshotError::Shape(format!(
            "{} has NULLs",
            COLUMNS[index]
        )));
    }
    Ok(array)
}

fn unsigned(value: i64, what: &str) -> Result<u64, NamespaceSnapshotError> {
    u64::try_from(value)
        .map_err(|_error| NamespaceSnapshotError::Shape(format!("{what} is negative")))
}

/// Read a snapshot file back. An empty file has no rows and so names no
/// namespace or head; it reads as `None`.
///
/// # Errors
///
/// [`NamespaceSnapshotError::Shape`] when the file is not a namespace
/// snapshot, or names more than one namespace or head.
pub fn read(bytes: &[u8]) -> Result<Option<SnapshotContents>, NamespaceSnapshotError> {
    let builder = ParquetRecordBatchReaderBuilder::try_new(bytes::Bytes::copy_from_slice(bytes))?;
    let names: Vec<String> = builder
        .schema()
        .fields()
        .iter()
        .map(|field| field.name().clone())
        .collect();
    if names != COLUMNS {
        return Err(NamespaceSnapshotError::Shape(format!("columns {names:?}")));
    }
    let mut scope: Option<(String, u64)> = None;
    let mut records = Vec::new();
    for batch in builder.build()? {
        let batch = batch?;
        let (namespaces, keys, digests) = (
            strings(&batch, 0)?,
            strings(&batch, 1)?,
            strings(&batch, 2)?,
        );
        let (lens, seqs, heads) = (ints(&batch, 3)?, ints(&batch, 4)?, ints(&batch, 5)?);
        for row in 0..batch.num_rows() {
            let this = (
                namespaces.value(row).to_owned(),
                unsigned(heads.value(row), "journal_head")?,
            );
            match &scope {
                None => scope = Some(this),
                Some(held) if *held != this => {
                    return Err(NamespaceSnapshotError::Shape(
                        "rows name more than one namespace or head".to_owned(),
                    ));
                }
                Some(_) => {}
            }
            records.push(SnapshotRecord {
                key: keys.value(row).to_owned(),
                value_digest: digests.value(row).to_owned(),
                value_len: unsigned(lens.value(row), "value_len")?,
                last_seq: unsigned(seqs.value(row), "last_seq")?,
            });
        }
    }
    Ok(scope.map(|(namespace, journal_head)| SnapshotContents {
        namespace,
        journal_head,
        records,
    }))
}

/// Verify `snapshot` against `expected_digest` and the rows a journal
/// replay of `namespace` gives at the snapshot's head.
///
/// # Errors
///
/// [`NamespaceSnapshotError::DigestMismatch`] when the bytes changed,
/// [`NamespaceSnapshotError::RebuildMismatch`] when the replay differs.
pub fn verify_rebuild(
    snapshot: &[u8],
    expected_digest: &str,
    namespace: &str,
    journal_head: u64,
    rebuilt: &[SnapshotRecord],
) -> Result<(), NamespaceSnapshotError> {
    let actual = snapshot_digest(snapshot);
    if actual != expected_digest {
        return Err(NamespaceSnapshotError::DigestMismatch {
            actual,
            expected: expected_digest.to_owned(),
        });
    }
    let mut rebuilt = rebuilt.to_vec();
    rebuilt.sort();
    let matches = match read(snapshot)? {
        Some(contents) => {
            contents.namespace == namespace
                && contents.journal_head == journal_head
                && contents.records == rebuilt
        }
        None => rebuilt.is_empty(),
    };
    if matches {
        Ok(())
    } else {
        Err(NamespaceSnapshotError::RebuildMismatch { journal_head })
    }
}

/// The snapshot rows of a replayed state: each key's value and the
/// sequence that last wrote it.
#[must_use]
pub fn rows_of(state: &BTreeMap<String, (Vec<u8>, u64)>) -> Vec<SnapshotRecord> {
    state
        .iter()
        .map(|(key, (value, seq))| SnapshotRecord::of(key.clone(), value, *seq))
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    /// A toy journal: (seq, key, Some(value) for a put or None for a delete).
    type Journal = Vec<(u64, &'static str, Option<&'static [u8]>)>;

    fn journal() -> Journal {
        vec![
            (1, "a", Some(b"one".as_slice())),
            (2, "b", Some(b"two".as_slice())),
            (3, "a", Some(b"uno".as_slice())),
            (4, "c", Some(b"three".as_slice())),
            (5, "b", None),
        ]
    }

    fn replay(journal: &Journal, head: u64) -> BTreeMap<String, (Vec<u8>, u64)> {
        let mut state = BTreeMap::new();
        for (seq, key, value) in journal.iter().filter(|(seq, ..)| *seq <= head) {
            match value {
                Some(bytes) => {
                    state.insert((*key).to_owned(), (bytes.to_vec(), *seq));
                }
                None => {
                    state.remove(*key);
                }
            }
        }
        state
    }

    #[test]
    fn a_snapshot_round_trips_and_matches_the_journal_rebuild() {
        let rows = rows_of(&replay(&journal(), 5));
        let snapshot = export("notes", 5, &rows).unwrap();
        assert_eq!(snapshot.rows, 2);
        let contents = read(&snapshot.bytes).unwrap().unwrap();
        assert_eq!(contents.namespace, "notes");
        assert_eq!(contents.journal_head, 5);
        assert_eq!(contents.records[0], SnapshotRecord::of("a", b"uno", 3));
        assert_eq!(contents.records[1], SnapshotRecord::of("c", b"three", 4));
        verify_rebuild(
            &snapshot.bytes,
            &snapshot.digest,
            "notes",
            5,
            &rows_of(&replay(&journal(), 5)),
        )
        .unwrap();
    }

    #[test]
    fn export_is_deterministic_whatever_the_input_order() {
        let mut rows = rows_of(&replay(&journal(), 4));
        let first = export("notes", 4, &rows).unwrap();
        rows.reverse();
        let second = export("notes", 4, &rows).unwrap();
        assert_eq!(first.bytes, second.bytes);
        assert_eq!(first.digest, second.digest);
    }

    #[test]
    fn verification_refuses_changed_bytes_and_a_different_rebuild() {
        let snapshot = export("notes", 5, &rows_of(&replay(&journal(), 5))).unwrap();
        let mut tampered = snapshot.bytes.clone();
        let last = tampered.len() - 10;
        tampered[last] ^= 1;
        assert!(matches!(
            verify_rebuild(&tampered, &snapshot.digest, "notes", 5, &[]),
            Err(NamespaceSnapshotError::DigestMismatch { .. })
        ));
        assert!(matches!(
            verify_rebuild(
                &snapshot.bytes,
                &snapshot.digest,
                "notes",
                5,
                &rows_of(&replay(&journal(), 4))
            ),
            Err(NamespaceSnapshotError::RebuildMismatch { journal_head: 5 })
        ));
        assert!(matches!(
            verify_rebuild(
                &snapshot.bytes,
                &snapshot.digest,
                "mail",
                5,
                &rows_of(&replay(&journal(), 5))
            ),
            Err(NamespaceSnapshotError::RebuildMismatch { .. })
        ));
    }

    #[test]
    fn export_refuses_repeated_keys_and_rows_after_the_head() {
        let row = SnapshotRecord::of("a", b"x", 1);
        assert!(matches!(
            export("notes", 3, &[row, SnapshotRecord::of("a", b"y", 2)]),
            Err(NamespaceSnapshotError::DuplicateKey(key)) if key == "a"
        ));
        assert!(matches!(
            export("notes", 3, &[SnapshotRecord::of("b", b"z", 4)]),
            Err(NamespaceSnapshotError::AfterHead {
                last_seq: 4,
                journal_head: 3,
                ..
            })
        ));
        let empty = export("notes", 0, &[]).unwrap();
        assert_eq!(read(&empty.bytes).unwrap(), None);
        verify_rebuild(&empty.bytes, &empty.digest, "notes", 0, &[]).unwrap();
    }
}
