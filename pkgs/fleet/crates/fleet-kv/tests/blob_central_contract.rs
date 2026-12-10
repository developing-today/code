#![allow(clippy::unwrap_used, clippy::expect_used)]

use fleet_kv::blob::Partition;
use fleet_kv::blob_central::{CentralRoots, PURGE_LEASE_MS, Published};
use std::collections::BTreeSet;

#[test]
fn blob_central_lease_and_roots_invariants() {
    assert_eq!(PURGE_LEASE_MS, 60 * 60 * 1000);

    let mut ids = BTreeSet::new();
    ids.insert("abc123".to_owned());
    let roots = CentralRoots {
        partition: Some(Partition::new("us", "hot")),
        content_ids: ids,
    };
    assert_eq!(roots.content_ids.len(), 1);

    let pub_rec = Published {
        content_id: "abc123".to_owned(),
        bytes_len: 42,
        locator: "loc/abc123".to_owned(),
        published_at_ms: 1_700_000_000_000,
    };
    assert_eq!(pub_rec.bytes_len, 42);
}
