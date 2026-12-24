#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{FeedError, FeedLedger, FeedScope, SourcePosition};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn obj_ref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn src(seq: u64) -> SourcePosition {
    SourcePosition {
        source_authority: "auth-a".to_owned(),
        source_epoch: 1,
        source_sequence: seq,
        source_object_id: obj_ref(1),
    }
}

#[test]
fn sequence_exhaustion_stops_without_wrapping_and_rotate_expires_cursors() {
    let scope = FeedScope {
        server_id: "srv".to_owned(),
        tenant_id: "ten".to_owned(),
        query_fingerprint: [0x22; 32],
    };
    let mut ledger = FeedLedger::restored(scope, 1, u64::MAX);
    let last = ledger
        .append("final".to_owned(), obj_ref(1), src(1))
        .unwrap();
    assert_eq!(last.last_projection_seq, u64::MAX);
    assert_eq!(
        ledger.append("overflow".to_owned(), obj_ref(2), src(2)),
        Err(FeedError::SequenceExhausted)
    );

    let old_cursor = ledger.cursor();
    ledger.rotate_generation();
    assert_eq!(ledger.generation(), 2);
    assert_eq!(ledger.since(&old_cursor), Err(FeedError::CursorExpired));
    assert_eq!(ledger.before(&old_cursor), Err(FeedError::CursorExpired));

    assert_eq!(FeedError::CursorExpired.class(), "cursor_expired");
    assert_eq!(FeedError::CursorMismatch.class(), "cursor_mismatch");
    assert_eq!(FeedError::DuplicateEntry.class(), "duplicate_entry");
    assert_eq!(FeedError::SequenceExhausted.class(), "sequence_exhausted");
}
