#![allow(missing_docs)]

use id_worlds::world::{
    PortalGrantState, PortalSendError, WorldCore, WorldHandle, WorldLimits,
};
use proptest::prelude::*;

fn peer_world_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,24}"
}

proptest! {
    #[test]
    fn admin_portal_grant_and_revoke_lifecycle_is_consistent(
        peer in peer_world_id(),
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(runtime) = rt {
            runtime.block_on(async {
                let core = WorldCore::new("world-portal-prop", WorldLimits::default());
                if let Ok(core) = core {
                    let handle = WorldHandle::spawn(core);

                    let initial = handle.portal_grants().await;
                    assert!(initial.is_ok());
                    if let Ok(book) = initial {
                        assert!(!book.allows(&peer));
                        assert_eq!(book.state(&peer), None);
                    }

                    // Revoking an ungranted peer is a no-op.
                    let revoked_noop = handle.admin_set_portal_grant(peer.clone(), false).await;
                    if let Ok(book) = revoked_noop {
                        assert!(!book.allows(&peer));
                    }

                    // Granting enables the peer and persists in portal_grants().
                    let granted = handle.admin_set_portal_grant(peer.clone(), true).await;
                    assert!(granted.is_ok());
                    if let Ok(book) = granted {
                        assert!(book.allows(&peer));
                        assert_eq!(book.state(&peer), Some(PortalGrantState::Granted));
                    }

                    let fetched = handle.portal_grants().await;
                    if let Ok(book) = fetched {
                        assert!(book.allows(&peer));
                    }

                    // Revoking disables the peer.
                    let revoked = handle.admin_set_portal_grant(peer.clone(), false).await;
                    if let Ok(book) = revoked {
                        assert!(!book.allows(&peer));
                    }

                    let _ = handle.shutdown().await;
                }
            });
        }
    }

    #[test]
    fn send_portal_message_without_grant_or_transport_returns_typed_error(
        peer in peer_world_id(),
        body in "[a-zA-Z0-9 _.-]{0,64}",
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        prop_assert!(rt.is_ok());
        if let Ok(runtime) = rt {
            runtime.block_on(async {
                let core = WorldCore::new("world-portal-send", WorldLimits::default());
                if let Ok(core) = core {
                    let handle = WorldHandle::spawn(core);

                    // Without a local grant, Phase 1 refuses the send.
                    let ungranted = handle.send_portal_message(peer.clone(), body.clone()).await;
                    assert!(matches!(ungranted, Err(PortalSendError::Refused(_))));

                    // With a local grant but no installed transport sink, Phase 2 returns Unavailable.
                    let granted = handle.admin_set_portal_grant(peer.clone(), true).await;
                    assert!(granted.is_ok());
                    let no_sink = handle.send_portal_message(peer, body).await;
                    assert!(matches!(no_sink, Err(PortalSendError::Unavailable(_))));

                    let _ = handle.shutdown().await;
                }
            });
        }
    }
}
