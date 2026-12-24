//! Property-based tests for `world_replication_net` and `groups::worlds`
//! (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::collections::BTreeMap;

use id_worlds::groups::worlds::{Isolation, Markers, Worlds};
use id_worlds::world_replication_net::{
    REPLICA_FRAME_TIMEOUT, REPLICATION_ALPN, ReplicationRequest,
};
use proptest::prelude::*;
use serde_json::json;

fn arb_isolation() -> impl Strategy<Value = Isolation> {
    prop_oneof![Just(Isolation::Isolated), Just(Isolation::Unisolated)]
}

fn arb_markers() -> impl Strategy<Value = Markers> {
    (arb_isolation(), any::<bool>()).prop_map(|(isolation, cross_write)| Markers {
        isolation,
        cross_write,
    })
}

proptest! {
    #[test]
    fn replication_request_json_roundtrip_and_debug_redaction(
        world in prop::option::of("[a-z0-9_-]{1,24}"),
        admin_token in "[a-zA-Z0-9_-]{8,32}",
        nonce in prop::array::uniform16(any::<u8>()),
    ) {
        prop_assert!(!REPLICATION_ALPN.is_empty());
        prop_assert_eq!(REPLICATION_ALPN[0], b'/');
        prop_assert!(REPLICA_FRAME_TIMEOUT.as_secs() > 0);

        let payload = json!({
            "world": world,
            "admin_token": admin_token,
            "session_nonce": nonce.to_vec(),
        });
        let req: ReplicationRequest = serde_json::from_value(payload).unwrap();
        prop_assert_eq!(req.world.clone(), world);
        prop_assert_eq!(req.admin_token.as_str(), admin_token.as_str());
        prop_assert_eq!(req.session_nonce, nonce);

        // Custom Debug impl must never leak admin_token.
        let dbg = format!("{req:?}");
        prop_assert!(!dbg.contains(&admin_token));
    }

    #[test]
    fn groups_worlds_markers_fold_and_isolation_defaults(
        entries in prop::collection::btree_map("[a-z0-9_-]{1,16}", arb_markers(), 0..12),
        unmapped in "unmapped-[a-z0-9]{1,12}",
    ) {
        prop_assert_eq!(Isolation::Isolated.as_str(), "isolated");
        prop_assert_eq!(Isolation::Unisolated.as_str(), "unisolated");
        prop_assert_eq!(Isolation::default(), Isolation::Isolated);

        let empty = Worlds::empty();
        prop_assert!(empty.projection(&unmapped).is_none());
        let empty_markers = empty.markers(&unmapped);
        prop_assert_eq!(empty_markers.isolation, Isolation::Isolated);
        prop_assert!(!empty_markers.cross_write);

        let folded = Worlds::fold(&BTreeMap::new(), entries.clone()).unwrap();
        for (world_name, expected) in &entries {
            let actual = folded.markers(world_name);
            prop_assert_eq!(actual.isolation, expected.isolation);
            prop_assert_eq!(actual.cross_write, expected.cross_write);
        }

        if !entries.contains_key(&unmapped) {
            let fallback = folded.markers(&unmapped);
            prop_assert_eq!(fallback.isolation, Isolation::Isolated);
            prop_assert!(!fallback.cross_write);
        }
    }
}
