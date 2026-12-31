//! Cross-module property-based tests for `membrane`, `portal`, and `parcel`
//! OCapN boundary, transitive revocation, and strict attenuation invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::membrane::{Boundary, HandleId, Membrane, MembraneError};
use id_caps::parcel::{
    ActorGrant, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, WorldLayer, effective_at,
};
use id_caps::portal::{
    MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS, PORTAL_SEND_ACTION,
    PortalGrantState, PortalGrants, PortalRateWindow, PortalRefusal, audit_for_deliver,
    audit_for_refusal, audit_for_send, check_portal_message,
};
use id_caps::world_scopes::WorldScopes;
use proptest::prelude::*;

fn arb_boundary() -> impl Strategy<Value = Boundary> {
    prop::sample::select(vec![
        Boundary::Embed,
        Boundary::Integrate,
        Boundary::ExternalBridge,
    ])
}

fn arb_world_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

fn arb_hex_key() -> impl Strategy<Value = String> {
    any::<[u8; 32]>().prop_map(|bytes| bytes.iter().map(|b| format!("{b:02x}")).collect())
}

proptest! {
    #[test]
    fn prop_membrane_transitive_revocation_and_non_resurrection(
        boundaries in prop::collection::vec(arb_boundary(), 1..=7),
        revoke_idx_raw in 0usize..=7usize,
        unknown_offset in 1u64..=100u64,
    ) {
        let mut membrane = Membrane::new();
        let root = membrane.grant("world.read");
        let mut chain = vec![root];
        for (i, boundary) in boundaries.iter().enumerate() {
            let parent = *chain.last().unwrap_or(&root);
            let child = membrane
                .derive(parent, *boundary, &format!("cap.{i}"))
                .expect("deriving from live parent must succeed");
            prop_assert_eq!(membrane.parent(child), Some(parent));
            prop_assert_eq!(membrane.boundary(child), Some(*boundary));
            prop_assert_eq!(membrane.depth(child), Some(i + 1));
            prop_assert!(!membrane.is_root(child));
            chain.push(child);
        }

        prop_assert!(membrane.is_root(root));
        prop_assert_eq!(membrane.depth(root), Some(0));
        prop_assert_eq!(membrane.live_count() + membrane.revoked_count(), membrane.len());

        let revoke_idx = revoke_idx_raw % chain.len();
        let target = chain[revoke_idx];
        let revoked_set = membrane
            .revoke(target)
            .expect("revoking minted handle must succeed");
        let expected_revoked: BTreeSet<HandleId> = chain[revoke_idx..].iter().copied().collect();
        prop_assert_eq!(revoked_set, expected_revoked);

        for &h in &chain[..revoke_idx] {
            prop_assert!(membrane.is_live(h));
            prop_assert!(membrane.check(h).is_ok());
        }
        for &h in &chain[revoke_idx..] {
            prop_assert!(!membrane.is_live(h));
            prop_assert_eq!(membrane.check(h), Err(MembraneError::Revoked(h)));
            prop_assert_eq!(
                membrane.derive(h, Boundary::ExternalBridge, "cap.after"),
                Err(MembraneError::Revoked(h))
            );
        }

        // Idempotent second revocation returns empty set.
        let second = membrane
            .revoke(target)
            .expect("second revoke of minted handle stays Ok");
        prop_assert!(second.is_empty());

        // Unminted handle fails closed with UnknownHandle.
        let unknown = HandleId(membrane.len() as u64 + unknown_offset + 10);
        prop_assert_eq!(membrane.check(unknown), Err(MembraneError::UnknownHandle(unknown)));
        prop_assert_eq!(membrane.revoke(unknown), Err(MembraneError::UnknownHandle(unknown)));
    }

    #[test]
    fn prop_portal_mutual_grant_and_revocation_precedence(
        from_base in arb_world_name(),
        to_base in arb_world_name(),
        sender_state in prop::option::of(prop::sample::select(vec![
            PortalGrantState::Granted,
            PortalGrantState::Revoked,
        ])),
        receiver_state in prop::option::of(prop::sample::select(vec![
            PortalGrantState::Granted,
            PortalGrantState::Revoked,
        ])),
        msg_bytes in 0usize..=(MAX_PORTAL_MESSAGE_BYTES + 256),
    ) {
        let from = format!("w-from-{from_base}");
        let to = format!("w-to-{to_base}");

        let mut sender_grants = PortalGrants::new();
        sender_grants.restore_state(&to, sender_state);

        let mut receiver_grants = PortalGrants::new();
        receiver_grants.restore_state(&from, receiver_state);

        // Self-send always fails closed even if granted.
        let mut self_grants = PortalGrants::new();
        self_grants.grant(&from);
        prop_assert!(check_portal_message(&self_grants, &self_grants, &from, &from, 1).is_err());

        let result = check_portal_message(&sender_grants, &receiver_grants, &from, &to, msg_bytes);
        match (sender_state, receiver_state) {
            (Some(PortalGrantState::Revoked), _) => {
                prop_assert!(matches!(result, Err(PortalRefusal::SenderRevoked { .. })), "expected Err(PortalRefusal::SenderRevoked)");
            }
            (None, _) => {
                prop_assert!(matches!(result, Err(PortalRefusal::SenderNotGranted { .. })), "expected Err(PortalRefusal::SenderNotGranted)");
            }
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Revoked)) => {
                prop_assert!(matches!(result, Err(PortalRefusal::PeerRevoked { .. })), "expected Err(PortalRefusal::PeerRevoked)");
            }
            (Some(PortalGrantState::Granted), None) => {
                prop_assert!(matches!(result, Err(PortalRefusal::PeerNotGranted { .. })), "expected Err(PortalRefusal::PeerNotGranted)");
            }
            (Some(PortalGrantState::Granted), Some(PortalGrantState::Granted)) => {
                if msg_bytes > MAX_PORTAL_MESSAGE_BYTES {
                    prop_assert_eq!(
                        result.clone(),
                        Err(PortalRefusal::MessageTooLarge {
                            bytes: msg_bytes,
                            max: MAX_PORTAL_MESSAGE_BYTES,
                        })
                    );
                } else {
                    prop_assert!(result.is_ok());
                    let send_audit = audit_for_send(&from, &to, msg_bytes);
                    let deliver_audit = audit_for_deliver(&from, &to, msg_bytes);
                    prop_assert_eq!(send_audit.outcome, "accepted");
                    prop_assert_eq!(deliver_audit.outcome, "accepted");
                }
            }
        }

        if let Err(ref refusal) = result {
            let audit = audit_for_refusal(PORTAL_SEND_ACTION, refusal, &from, &to, msg_bytes);
            prop_assert_eq!(audit.outcome, "refused");
            prop_assert_eq!(audit.action, PORTAL_SEND_ACTION);
        }
    }

    #[test]
    fn prop_portal_rate_window_strict_ceiling_and_reset(
        t0 in 0u64..1_000_000_000u64,
        within_offset in 0u64..PORTAL_RATE_WINDOW_MS,
        after_offset in 0u64..PORTAL_RATE_WINDOW_MS,
    ) {
        let mut window = PortalRateWindow::new();
        for _ in 0..PORTAL_RATE_LIMIT {
            prop_assert!(window.admit(t0).is_ok());
        }
        prop_assert_eq!(window.admitted(), PORTAL_RATE_LIMIT);

        let blocked = window.admit(t0 + within_offset);
        prop_assert_eq!(
            blocked,
            Err(PortalRefusal::RateLimited {
                limit: PORTAL_RATE_LIMIT,
                window_ms: PORTAL_RATE_WINDOW_MS,
            })
        );

        let next_window_ts = t0 + PORTAL_RATE_WINDOW_MS + after_offset;
        prop_assert!(window.admit(next_window_ts).is_ok());
        prop_assert_eq!(window.admitted(), 1);
    }

    #[test]
    fn prop_parcel_attenuation_monotonicity_and_ban_enforcement(
        actor_key in arb_hex_key(),
        world_bits in 0u8..=0b111_1111u8,
        child_bits in 0u8..=0b111_1111u8,
        ban_at_child in any::<bool>(),
        now_ms in 0u64..10_000u64,
    ) {
        let world_scopes = WorldScopes::from_bits(world_bits).unwrap_or(WorldScopes::EMPTY);
        let child_scopes = WorldScopes::from_bits(child_bits).unwrap_or(WorldScopes::EMPTY);

        let mut parent_rooms = BTreeSet::new();
        parent_rooms.insert("room-a".to_owned());
        parent_rooms.insert("room-b".to_owned());

        let mut child_rooms = BTreeSet::new();
        child_rooms.insert("room-a".to_owned());

        let mut child_banned = BTreeSet::new();
        if ban_at_child {
            child_banned.insert(actor_key.clone());
        }

        let map = ParcelMap::new(vec![
            ParcelRecord {
                id: "outer".to_owned(),
                parent: None,
                rooms: parent_rooms,
                policy: ParcelPolicy {
                    scopes: Some(world_scopes),
                    script_caps: None,
                    asset_classes: None,
                    banned: BTreeSet::new(),
                },
            },
            ParcelRecord {
                id: "inner".to_owned(),
                parent: Some("outer".to_owned()),
                rooms: child_rooms,
                policy: ParcelPolicy {
                    scopes: Some(child_scopes),
                    script_caps: None,
                    asset_classes: None,
                    banned: child_banned,
                },
            },
        ])
        .expect("valid nested parcel map must construct");

        let world = WorldLayer {
            scopes: world_scopes,
            script_caps: BTreeSet::new(),
            banned: BTreeSet::new(),
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::all_recognized(),
            expiries_ms: Vec::new(),
        };

        let eff = effective_at(&map, "room-a", &world, &actor);
        // Strict attenuation: effective scopes can never exceed world_scopes.
        prop_assert!(world_scopes.contains(eff.scopes));
        // Any widening attempted by inner beyond world_scopes must be recorded in void.
        let attempted_extra = child_scopes.difference(world_scopes);
        if !attempted_extra.is_empty() {
            prop_assert!(
                eff.void.iter().any(|w| w.scopes.contains(attempted_extra)),
                "attempted scope widening must be recorded as void"
            );
        }
        if ban_at_child {
            prop_assert!(eff.banned_by.is_some());
            prop_assert!(!eff.allows(WorldScopes::JOIN, now_ms));
        }
    }

    #[test]
    fn prop_parcel_map_rejects_outside_parent_and_cycles(
        parent_id in "[a-z][a-z0-9_-]{1,10}",
        child_id in "[a-z][a-z0-9_-]{1,10}",
    ) {
        let p_id = format!("p-{parent_id}");
        let c_id = format!("c-{child_id}");

        // OutsideParent rejection
        let mut p_rooms = BTreeSet::new();
        p_rooms.insert("r1".to_owned());
        let mut c_rooms = BTreeSet::new();
        c_rooms.insert("r2".to_owned());
        let outside = ParcelMap::new(vec![
            ParcelRecord {
                id: p_id.clone(),
                parent: None,
                rooms: p_rooms.clone(),
                policy: ParcelPolicy::default(),
            },
            ParcelRecord {
                id: c_id.clone(),
                parent: Some(p_id.clone()),
                rooms: c_rooms,
                policy: ParcelPolicy::default(),
            },
        ]);
        prop_assert!(matches!(outside, Err(ParcelError::OutsideParent { .. })), "expected Err(ParcelError::OutsideParent)");

        // ParentCycle rejection
        let cycle = ParcelMap::new(vec![
            ParcelRecord {
                id: p_id.clone(),
                parent: Some(c_id.clone()),
                rooms: p_rooms.clone(),
                policy: ParcelPolicy::default(),
            },
            ParcelRecord {
                id: c_id.clone(),
                parent: Some(p_id.clone()),
                rooms: p_rooms,
                policy: ParcelPolicy::default(),
            },
        ]);
        prop_assert!(matches!(cycle, Err(ParcelError::ParentCycle(_))), "expected Err(ParcelError::ParentCycle)");

        // BadExtentSize rejection (empty room set)
        let empty_extent = ParcelMap::new(vec![ParcelRecord {
            id: p_id,
            parent: None,
            rooms: BTreeSet::new(),
            policy: ParcelPolicy::default(),
        }]);
        prop_assert!(matches!(empty_extent, Err(ParcelError::BadExtentSize(_))), "expected Err(ParcelError::BadExtentSize)");
    }
}
