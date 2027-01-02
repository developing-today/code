//! Property-based tests for `id_sync::lan_ticket`.
//!
//! Covers `Shape2Ticket` expiry saturation, half-open `is_expired` boundaries,
//! `canonical_signing_bytes` domain prefixing and field sensitivity, `from_uri`
//! fail-closed prefix/decode rejection, and `LanGameDirectory` capacity clamping.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, LanTicketError, SHAPE2_TICKET_DOMAIN,
    SHAPE2_TICKET_URI_PREFIX, Shape2Ticket,
};
use proptest::prelude::*;

fn make_ticket(
    world_id: String,
    lan_addrs: Vec<SocketAddr>,
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2Ticket {
    Shape2Ticket {
        endpoint_ticket: "endpoint-placeholder".to_owned(),
        world_id,
        app_id: "app-test".to_owned(),
        instance_id: "inst-1".to_owned(),
        hosting_shape: "solo_lan".to_owned(),
        home_relay_urls: vec!["https://relay.example.org".to_owned()],
        lan_addrs,
        facts_hash: [7u8; 32],
        path_status,
        issued_at_ms,
        ttl_ms,
        signer_key: [1u8; 32],
        signature: [0u8; 64],
    }
}

#[test]
fn directory_default_and_zero_capacity_clamping() {
    let default_dir = LanGameDirectory::default();
    assert_eq!(default_dir.max_entries(), DEFAULT_LAN_DIRECTORY_CAPACITY);
    assert!(default_dir.is_empty());
    assert_eq!(default_dir.len(), 0);

    let zero_dir = LanGameDirectory::new(0);
    assert_eq!(zero_dir.max_entries(), 1);
    assert!(zero_dir.is_empty());
}

proptest! {
    #[test]
    fn shape2_ticket_expiry_saturates_and_uses_half_open_boundary(
        issued_at_ms in any::<u64>(),
        ttl_ms in any::<u64>(),
    ) {
        let ticket = make_ticket(
            "world-a".to_owned(),
            Vec::new(),
            ConnectionPathKind::LanDirect,
            issued_at_ms,
            ttl_ms,
        );
        let expected_expiry = issued_at_ms.saturating_add(ttl_ms);
        prop_assert_eq!(ticket.expires_at_ms(), expected_expiry);
        prop_assert!(ticket.is_expired(expected_expiry));
        prop_assert!(ticket.is_expired(expected_expiry.saturating_add(1)));
        if expected_expiry > 0 {
            prop_assert!(!ticket.is_expired(expected_expiry - 1));
        }
    }

    #[test]
    fn shape2_ticket_canonical_signing_bytes_domain_prefixed_and_sensitive(
        world_a in "[a-z0-9-]{1,16}",
        world_b in "[a-z0-9-]{1,16}",
        v4_octets in any::<[u8; 4]>(),
        v6_octets in any::<[u8; 16]>(),
        port in any::<u16>(),
        issued_at_ms in 0u64..1_000_000,
        ttl_ms in 1u64..1_000_000,
    ) {
        prop_assume!(world_a != world_b);

        let addr_v4 = SocketAddr::new(IpAddr::V4(Ipv4Addr::from(v4_octets)), port);
        let addr_v6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::from(v6_octets)), port);

        let t_a = make_ticket(
            world_a,
            vec![addr_v4],
            ConnectionPathKind::LanDirect,
            issued_at_ms,
            ttl_ms,
        );
        let bytes_a = t_a.canonical_signing_bytes();
        prop_assert!(bytes_a.starts_with(SHAPE2_TICKET_DOMAIN));
        prop_assert_eq!(t_a.canonical_signing_bytes(), bytes_a.clone());

        let t_world = make_ticket(
            world_b,
            vec![addr_v4],
            ConnectionPathKind::LanDirect,
            issued_at_ms,
            ttl_ms,
        );
        prop_assert_ne!(bytes_a.clone(), t_world.canonical_signing_bytes());

        let t_v6 = make_ticket(
            t_a.world_id.clone(),
            vec![addr_v6],
            ConnectionPathKind::LanDirect,
            issued_at_ms,
            ttl_ms,
        );
        prop_assert_ne!(bytes_a.clone(), t_v6.canonical_signing_bytes());

        let t_relay_path = make_ticket(
            t_a.world_id,
            vec![addr_v4],
            ConnectionPathKind::EncryptedRelay,
            issued_at_ms,
            ttl_ms,
        );
        prop_assert_ne!(bytes_a, t_relay_path.canonical_signing_bytes());
    }

    #[test]
    fn shape2_ticket_from_uri_fails_closed_on_bad_prefix_or_payload(
        bad_prefix in "[a-z]{1,8}://[a-z0-9]{1,16}",
        bad_b64 in "[!@#$%^&*()]{1,16}",
    ) {
        prop_assume!(!bad_prefix.starts_with(SHAPE2_TICKET_URI_PREFIX));
        prop_assert_eq!(
            Shape2Ticket::from_uri(&bad_prefix, None),
            Err(LanTicketError::InvalidUriPrefix)
        );

        let bad_uri = format!("{SHAPE2_TICKET_URI_PREFIX}{bad_b64}");
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&bad_uri, None),
            Err(LanTicketError::DecodeError(_))
        ));
    }

    #[test]
    fn lan_game_directory_clamps_capacity_and_handles_empty_queries(
        cap in 0usize..512,
        world_id in "[a-z0-9-]{1,16}",
        instance_id in "[a-z0-9-]{1,16}",
        now_ms in any::<u64>(),
    ) {
        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap.max(1));
        prop_assert!(dir.is_empty());
        prop_assert_eq!(dir.len(), 0);
        prop_assert!(dir.list().is_empty());
        prop_assert!(dir.find_by_world(&world_id).is_empty());
        prop_assert!(dir.find_by_app("app-test").is_empty());
        prop_assert_eq!(dir.get(&world_id, &instance_id), None);
        prop_assert_eq!(dir.remove(&world_id, &instance_id), None);
        prop_assert_eq!(dir.evict_expired(now_ms), 0);
        prop_assert!(!dir.record_path_upgrade(
            &world_id,
            &instance_id,
            ConnectionPathKind::LanDirect,
            Some(5),
            None,
            now_ms,
        ));
    }
}
