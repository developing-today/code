//! Property-based tests for `attachment_dispatch`, `multi_transport`, and
//! `world_net::route_frame` (Wave 5 #3 audit, Refs #20785).

#![allow(missing_docs)]

use std::collections::{BTreeMap, BTreeSet};

use id_caps::library_attach::{EntityRecord, LibraryOffer, LibraryVersion};
use id_worlds::attachment_dispatch::{AttachmentDispatch, InvocationRefusal};
use id_worlds::multi_transport::{
    AsymmetricRoutePolicy, CarrierKind, JoinAccess, StoreAndForwardEnvelope, TransportError,
    WorldJoinPolicy, verify_store_and_forward_receipt,
};
use id_worlds::world_net::{WORLD_ALPN, route_frame};
use proptest::prelude::*;

fn carrier_from_idx(idx: u8) -> CarrierKind {
    match idx % 7 {
        0 => CarrierKind::Gopher,
        1 => CarrierKind::Telnet,
        2 => CarrierKind::SneakernetBundle,
        3 => CarrierKind::GeminiTls,
        4 => CarrierKind::Https,
        5 => CarrierKind::Ssh,
        _ => CarrierKind::IrohQuic,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_attachment_dispatch_tick_boundary_and_snapshot_isolation(
        entity_id in "[a-z][a-z0-9_-]{0,15}",
        library_id in "[a-z][a-z0-9_-]{0,15}",
        actor in "[a-z][a-z0-9_-]{0,15}",
        cap in "[a-z][a-z0-9_.:-]{1,15}",
    ) {
        let mut ceiling = BTreeSet::new();
        ceiling.insert(cap.clone());

        let mut class_authors = BTreeSet::new();
        class_authors.insert(actor.clone());
        let mut attach_capable = BTreeMap::new();
        attach_capable.insert("actor".to_owned(), class_authors);

        let mut dispatch = AttachmentDispatch::new(ceiling, attach_capable);
        let mut held_caps = BTreeSet::new();
        held_caps.insert(cap.clone());
        dispatch.register_entity(EntityRecord {
            entity_id: entity_id.clone(),
            class: "actor".to_owned(),
            owner: actor.clone(),
            held_caps,
        });

        // Before attach, resolution fails closed.
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve(&entity_id, &library_id).is_none());
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );

        let Ok(version) = LibraryVersion::parse("1.0.0") else {
            prop_assert!(false, "static semver 1.0.0 must parse");
            return Ok(());
        };
        let mut requirements = BTreeSet::new();
        requirements.insert(cap);
        let offer = LibraryOffer {
            library_id: library_id.clone(),
            version,
            requirements,
            declares_migration: false,
        };

        // Staging an attach must not become visible until begin_tick().
        prop_assert!(dispatch.attach(&actor, &entity_id, offer).is_ok());
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_err());

        // Advancing the tick makes the attachment live.
        dispatch.begin_tick();
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));
        prop_assert!(dispatch.resolve_invocation(&entity_id, &library_id).is_ok());
        let prior_snapshot = dispatch.snapshot().clone();

        // Staging a detach keeps current tick live, and next tick detaches without mutating prior snapshots.
        prop_assert!(dispatch.detach(&actor, &entity_id, &library_id).is_ok());
        prop_assert!(dispatch.is_attached(&entity_id, &library_id));

        dispatch.begin_tick();
        prop_assert!(!dispatch.is_attached(&entity_id, &library_id));
        prop_assert_eq!(
            dispatch.resolve_invocation(&entity_id, &library_id),
            Err(InvocationRefusal::NotAttached {
                entity_id: entity_id.clone(),
                library_id: library_id.clone(),
            })
        );
        prop_assert!(prior_snapshot.is_attached(&entity_id, &library_id));
    }

    #[test]
    fn prop_multi_transport_policy_join_and_store_and_forward_invariants(
        min_idx in 0u8..7u8,
        read_idx in 0u8..7u8,
        write_idx in 0u8..7u8,
        env_idx in 0u8..7u8,
        allow_ro in any::<bool>(),
        is_write in any::<bool>(),
        is_revoked in any::<bool>(),
        cap_id in "[a-z0-9_-]{1,16}",
        payload in "[a-zA-Z0-9 _-]{0,32}",
    ) {
        let min_carrier = carrier_from_idx(min_idx);
        let read_carrier = carrier_from_idx(read_idx);
        let write_carrier = carrier_from_idx(write_idx);
        let env_carrier = carrier_from_idx(env_idx);

        prop_assert!(min_carrier.security_tier() <= 3);
        prop_assert_eq!(env_carrier.supports_writes(), !matches!(env_carrier, CarrierKind::Gopher));

        let policy = AsymmetricRoutePolicy {
            min_carrier,
            read_carrier,
            write_carrier,
        };
        let min_tier = min_carrier.security_tier();
        let expected_valid = read_carrier.security_tier() >= min_tier
            && write_carrier.security_tier() >= min_tier
            && write_carrier.supports_writes();
        prop_assert_eq!(policy.validate().is_ok(), expected_valid);

        let join_policy = WorldJoinPolicy {
            min_join_carrier: min_carrier,
            allow_read_only_below_min: allow_ro,
        };
        let join_res = join_policy.authorize_join(env_carrier);
        if env_carrier.security_tier() >= min_tier {
            prop_assert_eq!(join_res, Ok(JoinAccess::Full));
        } else if allow_ro {
            prop_assert_eq!(join_res, Ok(JoinAccess::ReadOnly));
        } else {
            prop_assert!(matches!(join_res, Err(TransportError::CarrierDowngrade { .. })), "assertion failed");
        }

        let envelope = StoreAndForwardEnvelope {
            envelope_id: "env-1".to_owned(),
            capability_id: cap_id.clone(),
            carrier: env_carrier,
            is_write,
            payload,
        };
        let mut revoked = BTreeSet::new();
        if is_revoked {
            revoked.insert(cap_id.clone());
        }
        let receipt_res = verify_store_and_forward_receipt(&envelope, &policy, &revoked);
        if is_revoked {
            prop_assert_eq!(receipt_res, Err(TransportError::CapabilityRevoked(cap_id)));
        } else if is_write {
            prop_assert_eq!(receipt_res, policy.authorize_write(env_carrier));
        } else if env_carrier.security_tier() < min_tier {
            prop_assert!(matches!(receipt_res, Err(TransportError::CarrierDowngrade { .. })), "assertion failed");
        } else {
            prop_assert_eq!(receipt_res, Ok(()));
        }
    }

    #[test]
    fn prop_world_net_route_frame_inserts_world_only_on_objects(
        key in "[a-z][a-z0-9_]{0,12}",
        val in "[a-zA-Z0-9 _-]{0,24}",
        world_name in "[a-z0-9_-]{1,24}",
    ) {
        prop_assert!(!WORLD_ALPN.is_empty());

        let mut map = serde_json::Map::new();
        map.insert(key.clone(), serde_json::Value::String(val.clone()));
        let obj = serde_json::Value::Object(map);

        // With None, frame serializes identically without injecting "world".
        prop_assert_eq!(route_frame(&obj, None), obj.to_string());

        // With Some(world), JSON objects receive/overwrite the "world" field while keeping other keys.
        let routed = route_frame(&obj, Some(&world_name));
        let parsed: Result<serde_json::Value, _> = serde_json::from_str(&routed);
        prop_assert!(parsed.is_ok());
        if let Ok(parsed_val) = parsed {
            prop_assert_eq!(
                parsed_val.get("world").and_then(serde_json::Value::as_str),
                Some(world_name.as_str())
            );
            if key != "world" {
                prop_assert_eq!(
                    parsed_val.get(&key).and_then(serde_json::Value::as_str),
                    Some(val.as_str())
                );
            }
        }

        // Non-object JSON values pass through unchanged even when Some(world) is supplied.
        let scalar = serde_json::Value::String(val);
        prop_assert_eq!(route_frame(&scalar, Some(&world_name)), scalar.to_string());
    }
}
