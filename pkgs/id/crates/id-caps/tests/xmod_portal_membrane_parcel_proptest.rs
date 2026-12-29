#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based invariants across `portal`, `membrane`, and `parcel`.
//!
//! ABI drift audit (2026-12-26): pure Rust cross-module property tests for
//! `id_caps::{portal, membrane, parcel}` with no FFI exports or Roc platform
//! ABI surface (verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`).

use std::collections::BTreeSet;

use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::parcel::{
    ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, parcel_id_valid, room_id_valid,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PortalGrantState,
    PortalGrants, PortalRateWindow, PortalRefusal, check_portal_message,
};
use proptest::prelude::*;

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

proptest! {
    #[test]
    fn proptest_portal_mutual_grant_size_and_rate_window_invariants(
        sender_state in 0u8..3u8,
        receiver_state in 0u8..3u8,
        msg_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 4096),
        start_ms in 0u64..=(u64::MAX / 2),
    ) {
        let mut sender_grants = PortalGrants::new();
        let mut receiver_grants = PortalGrants::new();

        match sender_state {
            1 => sender_grants.grant("world-b"),
            2 => {
                sender_grants.grant("world-b");
                prop_assert!(sender_grants.revoke("world-b"));
            }
            _ => {}
        }
        match receiver_state {
            1 => receiver_grants.grant("world-a"),
            2 => {
                receiver_grants.grant("world-a");
                prop_assert!(receiver_grants.revoke("world-a"));
            }
            _ => {}
        }

        let res = check_portal_message(
            &sender_grants,
            &receiver_grants,
            "world-a",
            "world-b",
            msg_bytes,
        );
        match (sender_state, receiver_state) {
            (0, _) => prop_assert_eq!(
                res,
                Err(PortalRefusal::SenderNotGranted { peer: "world-b".to_owned() })
            ),
            (2, _) => prop_assert_eq!(
                res,
                Err(PortalRefusal::SenderRevoked { peer: "world-b".to_owned() })
            ),
            (1, 0) => prop_assert_eq!(
                res,
                Err(PortalRefusal::PeerNotGranted { peer: "world-a".to_owned() })
            ),
            (1, 2) => prop_assert_eq!(
                res,
                Err(PortalRefusal::PeerRevoked { peer: "world-a".to_owned() })
            ),
            (1, 1) if msg_bytes > MAX_PORTAL_MESSAGE_BYTES => prop_assert_eq!(
                res,
                Err(PortalRefusal::MessageTooLarge {
                    bytes: msg_bytes,
                    max: MAX_PORTAL_MESSAGE_BYTES,
                })
            ),
            (1, 1) => prop_assert!(res.is_ok()),
            _ => unreachable!(),
        }

        // Rate window admits exactly PORTAL_RATE_LIMIT messages within one window and resets after.
        let mut win = PortalRateWindow::new();
        let t0 = start_ms.max(PORTAL_RATE_WINDOW_MS);
        for _ in 0..PORTAL_RATE_LIMIT {
            prop_assert!(win.admit(t0).is_ok());
        }
        prop_assert_eq!(
            win.admit(t0),
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        prop_assert!(win.admit(t0.saturating_add(PORTAL_RATE_WINDOW_MS)).is_ok());

        // Restore state round-trips None / Granted / Revoked cleanly.
        let before = sender_grants.state("world-b");
        sender_grants.restore_state("world-b", Some(PortalGrantState::Granted));
        prop_assert!(sender_grants.allows("world-b"));
        sender_grants.restore_state("world-b", before);
        prop_assert_eq!(sender_grants.state("world-b"), before);
    }

    #[test]
    fn proptest_membrane_transitive_revocation_and_no_regrowth(
        b1 in arb_boundary(),
        b2 in arb_boundary(),
        b3 in arb_boundary(),
        unknown_raw in 1000u64..10_000u64,
    ) {
        let mut mem = Membrane::new();
        let root = mem.grant("records.read");
        let child = mem.derive(root, b1, "records.read").unwrap();
        let grand = mem.derive(child, b2, "records.read").unwrap();
        let sibling = mem.derive(root, b3, "records.read").unwrap();

        prop_assert_eq!(mem.boundary(root), None);
        prop_assert_eq!(mem.boundary(child), Some(b1));
        prop_assert_eq!(mem.boundary(grand), Some(b2));
        prop_assert_eq!(mem.capability(grand), Some("records.read"));
        prop_assert_eq!(mem.live_handles().len(), 4);

        // Unknown handle fails closed.
        let unknown = HandleId(unknown_raw);
        prop_assert_eq!(mem.check(unknown), Err(MembraneError::UnknownHandle(unknown)));
        prop_assert_eq!(mem.revoke(unknown), Err(MembraneError::UnknownHandle(unknown)));

        // Revoking child invalidates child + grand, leaving root and sibling live.
        let inv = mem.revoke(child).unwrap();
        prop_assert_eq!(inv, BTreeSet::from([child, grand]));
        prop_assert!(mem.is_live(root));
        prop_assert!(mem.is_live(sibling));
        prop_assert!(!mem.is_live(child));
        prop_assert!(!mem.is_live(grand));

        // Dead subtree cannot regrow.
        prop_assert!(matches!(
            mem.derive(child, b1, "records.read"),
            Err(MembraneError::Revoked(_))
        ));
        prop_assert!(matches!(
            mem.derive(grand, b2, "records.read"),
            Err(MembraneError::Revoked(_))
        ));

        // Second revocation is idempotent (returns empty set).
        prop_assert!(mem.revoke(child).unwrap().is_empty());
    }

    #[test]
    fn proptest_parcel_map_hierarchy_and_extent_containment(
        parent_id in "[a-z][a-z0-9_-]{1,12}",
        child_id in "[a-z][a-z0-9_-]{1,12}",
        room_a in "[a-z][a-z0-9._-]{1,12}",
        room_b in "[a-z][a-z0-9._-]{1,12}",
        child_escapes in any::<bool>(),
    ) {
        prop_assume!(parent_id != child_id);
        prop_assume!(room_a != room_b);
        prop_assert!(parcel_id_valid(&parent_id));
        prop_assert!(room_id_valid(&room_a));

        let parent = ParcelRecord {
            id: parent_id.clone(),
            parent: None,
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy::default(),
        };
        let child_rooms = if child_escapes {
            BTreeSet::from([room_a.clone(), room_b.clone()])
        } else {
            BTreeSet::from([room_a.clone()])
        };
        let child = ParcelRecord {
            id: child_id.clone(),
            parent: Some(parent_id.clone()),
            rooms: child_rooms,
            policy: ParcelPolicy::default(),
        };

        let res = ParcelMap::new(vec![parent, child]);
        if child_escapes {
            prop_assert!(matches!(res, Err(ParcelError::OutsideParent { .. })), "expected OutsideParent");
        } else {
            let map = res.unwrap();
            prop_assert_eq!(map.len(), 2);
            let chain = map.chain(&room_a);
            prop_assert_eq!(chain.len(), 2);
            prop_assert_eq!(chain[0].id.as_str(), parent_id.as_str());
            prop_assert_eq!(chain[1].id.as_str(), child_id.as_str());
            prop_assert!(map.chain(&room_b).is_empty());
        }
    }
}
