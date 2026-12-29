#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::graph::journal_gossip`.
//!
//! Covers default gossip limits, deterministic `RecordId::of` hashing,
//! `GossipRecord::decode` tag/empty error matrix, `GossipLog::admit`
//! size and decode guards, and empty-log `summary`/`reconcile` ordering.

use id_core::content_id::raw_content_id;
use id_core::graph::journal_gossip::{
    Exchange, GossipError, GossipLimits, GossipLog, GossipRecord, RecordId,
};
use id_core::signed_envelope::EnvelopeId;

#[test]
fn spec_table_limits_and_record_id_determinism() {
    let defaults = GossipLimits::default();
    assert_eq!(defaults.max_per_journal, 4_096);
    assert_eq!(defaults.max_record_bytes, 256 * 1024);

    let id_a1 = RecordId::of(b"wire-alpha");
    let id_a2 = RecordId::of(b"wire-alpha");
    let id_b = RecordId::of(b"wire-beta");
    assert_eq!(id_a1, id_a2);
    assert_ne!(id_a1, id_b);
}

#[test]
fn spec_table_gossip_record_decode_and_admit_error_matrix() {
    assert!(matches!(GossipRecord::decode(&[]), Err(GossipError::Empty)));
    for bad_tag in [0_u8, 5, 42, 255] {
        assert!(
            matches!(
                GossipRecord::decode(&[bad_tag, 0x00]),
                Err(GossipError::UnknownKind(t)) if t == bad_tag
            ),
            "tag {bad_tag}"
        );
    }

    let mut log = GossipLog::new(GossipLimits {
        max_per_journal: 8,
        max_record_bytes: 4,
    });
    assert!(log.is_empty());
    assert_eq!(log.len(), 0);

    assert!(matches!(
        log.admit(&[1, 2, 3, 4, 5], |_| true),
        Err(GossipError::TooLarge { size: 5, limit: 4 })
    ));
    assert!(matches!(log.admit(&[], |_| true), Err(GossipError::Empty)));
    assert!(matches!(
        log.admit(&[99, 1], |_| true),
        Err(GossipError::UnknownKind(99))
    ));
    assert!(log.is_empty());
}

#[test]
fn spec_table_empty_log_summary_and_reconcile_dedup_order() {
    let log = GossipLog::new(GossipLimits::default());
    let jid = EnvelopeId::from_content_id(raw_content_id(b"gossip-journal-1"));

    assert!(log.ids(&jid).is_empty());
    assert!(log.kinds(&jid).is_empty());

    let sum_a = log.summary(&jid);
    let sum_b = log.summary(&jid);
    assert_eq!(sum_a.count, 0);
    assert_eq!(sum_a, sum_b);

    let r1 = RecordId([0x10; 32]);
    let r2 = RecordId([0x20; 32]);
    let r3 = RecordId([0x30; 32]);

    assert!(!log.contains(r1));
    assert_eq!(log.get(r1), None);

    let exchange = log.reconcile(&jid, &[r3, r1, r2, r1, r3]);
    assert_eq!(
        exchange,
        Exchange {
            send: Vec::new(),
            want: vec![r1, r2, r3],
        }
    );
}
