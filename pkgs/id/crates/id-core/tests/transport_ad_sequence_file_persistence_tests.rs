#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::transport_advertisement::SequenceFile;

#[test]
fn sequence_file_persists_monotonically_across_handles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ad-seq.txt");

    let first = SequenceFile::new(&path);
    assert_eq!(first.last_issued().unwrap(), 0);
    assert_eq!(first.next_sequence().unwrap(), 1);
    assert_eq!(first.next_sequence().unwrap(), 2);
    assert_eq!(first.last_issued().unwrap(), 2);

    let reloaded = SequenceFile::new(&path);
    assert_eq!(reloaded.last_issued().unwrap(), 2);
    assert_eq!(reloaded.next_sequence().unwrap(), 3);
    assert_eq!(first.last_issued().unwrap(), 3);
}
