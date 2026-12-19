//! `S5.16` genuine two-node loopback gossip discovery E2E test — zero DHT,
//! zero internet, zero relays (`presets::Minimal`, `RelayMode::Disabled`,
//! `MemoryLookup` only). Exchanges real signed announcements over `GOSSIP_ALPN`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use futures_lite::StreamExt as _;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use iroh::{
    Endpoint,
    address_lookup::MemoryLookup,
    endpoint::{RelayMode, presets},
    protocol::Router,
};
use iroh_gossip::{
    api::Event,
    net::{GOSSIP_ALPN, Gossip},
    proto::TopicId,
};

fn udp_loopback_available() -> bool {
    let Ok(sock) = UdpSocket::bind("127.0.0.1:0") else {
        return false;
    };
    let Ok(addr) = sock.local_addr() else {
        return false;
    };
    if sock.set_read_timeout(Some(Duration::from_secs(1))).is_err() {
        return false;
    }
    if sock.send_to(b"probe", addr).is_err() {
        return false;
    }
    let mut buf = [0_u8; 8];
    matches!(sock.recv_from(&mut buf), Ok((5, _)) if &buf[..5] == b"probe")
}

fn signed_announcement(seed: u8, name: &str, node_id: [u8; 32]) -> Vec<u8> {
    let key = SigningKey::from_bytes(&[seed; 32]);
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: name.to_owned(),
        description: "loopback gossip discovery".to_owned(),
        subject: Subject::Endpoint {
            node_id,
            relay: None,
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["loopback".to_owned()],
        visibility: Visibility::Unlisted,
        issued_at: 1_700_000_000,
        expires_at: 1_700_003_600,
        seq: 1,
        facts_hash: None,
    };
    SignedAnnouncement::sign(&key, ann).unwrap().to_bytes().unwrap()
}

/// Oracle: two real loopback `iroh::Endpoint`s with `RelayMode::Disabled`,
/// zero DHT, and `GOSSIP_ALPN` exchange real `SignedAnnouncement` bytes and
/// verify each other's signatures while rejecting a tampered frame.
#[tokio::test]
async fn two_node_loopback_gossip_discovers_peers_without_dht() {
    if !udp_loopback_available() {
        eprintln!("skipping two_node_loopback_gossip_discovers_peers_without_dht: UDP loopback blocked");
        return;
    }

    let lookup_a = MemoryLookup::new();
    let lookup_b = MemoryLookup::new();

    let ep_a = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind_addr(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .address_lookup(lookup_a.clone())
        .bind()
        .await
        .unwrap();
    let ep_b = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind_addr(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .address_lookup(lookup_b.clone())
        .bind()
        .await
        .unwrap();

    // Pure local address knowledge (no DNS, no pkarr, no DHT).
    lookup_a.add_endpoint_info(ep_b.addr());
    lookup_b.add_endpoint_info(ep_a.addr());

    let gossip_a = Gossip::builder().spawn(ep_a.clone());
    let gossip_b = Gossip::builder().spawn(ep_b.clone());

    let router_a = Router::builder(ep_a.clone())
        .accept(GOSSIP_ALPN, gossip_a.clone())
        .spawn();
    let router_b = Router::builder(ep_b.clone())
        .accept(GOSSIP_ALPN, gossip_b.clone())
        .spawn();

    let topic = TopicId::from_bytes(*blake3::hash(b"id-s5-16-loopback-gossip-test").as_bytes());
    let sub_a = gossip_a.subscribe(topic, vec![ep_b.id()]).await.unwrap();
    let sub_b = gossip_b.subscribe(topic, vec![ep_a.id()]).await.unwrap();
    let (tx_a, mut rx_a) = sub_a.split();
    let (tx_b, mut rx_b) = sub_b.split();

    tokio::time::timeout(Duration::from_secs(10), async {
        rx_a.joined().await.unwrap();
        rx_b.joined().await.unwrap();
    })
    .await
    .expect("two loopback gossip nodes failed to join");

    let ann_a_bytes = signed_announcement(0x11, "node-a", *ep_a.id().as_bytes());
    let ann_b_bytes = signed_announcement(0x22, "node-b", *ep_b.id().as_bytes());
    let mut forged = ann_a_bytes.clone();
    if let Some(last) = forged.last_mut() {
        *last ^= 0xFF;
    }

    // Send forged frame first, then valid signed announcement.
    tx_a.broadcast(forged.into()).await.unwrap();
    tx_a.broadcast(ann_a_bytes.clone().into()).await.unwrap();
    tx_b.broadcast(ann_b_bytes.clone().into()).await.unwrap();

    let (saw_a_on_b, rejected_forged) = tokio::time::timeout(Duration::from_secs(10), async {
        let mut saw_valid = false;
        let mut saw_forged_rejected = false;
        while let Some(evt) = rx_b.next().await {
            if let Ok(Event::Received(msg)) = evt {
                match SignedAnnouncement::from_bytes(&msg.content)
                    .and_then(|signed| signed.verify().map(|()| signed))
                {
                    Ok(verified) if verified.announcement.name == "node-a" => {
                        assert_eq!(
                            verified.announcement.subject,
                            Subject::Endpoint {
                                node_id: *ep_a.id().as_bytes(),
                                relay: None,
                            }
                        );
                        saw_valid = true;
                        break;
                    }
                    Err(_) => saw_forged_rejected = true,
                    Ok(_) => {}
                }
            }
        }
        (saw_valid, saw_forged_rejected)
    })
    .await
    .expect("node-b timed out waiting for node-a gossip announcement");

    let saw_b_on_a = tokio::time::timeout(Duration::from_secs(10), async {
        while let Some(evt) = rx_a.next().await {
            if let Ok(Event::Received(msg)) = evt
                && let Ok(verified) = SignedAnnouncement::from_bytes(&msg.content)
                    .and_then(|signed| signed.verify().map(|()| signed))
                && verified.announcement.name == "node-b"
            {
                assert_eq!(
                    verified.announcement.subject,
                    Subject::Endpoint {
                        node_id: *ep_b.id().as_bytes(),
                        relay: None,
                    }
                );
                return true;
            }
        }
        false
    })
    .await
    .expect("node-a timed out waiting for node-b gossip announcement");

    assert!(saw_a_on_b);
    assert!(rejected_forged, "forged announcement should have been rejected");
    assert!(saw_b_on_a);

    router_a.shutdown().await.unwrap();
    router_b.shutdown().await.unwrap();
}
