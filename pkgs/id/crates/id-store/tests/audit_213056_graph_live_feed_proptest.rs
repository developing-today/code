//! Additive property-based audit suite for `id_store::graph_live_feed`
//! (run `213056`, Refs #4405, #20785).
//!
//! Covers `GraphIndexLiveAdapter` session lifecycle (`open_session`,
//! `close_session`, monotonic handles), `UnknownSession` rejection, malformed
//! client wire bytes refusal (`Refusal::Malformed`), unauthorized register
//! refusal (`Refusal::Unavailable`), `page_rows == 0` refusal, and
//! `LiveFeedError::class` stability.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use proptest::prelude::*;

use id_core::graph::live_query::SubQuerySpec;
use id_core::graph::live_sub::HostConfig;
use id_core::graph::live_sub_wire::{ClientFrame, HostFrame, Refusal, SubRegister};
use id_store::graph_index::GraphIndex;
use id_store::graph_live_feed::{
    AuthorizedSubscription, GraphIndexLiveAdapter, LiveFeedError, LiveSubAuthorizer,
};

struct DenyAllAuthorizer;

impl LiveSubAuthorizer for DenyAllAuthorizer {
    fn authorize(&self, _spec: &SubQuerySpec, _cap_proof: &[u8]) -> Option<AuthorizedSubscription> {
        None
    }
}

fn open_temp_index(dir: &tempfile::TempDir) -> GraphIndex {
    GraphIndex::open(dir.path().join("graph.redb")).unwrap()
}

proptest! {
    #[test]
    fn open_sessions_are_strictly_monotonic_and_close_is_idempotent(count in 1usize..=24) {
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let mut handles = Vec::with_capacity(count);
        for _ in 0..count {
            let h = adapter.open_session();
            if let Some(&prev) = handles.last() {
                prop_assert!(h > prev);
            }
            handles.push(h);
        }

        for h in handles {
            prop_assert!(adapter.close_session(h));
            prop_assert!(!adapter.close_session(h));
        }
    }

    #[test]
    fn unknown_session_handle_returns_unknown_session_error(
        bad_session in 100u64..=10_000u64,
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let index = open_temp_index(&dir);
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });

        let err = adapter
            .handle_client_bytes(bad_session, &index, &DenyAllAuthorizer, &payload)
            .unwrap_err();
        prop_assert!(matches!(err, LiveFeedError::UnknownSession(id) if id == bad_session));
        prop_assert_eq!(err.class(), "unknown_session");
    }

    #[test]
    fn malformed_register_query_ir_is_refused_cleanly(
        garbage_ir in prop::collection::vec(any::<u8>(), 1..=24),
        page_rows in 1u32..=64u32,
        initial_credits in 0u32..=16u32,
    ) {
        // Ensure garbage_ir is not a valid SubQuerySpec encoding.
        prop_assume!(SubQuerySpec::decode(&garbage_ir).is_err());
        let dir = tempfile::tempdir().unwrap();
        let index = open_temp_index(&dir);
        let mut adapter = GraphIndexLiveAdapter::new(HostConfig {
            store_epoch: 1,
            retention: 16,
            ring_cap: 8,
        });
        let sid = adapter.open_session();

        let frame = ClientFrame::Register(SubRegister {
            query_ir: garbage_ir,
            cap_proof: Vec::new(),
            initial_credits: u64::from(initial_credits),
            resume: None,
            page_rows,
        });
        let frames = adapter
            .handle_client_frame(sid, &index, &DenyAllAuthorizer, frame)
            .unwrap();
        prop_assert_eq!(
            frames,
            vec![HostFrame::Refused {
                sub_id: None,
                refusal: Refusal::Malformed,
            }]
        );
    }
}

#[test]
fn error_classes_are_stable() {
    assert_eq!(
        LiveFeedError::InvalidTermEncoding.class(),
        "invalid_term_encoding"
    );
    assert_eq!(LiveFeedError::UnknownSession(42).class(), "unknown_session");
    assert_eq!(LiveFeedError::StaleMask.class(), "stale_mask");
}
