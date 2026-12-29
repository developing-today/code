#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PORTAL_SEND_ACTION,
    PortalGrants, PortalRateWindow, PortalRefusal, audit_for_refusal, audit_for_send,
    check_portal_message,
};
use id_caps::storage_needs::{
    JournalOrdering, LOCATION_FIELDS, NeedKind, StorageNeedsError, storage_needs_from_app_toml,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn membrane_transitive_revocation_and_dead_subtree_refusal(
        depth in 2_usize..=6,
        revoke_at in 1_usize..6,
        boundary_idx in 0_u8..3,
    ) {
        let cut = revoke_at.min(depth - 1);
        let boundary = match boundary_idx {
            0 => Boundary::Embed,
            1 => Boundary::Integrate,
            _ => Boundary::ExternalBridge,
        };

        let mut membrane = Membrane::new();
        let mut chain = Vec::with_capacity(depth);
        let root = membrane.grant("storage.read");
        chain.push(root);
        for _ in 1..depth {
            let parent = *chain.last().unwrap();
            let child = membrane.derive(parent, boundary, "storage.read").unwrap();
            chain.push(child);
        }

        // Revoking an unknown handle returns UnknownHandle.
        let unknown = HandleId(999_999);
        prop_assert_eq!(membrane.revoke(unknown), Err(MembraneError::UnknownHandle(unknown)));

        // Revoking node `cut` invalidates `cut..depth` while keeping `0..cut` live.
        let target = chain[cut];
        let revoked = membrane.revoke(target).unwrap();
        prop_assert_eq!(revoked.len(), depth - cut);
        for h in &chain[..cut] {
            prop_assert!(membrane.is_live(*h));
            prop_assert!(membrane.check(*h).is_ok());
        }
        for h in &chain[cut..] {
            prop_assert!(!membrane.is_live(*h));
            prop_assert!(revoked.contains(h));
            prop_assert_eq!(membrane.derive(*h, boundary, "storage.read"), Err(MembraneError::Revoked(*h)));
        }

        // Second revoke is idempotent (returns empty set).
        prop_assert!(membrane.revoke(target).unwrap().is_empty());
    }

    #[test]
    fn portal_mutual_grant_size_bound_rate_window_and_audit(
        msg_bytes in 0_usize..=(MAX_PORTAL_MESSAGE_BYTES + 128),
        base_ms in 1_000_u64..100_000,
    ) {
        let mut sender = PortalGrants::new();
        let mut receiver = PortalGrants::new();

        // Neither granted -> SenderNotGranted.
        let r0 = check_portal_message(&sender, &receiver, "world-a", "world-b", 64);
        prop_assert_eq!(
            r0,
            Err(PortalRefusal::SenderNotGranted {
                peer: "world-b".to_owned(),
            })
        );

        // Only sender granted -> PeerNotGranted.
        sender.grant("world-b");
        let r1 = check_portal_message(&sender, &receiver, "world-a", "world-b", 64);
        prop_assert_eq!(
            r1,
            Err(PortalRefusal::PeerNotGranted {
                peer: "world-a".to_owned(),
            })
        );

        // Mutual grant -> bounded strictly by MAX_PORTAL_MESSAGE_BYTES.
        receiver.grant("world-a");
        let r2 = check_portal_message(&sender, &receiver, "world-a", "world-b", msg_bytes);
        if msg_bytes <= MAX_PORTAL_MESSAGE_BYTES {
            prop_assert!(r2.is_ok());
            let audit = audit_for_send("world-a", "world-b", msg_bytes);
            prop_assert_eq!(audit.action, PORTAL_SEND_ACTION);
            prop_assert_eq!(audit.outcome, "accepted");
        } else {
            let err = r2.unwrap_err();
            let audit = audit_for_refusal(PORTAL_SEND_ACTION, &err, "world-a", "world-b", msg_bytes);
            prop_assert_eq!(
                err,
                PortalRefusal::MessageTooLarge {
                    bytes: msg_bytes,
                    max: MAX_PORTAL_MESSAGE_BYTES,
                }
            );
            prop_assert_eq!(audit.outcome, "refused");
        }

        // Revoking receiver flips to PeerRevoked (distinct from PeerNotGranted).
        prop_assert!(receiver.revoke("world-a"));
        prop_assert_eq!(
            check_portal_message(&sender, &receiver, "world-a", "world-b", 1),
            Err(PortalRefusal::PeerRevoked {
                peer: "world-a".to_owned(),
            })
        );

        // Rate window admits PORTAL_RATE_LIMIT times then refuses until window elapses.
        let mut window = PortalRateWindow::new();
        for i in 0..PORTAL_RATE_LIMIT {
            prop_assert!(window.admit(base_ms + u64::from(i)).is_ok());
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        prop_assert_eq!(
            window.admit(base_ms + u64::from(PORTAL_RATE_LIMIT)),
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        prop_assert!(window.admit(base_ms + PORTAL_RATE_WINDOW_MS).is_ok());
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn storage_needs_kind_roundtrip_and_toml_validation(
        total_bytes in 1_024_u64..100_000,
        extra_bytes in 1_u64..10_000,
        loc_idx in 0_usize..LOCATION_FIELDS.len(),
    ) {
        for kind in NeedKind::ALL {
            prop_assert_eq!(NeedKind::parse(kind.as_str()), Some(kind));
        }
        for ord in JournalOrdering::ALL {
            prop_assert_eq!(JournalOrdering::parse(ord.as_str()), Some(ord));
        }

        // Valid ephemeral scratch parses and marks is_ephemeral_only() == true.
        let valid_scratch = format!(
            "[storage.needs.tmp]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {total_bytes}\n"
        );
        let parsed = storage_needs_from_app_toml(&valid_scratch).unwrap();
        prop_assert!(!parsed.is_empty());
        prop_assert!(parsed.is_ephemeral_only());

        // Blob quota with max_object_bytes > max_total_bytes is refused.
        let bad_blob = format!(
            "[storage.needs.assets]\nkind = \"blob_quota\"\nscope = \"world\"\nmax_total_bytes = {total_bytes}\nmax_object_bytes = {}\naccess = \"private_world\"\nrange_read = false\n",
            total_bytes + extra_bytes
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&bad_blob),
            Err(StorageNeedsError::ObjectExceedsTotal {
                need: "assets".to_owned(),
            })
        );

        // Forbidden location/backend field is refused with LocationField.
        let loc_field = LOCATION_FIELDS[loc_idx];
        let with_loc = format!(
            "[storage.needs.tmp]\nkind = \"ephemeral_session_scratch\"\nmax_bytes = {total_bytes}\n{loc_field} = \"bad\"\n"
        );
        prop_assert_eq!(
            storage_needs_from_app_toml(&with_loc),
            Err(StorageNeedsError::LocationField {
                need: "tmp".to_owned(),
                field: loc_field.to_owned(),
            })
        );
    }
}
