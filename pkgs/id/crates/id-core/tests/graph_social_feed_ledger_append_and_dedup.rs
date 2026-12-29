//! ABI.md drift audit (2026-12-27, base cd657265c69f):
//! Audited against pkgs/id/examples/roc-world/ABI.md and
//! pkgs/id/examples/roc-web-wasm/ABI.md.
//! Pure safe Rust integration tests for id_core::graph::social
//! FeedLedger; zero unsafe, FFI exports, or Roc host ABI shims.
//! Status: zero ABI drift (Refs #20792, Refs #20785).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::graph::social::{FeedError, FeedLedger, FeedScope, SourcePosition};
use id_core::graph::term::ObjectRef;
use id_core::id_shape::{ContentId, HashProfile};

const fn obj_ref(n: u8) -> ObjectRef {
    ObjectRef::Content(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
}

fn scope() -> FeedScope {
    FeedScope {
        server_id: "srv-1".to_owned(),
        tenant_id: "ten-1".to_owned(),
        query_fingerprint: [0x11; 32],
    }
}

#[test]
fn append_assigns_monotonic_seqs_rejects_duplicates_and_restore_continues_hwm() {
    let mut ledger = FeedLedger::new(scope());
    assert_eq!(ledger.generation(), 1);
    assert_eq!(ledger.scope(), &scope());

    let src_a = SourcePosition {
        source_authority: "auth-a".to_owned(),
        source_epoch: 1,
        source_sequence: 1,
        source_object_id: obj_ref(1),
    };
    let src_b = SourcePosition {
        source_authority: "auth-b".to_owned(),
        source_epoch: 1,
        source_sequence: 1,
        source_object_id: obj_ref(2),
    };

    let e1 = ledger
        .append("e1".to_owned(), obj_ref(1), src_a.clone())
        .unwrap();
    let e2 = ledger.append("e2".to_owned(), obj_ref(2), src_b).unwrap();
    assert_eq!(e1.last_projection_seq, 1);
    assert_eq!(e2.last_projection_seq, 2);
    assert_eq!(ledger.entries().len(), 2);

    assert_eq!(
        ledger.append("e1".to_owned(), obj_ref(3), src_a.clone()),
        Err(FeedError::DuplicateEntry)
    );
    assert_eq!(ledger.entries().len(), 2);

    let mut restored = FeedLedger::restored(scope(), 4, 50);
    assert_eq!(restored.generation(), 4);
    let e3 = restored.append("e3".to_owned(), obj_ref(3), src_a).unwrap();
    assert_eq!(e3.last_projection_seq, 50);
}
