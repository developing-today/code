#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::holders::HeldRanges;
use id_core::swarm::{ByteRange, Scheduler};
use id_core::swarm_fetch::{
    CHUNK_BYTES, FetchOutcome, byte_range_to_chunks, drive_to_completion, drive_with_accounting,
};

#[test]
fn byte_range_to_chunks_converts_aligned_and_unaligned_ranges() {
    assert_eq!(byte_range_to_chunks(ByteRange::new(0, CHUNK_BYTES)), (0, 1));
    assert_eq!(
        byte_range_to_chunks(ByteRange::new(CHUNK_BYTES, CHUNK_BYTES * 2 + 1)),
        (1, 3)
    );
}

#[tokio::test]
async fn drive_to_completion_and_accounting_finish_with_complete_holder() {
    let blob_size = CHUNK_BYTES * 4;
    let mut sched = Scheduler::new(blob_size, vec![("h1".to_owned(), HeldRanges::Complete)]);
    let stats = drive_to_completion(&mut sched, blob_size, |_holder, _range| async {
        FetchOutcome::Verified
    })
    .await;
    assert!(stats.complete);
    assert!(stats.verified_groups >= 1);

    let mut sched2 = Scheduler::new(blob_size, vec![("h1".to_owned(), HeldRanges::Complete)]);
    let (stats2, log) =
        drive_with_accounting(&mut sched2, blob_size, |_holder, range| async move {
            (FetchOutcome::Verified, range.end - range.start)
        })
        .await;
    assert!(stats2.complete);
    assert_ne!(log, [] as [std::string::String; 0]);
}
