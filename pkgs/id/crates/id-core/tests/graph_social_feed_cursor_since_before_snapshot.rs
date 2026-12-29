#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{FeedError, FeedLedger, FeedScope, SourcePosition};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn obj_ref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn src(auth: &str, seq: u64) -> SourcePosition {
    SourcePosition {
        source_authority: auth.to_owned(),
        source_epoch: 1,
        source_sequence: seq,
        source_object_id: obj_ref(u8::try_from(seq).unwrap()),
    }
}

#[test]
fn since_and_before_respect_pinned_cutoff_and_reject_mismatched_scope() {
    let scope = FeedScope {
        server_id: "srv-1".to_owned(),
        tenant_id: "ten-1".to_owned(),
        query_fingerprint: [0x33; 32],
    };
    let mut ledger = FeedLedger::new(scope);
    ledger
        .append("e1".to_owned(), obj_ref(1), src("a", 1))
        .unwrap();
    ledger
        .append("e2".to_owned(), obj_ref(2), src("a", 2))
        .unwrap();
    ledger
        .append("e3".to_owned(), obj_ref(3), src("a", 3))
        .unwrap();

    // Pin snapshot at e3 (cutoff a:(1,3)), then append e4 past cutoff.
    let mut mid_cursor = ledger.cursor();
    mid_cursor.last_projection_seq = 2;
    mid_cursor.last_entry_id = "e2".to_owned();

    ledger
        .append("e4".to_owned(), obj_ref(4), src("a", 4))
        .unwrap();

    let after = ledger.since(&mid_cursor).unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].entry_id, "e3");

    let before = ledger.before(&mid_cursor).unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].entry_id, "e1");

    // Foreign tenant/server/fingerprint triggers CursorMismatch.
    let mut bad_tenant = mid_cursor.clone();
    bad_tenant.tenant_id = "ten-2".to_owned();
    assert_eq!(ledger.since(&bad_tenant), Err(FeedError::CursorMismatch));

    let mut bad_fp = mid_cursor;
    bad_fp.query_fingerprint = [0x99; 32];
    assert_eq!(ledger.before(&bad_fp), Err(FeedError::CursorMismatch));
}
