#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::holders::HeldRanges;
use id_core::swarm::Scheduler;
use id_core::swarm_fetch::{FetchOutcome, drive_with_accounting};

#[tokio::test]
async fn empty_blob_completes_in_zero_waves_and_tiny_blob_in_one_group() {
    let mut empty = Scheduler::new(0, vec![("a".to_owned(), HeldRanges::Complete)]);
    let (s_empty, p_empty) = drive_with_accounting(&mut empty, 0, |_, _| async {
        panic!("fetch should not be invoked for empty blob")
    })
    .await;
    assert!(s_empty.complete);
    assert_eq!(s_empty.waves, 0);
    assert_eq!(s_empty.verified_groups, 0);
    assert_eq!(p_empty, [] as [std::string::String; 0]);

    let tiny_size = 1025u64;
    let mut tiny = Scheduler::new(tiny_size, vec![("a".to_owned(), HeldRanges::Complete)]);
    let (s_tiny, p_tiny) = drive_with_accounting(&mut tiny, tiny_size, |_, r| async move {
        assert_eq!(r.start, 0);
        assert_eq!(r.end, tiny_size);
        (FetchOutcome::Verified, r.end - r.start)
    })
    .await;
    assert!(s_tiny.complete);
    assert_eq!(s_tiny.waves, 1);
    assert_eq!(s_tiny.verified_groups, 1);
    assert_eq!(s_tiny.duplicated_bytes, 0);
    assert_eq!(p_tiny.len(), 1);
}
