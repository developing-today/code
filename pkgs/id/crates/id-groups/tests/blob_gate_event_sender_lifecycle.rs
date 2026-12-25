#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::sync::Arc;

use id_core::abuse::BudgetPolicy;
use id_core::access::AccessPolicy;
use id_events::event_store::{BlockKind, BlockList};
use id_groups::blob_gate::{
    BlobPolicy, WorldAccess, blob_events, blob_events_with_blocks,
    blob_events_with_blocks_and_range_budgets,
};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn peer(seed: u8) -> EndpointId {
    SecretKey::from_bytes(&[seed; 32]).public()
}

#[derive(Debug, Default)]
struct NoopAccess;

impl WorldAccess for NoopAccess {
    fn is_current_member(&self, _world: &str, _requester: &EndpointId) -> bool {
        false
    }

    fn worlds_referencing(&self, _hash: &Hash) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Debug)]
struct NoopBlocks;

impl BlockList for NoopBlocks {
    fn is_blocked(&self, _kind: BlockKind, _value: &[u8]) -> bool {
        false
    }
}

#[tokio::test]
async fn blob_events_spawns_and_drops_cleanly() {
    let sender = blob_events(
        Arc::new(NoopAccess),
        BlobPolicy::default(),
        AccessPolicy::restricted([peer(1)]),
        BTreeSet::from([peer(1)]),
    );
    drop(sender);
    tokio::task::yield_now().await;
}

#[tokio::test]
async fn blob_events_with_blocks_and_range_budgets_spawns_and_drops_cleanly() {
    let sender_blocks = blob_events_with_blocks(
        Arc::new(NoopAccess),
        BlobPolicy::default().with_observe(),
        AccessPolicy::open(),
        Some(Arc::new(NoopBlocks)),
        BTreeSet::new(),
    );
    let sender_budgets = blob_events_with_blocks_and_range_budgets(
        Arc::new(NoopAccess),
        BlobPolicy::default().with_observe().narrow_observe("w"),
        AccessPolicy::restricted([peer(2)]),
        Some(Arc::new(NoopBlocks)),
        BTreeSet::from([peer(2)]),
        BudgetPolicy::default(),
    );
    drop(sender_blocks);
    drop(sender_budgets);
    tokio::task::yield_now().await;
}
