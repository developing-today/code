#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based tests for the `portal × membrane
//! × surface_host` seam (`Refs #4403`, `Refs #25105`).

use id_caps::composition_purity::CompositionMode;
use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PortalGrantState,
    PortalGrants, PortalRateWindow, PortalRefusal, check_portal_message,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{SurfaceActor, WorkSurfaces};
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
    fn portal_mutual_grant_and_size_and_rate_window_invariants(
        msg_bytes in 0_usize..=(MAX_PORTAL_MESSAGE_BYTES + 256),
        sender_granted in any::<bool>(),
        sender_revoked in any::<bool>(),
        receiver_granted in any::<bool>(),
        receiver_revoked in any::<bool>(),
        start_ms in 0_u64..1_000_000,
    ) {
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        if sender_granted {
            sender.grant("world-b");
            if sender_revoked {
                prop_assert!(sender.revoke("world-b"));
                prop_assert!(!sender.revoke("world-b"));
            }
        }
        if receiver_granted {
            receiver.grant("world-a");
            if receiver_revoked {
                prop_assert!(receiver.revoke("world-a"));
            }
        }

        let res = check_portal_message(&sender, &receiver, "world-a", "world-b", msg_bytes);
        let sender_live = sender_granted && !sender_revoked;
        let receiver_live = receiver_granted && !receiver_revoked;

        if !sender_granted {
            prop_assert_eq!(
                res,
                Err(PortalRefusal::SenderNotGranted {
                    peer: "world-b".to_owned()
                })
            );
        } else if sender_revoked {
            prop_assert_eq!(
                res,
                Err(PortalRefusal::SenderRevoked {
                    peer: "world-b".to_owned()
                })
            );
        } else if !receiver_granted {
            prop_assert_eq!(
                res,
                Err(PortalRefusal::PeerNotGranted {
                    peer: "world-a".to_owned()
                })
            );
        } else if receiver_revoked {
            prop_assert_eq!(
                res,
                Err(PortalRefusal::PeerRevoked {
                    peer: "world-a".to_owned()
                })
            );
        } else if msg_bytes > MAX_PORTAL_MESSAGE_BYTES {
            prop_assert_eq!(
                res,
                Err(PortalRefusal::MessageTooLarge {
                    bytes: msg_bytes,
                    max: MAX_PORTAL_MESSAGE_BYTES,
                })
            );
        } else {
            prop_assert!(sender_live && receiver_live);
            prop_assert_eq!(res, Ok(()));
        }

        // restore_state round-trips PortalGrantState::Revoked tombstones.
        sender.restore_state("world-c", Some(PortalGrantState::Revoked));
        prop_assert_eq!(sender.state("world-c"), Some(PortalGrantState::Revoked));
        sender.restore_state("world-c", None);
        prop_assert_eq!(sender.state("world-c"), None);

        // PortalRateWindow admits exactly PORTAL_RATE_LIMIT messages per window, then rolls.
        let mut window = PortalRateWindow::new();
        for i in 0..PORTAL_RATE_LIMIT {
            prop_assert_eq!(window.admit(start_ms), Ok(()));
            prop_assert_eq!(window.admitted(), i + 1);
        }
        prop_assert_eq!(
            window.admit(start_ms),
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        let next_window = start_ms.saturating_add(PORTAL_RATE_WINDOW_MS);
        prop_assert_eq!(window.admit(next_window), Ok(()));
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn membrane_transitive_atomic_revocation_and_non_regrowth(
        b1 in arb_boundary(),
        b2 in arb_boundary(),
        depth in 1_usize..=6,
    ) {
        prop_assert_eq!(Boundary::from(CompositionMode::Embed), Boundary::Embed);
        prop_assert_eq!(Boundary::from(CompositionMode::Integrate), Boundary::Integrate);

        let mut membrane = Membrane::new();
        let root = membrane.grant("world.chat");
        let sibling = membrane.grant("world.state");
        prop_assert_eq!(membrane.boundary(root), None);
        prop_assert_eq!(membrane.capability(root), Some("world.chat"));

        let mut chain = vec![root];
        let mut parent = root;
        for step in 0..depth {
            let b = if step % 2 == 0 { b1 } else { b2 };
            let child = membrane
                .derive(parent, b, "world.chat")
                .expect("deriving from live handle succeeds");
            prop_assert_eq!(membrane.boundary(child), Some(b));
            chain.push(child);
            parent = child;
        }

        // Revoking root atomically invalidates every handle in chain, leaving sibling live.
        let invalidated = membrane.revoke(root).expect("revoking minted handle succeeds");
        prop_assert_eq!(invalidated.len(), chain.len());
        for h in &chain {
            prop_assert!(!membrane.is_live(*h));
            prop_assert!(invalidated.contains(h));
            prop_assert!(matches!(
                membrane.derive(*h, b1, "world.chat"),
                Err(MembraneError::Revoked(_))
            ));
        }
        prop_assert!(membrane.is_live(sibling));
        prop_assert_eq!(membrane.live_handles().len(), 1);

        // Unknown handle is always rejected.
        let ghost = HandleId(999_999);
        prop_assert_eq!(membrane.revoke(ghost), Err(MembraneError::UnknownHandle(ghost)));
        prop_assert_eq!(membrane.check(ghost), Err(MembraneError::UnknownHandle(ghost)));
    }

    #[test]
    fn surface_host_serializes_and_abandon_retry_preserves_state(
        doc_name in "[a-z]{3,10}",
        now in 1_u64..100_000,
    ) {
        let mut surfaces = WorkSurfaces::new("world-alpha");
        let registry = RoleRegistry::new("world-alpha");
        let owner = SurfaceActor::Owner {
            label: "owner".to_owned(),
        };
        let _ = surfaces.define_document(
            &owner,
            id_caps::work_surfaces::DocumentDefinition {
                name: doc_name.clone(),
                roles: std::collections::BTreeMap::new(),
                conflict_model: id_caps::work_surfaces::ConflictModel::LastWriterWins,
            },
            now,
        );

        let host = SurfaceHost::new(surfaces);
        prop_assert!(host.serializes());

        // Returning None from decide cleanly abandons with zero rejections.
        let outcome = host
            .edit_with_retry(&registry, &owner, &doc_name, 3, now, |_view, _stale| None)
            .expect("abandoned edit returns Ok(RetryOutcome::Abandoned)");
        prop_assert_eq!(outcome, RetryOutcome::Abandoned { rejections: 0 });

        let recovered = host.into_surfaces();
        let restarted = SurfaceHost::new(recovered);
        prop_assert!(restarted.serializes());
    }
}
