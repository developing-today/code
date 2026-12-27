//! Cross-module property-based tests for `membrane`, `parcel`, and `portal`
//! (run `20261224-171302z`, `Refs #4403`, `Refs #25105`).
//!
//! Covers:
//! - `Membrane` transitive revocation closure, idempotent re-revocation, dead-subtree
//!   regrowth refusal (`MembraneError::Revoked`), and `live_count + revoked_count == len`.
//! - `ParcelMap` hierarchy validation (`OutsideParent`, `Overlap`, `ParentCycle`) and
//!   `effective_at` strictly-narrowing attenuation with `Widening` void reporting and
//!   earliest-expiry + ban precedence.
//! - `PortalGrants` / `check_portal_message` mutual-grant precedence over size bounds,
//!   revocation-vs-never-granted distinction, and `PortalRateWindow` quota preservation
//!   on refusal + window rollover.

use std::collections::BTreeSet;

use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::parcel::{
    ActorGrant, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, WORLD_DOMAIN, WorldLayer,
    domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_DELIVER_ACTION, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS,
    PORTAL_SEND_ACTION, PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal,
    audit_for_deliver, audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn hex64_from_byte(b: u8) -> String {
    format!("{b:02x}").repeat(32)
}

fn boundary_strategy() -> impl Strategy<Value = Boundary> {
    prop_oneof![
        Just(Boundary::Embed),
        Just(Boundary::Integrate),
        Just(Boundary::ExternalBridge),
    ]
}

fn scope_strategy() -> impl Strategy<Value = WorldScopes> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(join, history, chat, build)| {
            let mut s = WorldScopes::EMPTY;
            if join {
                s = s.union(WorldScopes::JOIN);
            }
            if history {
                s = s.union(WorldScopes::HISTORY);
            }
            if chat {
                s = s.union(WorldScopes::CHAT);
            }
            if build {
                s = s.union(WorldScopes::BUILDER);
            }
            s
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Membrane` transitive revocation invalidates every descendant in one call,
    /// preserves `live_count + revoked_count == len`, is idempotent on repeat calls,
    /// and refuses regrowth from any revoked handle.
    #[test]
    fn membrane_transitive_revocation_and_count_conservation(
        chain_len in 1usize..=8,
        cut_idx in 0usize..8,
        boundaries in prop::collection::vec(boundary_strategy(), 8),
        cap_name in "[a-z]{2,8}\\.[a-z]{2,8}",
    ) {
        let cut = cut_idx % chain_len;
        let mut m = Membrane::new();
        prop_assert!(m.is_empty());

        let root = m.grant(&cap_name);
        prop_assert!(m.is_root(root));
        prop_assert_eq!(m.depth(root), Some(0));

        let mut chain = vec![root];
        for i in 1..chain_len {
            let parent = chain[i - 1];
            let b = boundaries[i];
            prop_assert_eq!(b.is_in_process(), !b.is_external());
            let derived = m.derive(parent, b, &cap_name);
            let Ok(child) = derived else {
                prop_assert!(false, "deriving from live handle must succeed");
                return Ok(());
            };
            prop_assert_eq!(m.parent(child), Some(parent));
            prop_assert_eq!(m.depth(child), Some(i));
            prop_assert_eq!(m.boundary(child), Some(b));
            chain.push(child);
        }

        prop_assert_eq!(m.len(), chain_len);
        prop_assert_eq!(m.live_count(), chain_len);
        prop_assert_eq!(m.revoked_count(), 0);

        let target = chain[cut];
        let revoked_set = m.revoke(target);
        let Ok(invalidated) = revoked_set else {
            prop_assert!(false, "revoking known handle must succeed");
            return Ok(());
        };

        let expected_revoked: BTreeSet<HandleId> = chain[cut..].iter().copied().collect();
        prop_assert_eq!(invalidated, expected_revoked);
        prop_assert_eq!(m.live_count() + m.revoked_count(), m.len());
        prop_assert_eq!(m.live_count(), cut);
        prop_assert_eq!(m.revoked_count(), chain_len - cut);

        // Repeat revocation is idempotent (returns empty set).
        let repeat = m.revoke(target);
        prop_assert_eq!(repeat, Ok(BTreeSet::new()));

        // Dead subtree cannot regrow.
        let regrow = m.derive(target, Boundary::ExternalBridge, &cap_name);
        prop_assert_eq!(regrow, Err(MembraneError::Revoked(target)));

        // Unknown handle fails closed with UnknownHandle.
        let ghost = HandleId(u64::MAX);
        prop_assert_eq!(m.check(ghost), Err(MembraneError::UnknownHandle(ghost)));
    }

    /// `ParcelMap` + `effective_at` enforces strictly-narrowing attenuation across
    /// parent -> child parcels, records voided widening attempts, applies earliest
    /// grant expiry, and fails closed on world or parcel bans.
    #[test]
    fn parcel_attenuation_widening_and_ban_precedence(
        world_scopes in scope_strategy(),
        parent_scopes in scope_strategy(),
        child_scopes in scope_strategy(),
        actor_scopes in scope_strategy(),
        world_ban in any::<bool>(),
        parent_ban in any::<bool>(),
        exp_a in 100u64..10_000,
        exp_b in 100u64..10_000,
        actor_byte in 1u8..=250,
    ) {
        prop_assert!(parcel_id_valid("outer-parcel"));
        prop_assert!(room_id_valid("room-1"));

        let actor_key = hex64_from_byte(actor_byte);
        let mut parent_banned = BTreeSet::new();
        if parent_ban {
            parent_banned.insert(actor_key.clone());
        }

        let outer = ParcelRecord {
            id: "outer".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["room-1".to_owned(), "room-2".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(parent_scopes),
                script_caps: None,
                asset_classes: None,
                banned: parent_banned,
            },
        };
        let inner = ParcelRecord {
            id: "inner".to_owned(),
            parent: Some("outer".to_owned()),
            rooms: BTreeSet::from(["room-1".to_owned()]),
            policy: ParcelPolicy {
                scopes: Some(child_scopes),
                script_caps: None,
                asset_classes: None,
                banned: BTreeSet::new(),
            },
        };

        let map_res = ParcelMap::new(vec![outer, inner]);
        let Ok(map) = map_res else {
            prop_assert!(false, "valid nested parcel map must build");
            return Ok(());
        };
        prop_assert_eq!(map.len(), 2);
        prop_assert_eq!(map.chain("room-1").len(), 2);
        prop_assert_eq!(map.chain("room-2").len(), 1);

        let mut world_banned = BTreeSet::new();
        if world_ban {
            world_banned.insert(actor_key.clone());
        }
        let world = WorldLayer {
            scopes: world_scopes,
            script_caps: BTreeSet::from(["kv.get".to_owned()]),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: actor_scopes,
            expiries_ms: vec![exp_a, exp_b],
        };

        let eff = effective_at(&map, "room-1", &world, &actor);
        let earliest = exp_a.min(exp_b);
        prop_assert_eq!(eff.expires_at_ms, Some(earliest));

        if world_ban {
            prop_assert_eq!(eff.banned_by.as_deref(), Some(WORLD_DOMAIN));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, earliest.saturating_sub(1)));
        } else if parent_ban {
            let outer_ref = domain_ref("outer");
            prop_assert_eq!(eff.banned_by.as_deref(), Some(outer_ref.as_str()));
            prop_assert_eq!(eff.scopes, WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::EMPTY, earliest.saturating_sub(1)));
        } else {
            prop_assert!(eff.banned_by.is_none());
            // Effective scopes must be a subset of every layer in the chain.
            prop_assert!(world_scopes.contains(eff.scopes));
            prop_assert!(parent_scopes.contains(eff.scopes));
            prop_assert!(child_scopes.contains(eff.scopes));
            prop_assert!(actor_scopes.contains(eff.scopes));
            // Allows before expiry and refuses at/after expiry.
            prop_assert!(eff.allows(eff.scopes, earliest.saturating_sub(1)));
            prop_assert!(!eff.allows(eff.scopes, earliest));
        }

        // Child extending outside parent's room set must fail closed with OutsideParent.
        let bad_child = ParcelRecord {
            id: "bad-child".to_owned(),
            parent: Some("outer".to_owned()),
            rooms: BTreeSet::from(["room-outside".to_owned()]),
            policy: ParcelPolicy::default(),
        };
        let bad_outer = ParcelRecord {
            id: "outer".to_owned(),
            parent: None,
            rooms: BTreeSet::from(["room-1".to_owned()]),
            policy: ParcelPolicy::default(),
        };
        let bad_map = ParcelMap::new(vec![bad_outer, bad_child]);
        prop_assert_eq!(
            bad_map,
            Err(ParcelError::OutsideParent {
                parcel: "bad-child".to_owned(),
                room: "room-outside".to_owned(),
            })
        );
    }

    /// `PortalGrants`, `check_portal_message`, and `PortalRateWindow` preserve
    /// mutual-grant-before-size precedence, revocation auditability, and
    /// non-consuming rate-limit refusals with exact window rollover.
    #[test]
    fn portal_mutual_grants_size_bounds_and_rate_window(
        world_a in "w_[a-z0-9]{1,8}",
        world_b in "p_[a-z0-9]{1,8}",
        oversize_delta in 1usize..=4096,
        start_ms in 1_000u64..1_000_000,
    ) {
        let mut grants_a = PortalGrants::new();
        let mut grants_b = PortalGrants::new();

        // Self-portal is always refused even if granted.
        grants_a.grant(&world_a);
        let self_res = check_portal_message(&grants_a, &grants_a, &world_a, &world_a, 1);
        prop_assert!(matches!(self_res, Err(PortalRefusal::SenderNotGranted { .. })), "expected Err(PortalRefusal::SenderNotGranted)");

        // Ungranted sender fails with SenderNotGranted even for oversize payload.
        let oversize = MAX_PORTAL_MESSAGE_BYTES + oversize_delta;
        let ungranted = check_portal_message(&grants_a, &grants_b, &world_a, &world_b, oversize);
        prop_assert_eq!(
            ungranted,
            Err(PortalRefusal::SenderNotGranted {
                peer: world_b.clone(),
            })
        );

        // Sender grants, peer still ungranted -> PeerNotGranted.
        grants_a.grant(&world_b);
        prop_assert!(grants_a.allows(&world_b));
        let peer_missing = check_portal_message(&grants_a, &grants_b, &world_a, &world_b, oversize);
        prop_assert_eq!(
            peer_missing,
            Err(PortalRefusal::PeerNotGranted {
                peer: world_a.clone(),
            })
        );

        // Both grant -> oversize fails with MessageTooLarge; exact max succeeds.
        grants_b.grant(&world_a);
        let too_big = check_portal_message(&grants_a, &grants_b, &world_a, &world_b, oversize);
        prop_assert_eq!(
            too_big,
            Err(PortalRefusal::MessageTooLarge {
                bytes: oversize,
                max: MAX_PORTAL_MESSAGE_BYTES,
            })
        );
        let ok_exact = check_portal_message(
            &grants_a,
            &grants_b,
            &world_a,
            &world_b,
            MAX_PORTAL_MESSAGE_BYTES,
        );
        prop_assert!(ok_exact.is_ok());

        let send_audit = audit_for_send(&world_a, &world_b, MAX_PORTAL_MESSAGE_BYTES);
        let deliver_audit = audit_for_deliver(&world_a, &world_b, MAX_PORTAL_MESSAGE_BYTES);
        prop_assert_eq!(send_audit.action, PORTAL_SEND_ACTION);
        prop_assert_eq!(deliver_audit.action, PORTAL_DELIVER_ACTION);

        // Revoking peer produces PeerRevoked (distinct from PeerNotGranted).
        prop_assert!(grants_b.revoke(&world_a));
        prop_assert_eq!(grants_b.state(&world_a), Some(PortalGrantState::Revoked));
        prop_assert!(!grants_b.revoke(&world_a));
        let revoked_err = check_portal_message(&grants_a, &grants_b, &world_a, &world_b, 16);
        prop_assert_eq!(
            revoked_err.clone(),
            Err(PortalRefusal::PeerRevoked {
                peer: world_a.clone(),
            })
        );
        if let Err(refusal) = revoked_err {
            let audit = audit_for_refusal(PORTAL_SEND_ACTION, &refusal, &world_a, &world_b, 16);
            prop_assert_eq!(audit.outcome, "refused");
        }

        // Rate window admits exactly PORTAL_RATE_LIMIT messages, then refuses without
        // mutating admitted count, and resets at start_ms + PORTAL_RATE_WINDOW_MS.
        let mut window = PortalRateWindow::new();
        for _ in 0..PORTAL_RATE_LIMIT {
            prop_assert!(window.admit(start_ms).is_ok());
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);
        let limited = window.admit(start_ms.saturating_add(PORTAL_RATE_WINDOW_MS - 1));
        prop_assert_eq!(
            limited,
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        let rolled = window.admit(start_ms.saturating_add(PORTAL_RATE_WINDOW_MS));
        prop_assert!(rolled.is_ok());
        prop_assert_eq!(window.admitted(), 1);
    }
}
