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
    SignedAnnouncement::sign(&key, ann)
        .unwrap()
        .to_bytes()
        .unwrap()
}

/// Oracle: two real loopback `iroh::Endpoint`s with `RelayMode::Disabled`,
/// zero DHT, and `GOSSIP_ALPN` exchange real `SignedAnnouncement` bytes and
/// verify each other's signatures while rejecting a tampered frame.
#[tokio::test]
async fn two_node_loopback_gossip_discovers_peers_without_dht() {
    if !udp_loopback_available() {
        eprintln!(
            "skipping two_node_loopback_gossip_discovers_peers_without_dht: UDP loopback blocked"
        );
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
        let (ja, jb) = tokio::join!(rx_a.joined(), rx_b.joined());
        ja.unwrap();
        jb.unwrap();
    })
    .await
    .expect("two loopback gossip nodes failed to join");

    let ann_a_bytes = signed_announcement(0x11, "node-a", *ep_a.id().as_bytes());
    let ann_b_bytes = signed_announcement(0x22, "node-b", *ep_b.id().as_bytes());

    let mut forged_sig_parsed = SignedAnnouncement::from_bytes(&ann_a_bytes).unwrap();
    forged_sig_parsed.signature[63] ^= 0xFF;
    let forged_sig = forged_sig_parsed.to_bytes().unwrap();
    let parsed_sig = SignedAnnouncement::from_bytes(&forged_sig).unwrap();
    assert!(
        parsed_sig.verify().is_err(),
        "tampered signature must fail verify()"
    );

    let mut forged_name_parsed = SignedAnnouncement::from_bytes(&ann_a_bytes).unwrap();
    forged_name_parsed.announcement.name = "node-a-tampered".to_owned();
    let forged_name = forged_name_parsed.to_bytes().unwrap();
    let parsed_name = SignedAnnouncement::from_bytes(&forged_name).unwrap();
    assert!(
        parsed_name.verify().is_err(),
        "tampered name must fail verify()"
    );

    // Send forged frames first, then valid signed announcements.
    tx_a.broadcast(forged_sig.into()).await.unwrap();
    tx_a.broadcast(forged_name.into()).await.unwrap();
    tx_a.broadcast(ann_a_bytes.clone().into()).await.unwrap();
    tx_b.broadcast(ann_b_bytes.clone().into()).await.unwrap();

    let (saw_a_on_b, rejected_sig, rejected_name) =
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut saw_valid = false;
            let mut saw_bad_sig = false;
            let mut saw_bad_name = false;
            while let Some(evt) = rx_b.next().await {
                if let Ok(Event::Received(msg)) = evt {
                    let parsed = SignedAnnouncement::from_bytes(&msg.content)
                        .expect("all broadcast test frames must deserialize cleanly");
                    match parsed.verify() {
                        Ok(()) if parsed.announcement.name == "node-a" => {
                            assert_eq!(
                                parsed.announcement.subject,
                                Subject::Endpoint {
                                    node_id: *ep_a.id().as_bytes(),
                                    relay: None,
                                }
                            );
                            saw_valid = true;
                        }
                        Err(_) if parsed.announcement.name == "node-a-tampered" => {
                            saw_bad_name = true;
                        }
                        Err(_) => saw_bad_sig = true,
                        Ok(()) => {}
                    }
                    if saw_valid && saw_bad_sig && saw_bad_name {
                        break;
                    }
                }
            }
            (saw_valid, saw_bad_sig, saw_bad_name)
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
    assert!(
        rejected_sig,
        "forged signature announcement should have failed verify()"
    );
    assert!(
        rejected_name,
        "forged name announcement should have failed verify()"
    );
    assert!(saw_b_on_a);

    router_a.shutdown().await.unwrap();
    router_b.shutdown().await.unwrap();
}
