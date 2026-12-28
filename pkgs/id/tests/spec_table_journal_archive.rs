#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::journal_archive`.
//!
//! Covers archive format constants, `JournalArchive::decode` structural
//! rejection matrix (`BadMagic`, `Truncated`, `TooLarge`, `Envelope`),
//! and `ArchiveReport::is_complete` semantics.

use id_core::content_id::raw_content_id;
use id_core::graph::journal_archive::{
    ArchiveError, ArchiveReport, JOURNAL_ARCHIVE_MAGIC, JournalArchive, MAX_ARCHIVE_ITEM_BYTES,
    MAX_ARCHIVE_RECORDS,
};
use id_core::signed_envelope::EnvelopeId;

#[test]
fn spec_table_archive_constants() {
    assert_eq!(JOURNAL_ARCHIVE_MAGIC, b"IDJARC01");
    assert_eq!(MAX_ARCHIVE_RECORDS, 65_536);
    assert_eq!(MAX_ARCHIVE_ITEM_BYTES, 256 * 1024);
}

#[test]
fn spec_table_archive_decode_rejection_matrix() {
    assert!(matches!(
        JournalArchive::decode(b""),
        Err(ArchiveError::BadMagic)
    ));
    assert!(matches!(
        JournalArchive::decode(b"IDJARC00"),
        Err(ArchiveError::BadMagic)
    ));

    let mut only_magic = JOURNAL_ARCHIVE_MAGIC.to_vec();
    assert!(matches!(
        JournalArchive::decode(&only_magic),
        Err(ArchiveError::Truncated)
    ));

    only_magic.extend_from_slice(&10_u32.to_be_bytes());
    only_magic.extend_from_slice(&[0xAA; 4]);
    assert!(matches!(
        JournalArchive::decode(&only_magic),
        Err(ArchiveError::Truncated)
    ));

    let mut oversized_genesis = JOURNAL_ARCHIVE_MAGIC.to_vec();
    let too_big = (MAX_ARCHIVE_ITEM_BYTES as u32) + 1;
    oversized_genesis.extend_from_slice(&too_big.to_be_bytes());
    assert!(matches!(
        JournalArchive::decode(&oversized_genesis),
        Err(ArchiveError::TooLarge(n)) if n == MAX_ARCHIVE_ITEM_BYTES + 1
    ));

    let mut bad_genesis_envelope = JOURNAL_ARCHIVE_MAGIC.to_vec();
    bad_genesis_envelope.extend_from_slice(&2_u32.to_be_bytes());
    bad_genesis_envelope.extend_from_slice(&[0xFF, 0xFF]);
    assert!(matches!(
        JournalArchive::decode(&bad_genesis_envelope),
        Err(ArchiveError::Envelope(_))
    ));
}

#[test]
fn spec_table_archive_report_is_complete_matrix() {
    let jid = EnvelopeId::from_content_id(raw_content_id(b"archive-journal"));

    let complete = ArchiveReport {
        journal_id: jid,
        active_epoch: 2,
        rotations: 2,
        prunes: 1,
        pruned_through_seq: Some(10),
        fences: 0,
        resolutions: 0,
        rejected: Vec::new(),
        unplaced: 0,
    };
    assert!(complete.is_complete());

    let mut with_rejected = complete.clone();
    with_rejected.rejected.push((0, "bad signature".to_owned()));
    assert!(!with_rejected.is_complete());

    let mut with_unplaced = complete;
    with_unplaced.unplaced = 1;
    assert!(!with_unplaced.is_complete());
}
