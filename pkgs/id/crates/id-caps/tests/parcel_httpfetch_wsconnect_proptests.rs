//! Property-based tests for `parcel`, `http_fetch_url`, and `ws_connect`.

use std::collections::BTreeSet;

use id_caps::http_fetch_url::{
    HttpFetchSource, http_fetch_entry_admits, http_fetch_source_admits, normalize_http_fetch_host,
    validate_http_fetch_entry, validate_http_fetch_url,
};
use id_caps::parcel::{
    ActorGrant, ParcelError, ParcelMap, ParcelPolicy, ParcelRecord, WORLD_DOMAIN, WorldLayer,
    account_key_valid, domain_ref, effective_at, parcel_id_valid, room_id_valid,
};
use id_caps::world_scopes::WorldScopes;
use id_caps::ws_connect::{
    MAX_WS_CLIENT_MESSAGE_BYTES, MAX_WS_IDLE_TIMEOUT_MS, MIN_WS_IDLE_TIMEOUT_MS, NetProtocol,
    check_negotiated_protocol, net_entry_admits, validate_net_connect, validate_ws_connect,
    validate_ws_url, ws_entry_admits,
};
use proptest::prelude::*;
use serde_json::json;

fn hex_key(byte: u8) -> String {
    let pair = format!("{byte:02x}");
    pair.repeat(32)
}

proptest! {
    #[test]
    fn parcel_map_validation_and_monotonic_narrowing(
        parent_id in "[a-z][a-z0-9_-]{1,10}",
        child_suffix in "[a-z0-9]{1,8}",
        room_a in "[a-z][a-z0-9._-]{1,10}",
        room_b in "[a-z][a-z0-9._-]{1,10}",
        actor_byte in any::<u8>(),
        ban_world in any::<bool>(),
        ban_child in any::<bool>(),
        exp_a in 100_u64..10_000,
        exp_b in 100_u64..10_000,
        now_ms in 0_u64..12_000,
    ) {
        prop_assume!(room_a != room_b);
        let child_id = format!("{parent_id}-{child_suffix}");
        prop_assert!(parcel_id_valid(&parent_id));
        prop_assert!(room_id_valid(&room_a));
        let actor_key = hex_key(actor_byte);
        prop_assert!(account_key_valid(&actor_key));

        // Empty rooms are refused.
        let empty_rec = ParcelRecord {
            id: parent_id.clone(),
            parent: None,
            rooms: BTreeSet::new(),
            policy: ParcelPolicy::default(),
        };
        prop_assert_eq!(ParcelMap::new(vec![empty_rec]), Err(ParcelError::BadExtentSize(parent_id.clone())));

        // Child covering a room outside parent is refused.
        let p_only_a = ParcelRecord {
            id: parent_id.clone(),
            parent: None,
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy::default(),
        };
        let c_outside = ParcelRecord {
            id: child_id.clone(),
            parent: Some(parent_id.clone()),
            rooms: BTreeSet::from([room_b.clone()]),
            policy: ParcelPolicy::default(),
        };
        prop_assert_eq!(
            ParcelMap::new(vec![p_only_a, c_outside]),
            Err(ParcelError::OutsideParent {
                parcel: child_id.clone(),
                room: room_b.clone(),
            })
        );

        // Valid parent -> child where child attempts to widen scopes (adds CHAT beyond JOIN)
        // and script_caps (adds "http.fetch" beyond world's "kv.get").
        let parent_rec = ParcelRecord {
            id: parent_id.clone(),
            parent: None,
            rooms: BTreeSet::from([room_a.clone(), room_b.clone()]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::JOIN),
                script_caps: Some(BTreeSet::from(["kv.get".to_owned()])),
                asset_classes: Some(BTreeSet::from(["mesh".to_owned()])),
                banned: BTreeSet::new(),
            },
        };
        let mut child_banned = BTreeSet::new();
        if ban_child {
            child_banned.insert(actor_key.clone());
        }
        let child_rec = ParcelRecord {
            id: child_id.clone(),
            parent: Some(parent_id.clone()),
            rooms: BTreeSet::from([room_a.clone()]),
            policy: ParcelPolicy {
                scopes: Some(WorldScopes::GUEST),
                script_caps: Some(BTreeSet::from(["kv.get".to_owned(), "http.fetch".to_owned()])),
                asset_classes: Some(BTreeSet::from(["mesh".to_owned(), "audio".to_owned()])),
                banned: child_banned,
            },
        };
        let built = ParcelMap::new(vec![parent_rec, child_rec]);
        prop_assert!(built.is_ok());
        let Ok(map) = built else {
            return Ok(());
        };
        prop_assert_eq!(map.chain(&room_a).len(), 2);
        prop_assert_eq!(map.chain(&room_b).len(), 1);

        let mut world_banned = BTreeSet::new();
        if ban_world {
            world_banned.insert(actor_key.clone());
        }
        let world = WorldLayer {
            scopes: WorldScopes::GUEST,
            script_caps: BTreeSet::from(["kv.get".to_owned()]),
            banned: world_banned,
        };
        let actor = ActorGrant {
            key: actor_key,
            scopes: WorldScopes::GUEST,
            expiries_ms: vec![exp_a, exp_b],
        };
        let eff = effective_at(&map, &room_a, &world, &actor);

        // Attempted child widening is voided and recorded.
        prop_assert_eq!(eff.void.len(), 1);
        prop_assert_eq!(eff.void[0].domain.as_str(), domain_ref(&child_id));
        prop_assert!(eff.void[0].script_caps.contains("http.fetch"));
        prop_assert!(eff.void[0].asset_classes.contains("audio"));
        prop_assert_eq!(eff.script_caps.clone(), BTreeSet::from(["kv.get".to_owned()]));
        prop_assert_eq!(eff.expires_at_ms, Some(exp_a.min(exp_b)));

        if ban_world {
            prop_assert_eq!(eff.banned_by.as_deref(), Some(WORLD_DOMAIN));
            prop_assert_eq!(eff.scopes.clone(), WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::JOIN, now_ms));
        } else if ban_child {
            prop_assert_eq!(eff.banned_by.clone(), Some(domain_ref(&child_id)));
            prop_assert_eq!(eff.scopes.clone(), WorldScopes::EMPTY);
            prop_assert!(!eff.allows(WorldScopes::JOIN, now_ms));
        } else {
            prop_assert_eq!(eff.banned_by.clone(), None);
            prop_assert_eq!(eff.scopes.clone(), WorldScopes::JOIN);
            prop_assert_eq!(eff.allows(WorldScopes::JOIN, now_ms), now_ms < exp_a.min(exp_b));
            prop_assert!(!eff.allows(WorldScopes::CHAT, now_ms));
        }
    }

    #[test]
    fn http_fetch_url_normalization_entry_validation_and_port_admission(
        label in "[a-zA-Z]{2,10}",
        tld in "[a-z]{2,4}",
        custom_port in 1024_u16..65_000,
    ) {
        let host_raw = format!("{label}.{tld}.");
        let norm = normalize_http_fetch_host(&host_raw);
        prop_assert_eq!(norm.clone(), normalize_http_fetch_host(&norm));
        prop_assert!(!norm.ends_with('.'));
        prop_assert_eq!(norm.clone(), format!("{}.{}", label.to_ascii_lowercase(), tld));

        // Entry validation canonicalizes bare host and host:port, and rejects wildcards/schemes.
        prop_assert_eq!(validate_http_fetch_entry(&host_raw).ok(), Some(norm.clone()));
        let entry_with_port = format!("{label}.{tld}:{custom_port}");
        prop_assert_eq!(
            validate_http_fetch_entry(&entry_with_port).ok(),
            Some(format!("{norm}:{custom_port}"))
        );
        prop_assert!(validate_http_fetch_entry(&format!("*.{norm}")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_entry(&format!("https://{norm}")).is_err(), "condition must hold");

        // URL validation rejects non-http schemes and embedded credentials.
        let https_default = format!("https://{norm}/path");
        let https_custom = format!("https://{norm}:{custom_port}/path");
        prop_assert_eq!(validate_http_fetch_url(&https_default).ok(), Some(norm.clone()));
        prop_assert!(validate_http_fetch_url(&format!("ftp://{norm}/file")).is_err(), "condition must hold");
        prop_assert!(validate_http_fetch_url(&format!("https://user:pass@{norm}/")).is_err(), "condition must hold");

        // Bare host admits default port only, never custom port; explicit port admits custom port only.
        prop_assert!(http_fetch_entry_admits(&norm, &https_default));
        prop_assert!(!http_fetch_entry_admits(&norm, &https_custom));
        prop_assert!(http_fetch_entry_admits(&format!("{norm}:{custom_port}"), &https_custom), "condition must hold");
        prop_assert!(!http_fetch_entry_admits(&format!("{norm}:{custom_port}"), &https_default), "condition must hold");

        let src = HttpFetchSource {
            entry: norm.clone(),
            capture_lifetime_ms: Some(5_000),
        };
        prop_assert_eq!(
            http_fetch_source_admits(&src, &https_default),
            http_fetch_entry_admits(&norm, &https_default)
        );
    }

    #[test]
    fn ws_connect_and_net_connect_validation_boundaries(
        host_label in "[a-z]{2,10}",
        proto_a in "[a-z][a-z0-9._-]{1,10}",
        proto_b in "[a-z][a-z0-9._-]{1,10}",
        msg_bytes in 1_u32..=MAX_WS_CLIENT_MESSAGE_BYTES,
        idle_ms in MIN_WS_IDLE_TIMEOUT_MS..=MAX_WS_IDLE_TIMEOUT_MS,
        port in 1_u16..=65_535,
    ) {
        prop_assume!(proto_a != proto_b);
        let host = format!("{host_label}.example");
        let wss_url = format!("wss://{host}/sock");

        prop_assert_eq!(validate_ws_url(&wss_url), Some(host.clone()));
        prop_assert_eq!(validate_ws_url(&format!("{wss_url}#frag")), None);
        prop_assert_eq!(validate_ws_url(&format!("https://{host}/sock")), None);
        prop_assert!(ws_entry_admits(&host, &wss_url));
        prop_assert!(!ws_entry_admits(&format!("{host}:8443"), &wss_url), "condition must hold");

        let valid_args = json!({
            "url": wss_url,
            "protocols": [proto_a.clone(), proto_b.clone()],
            "max_message_bytes": msg_bytes,
            "idle_timeout_ms": idle_ms,
        });
        let parsed = validate_ws_connect(&valid_args);
        prop_assert!(parsed.is_ok());
        if let Ok(ws) = parsed {
            prop_assert_eq!(ws.host, host.clone());
            prop_assert_eq!(ws.max_message_bytes, msg_bytes);
            prop_assert_eq!(ws.idle_timeout_ms, idle_ms);
        }

        // Duplicate protocol and out-of-range bounds are refused.
        prop_assert!(validate_ws_connect(&json!({
            "url": format!("wss://{host}/sock"),
            "protocols": [proto_a.clone(), proto_a.clone()],
        })).is_err(), "condition must hold");
        prop_assert!(validate_ws_connect(&json!({
            "url": format!("wss://{host}/sock"),
            "max_message_bytes": 0,
        })).is_err(), "condition must hold");
        prop_assert!(validate_ws_connect(&json!({
            "url": format!("wss://{host}/sock"),
            "idle_timeout_ms": MIN_WS_IDLE_TIMEOUT_MS - 1,
        })).is_err(), "condition must hold");

        // Negotiated subprotocol check.
        let offered = vec![proto_a.clone()];
        prop_assert_eq!(check_negotiated_protocol(&offered, None), Ok(None));
        prop_assert_eq!(check_negotiated_protocol(&offered, Some(&proto_a)), Ok(Some(proto_a)));
        prop_assert!(check_negotiated_protocol(&offered, Some(&proto_b)).is_err());

        // net.connect requires non-zero port and explicit host:port allowlist entry.
        prop_assert!(validate_net_connect(&json!({ "host": host.clone(), "port": 0 })).is_err(), "condition must hold");
        let net_res = validate_net_connect(&json!({
            "host": host.clone(),
            "port": u32::from(port),
            "protocol": "tls",
        }));
        prop_assert!(net_res.is_ok());
        if let Ok(target) = net_res {
            prop_assert_eq!(target.protocol, NetProtocol::Tls);
            prop_assert!(net_entry_admits(&format!("{host}:{port}"), &target), "condition must hold");
            prop_assert!(!net_entry_admits(&host, &target));
        }
    }
}
