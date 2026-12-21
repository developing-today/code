//! A separately operated UDP service. The Mainline DHT socket in 0.8 can
//! only bind wildcard IPv4. Use the upstream index store and protocol over
//! an exact Tokio bind instead. No DHT, broadcast, or implicit registration.

use std::{
    collections::HashMap,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    time::Duration,
};

use anyhow::Result;
use iroh_mainline_endpoint_discovery::SignedRecord;
use tokio::{net::UdpSocket, time::Instant};
use udp_addr_index::{Limits, Server};
use udp_addr_index_proto::{MAX_DGRAM, Proto, Request, RequestV1, Response, ResponseV1, Token};

const CHALLENGE_TTL: Duration = Duration::from_secs(30);

struct Index {
    server: Server,
    challenges: HashMap<SocketAddrV4, (Instant, Token)>,
    window: Instant,
    count: usize,
    sources: HashMap<Ipv4Addr, usize>,
}

impl Index {
    fn new() -> Self {
        Self {
            server: Server::new(Limits {
                max_entries: 8192,
                ..Limits::default()
            }),
            challenges: HashMap::new(),
            window: Instant::now(),
            count: 0,
            sources: HashMap::new(),
        }
    }

    fn answer(&mut self, from: SocketAddrV4, data: &[u8]) -> Option<Proto> {
        let now = Instant::now();
        if now.duration_since(self.window) >= Duration::from_secs(1) {
            self.window = now;
            self.sources.clear();
            self.count = 0;
            self.challenges.retain(|_, (expires, _)| *expires > now);
        }
        if self.count >= 1024 {
            return None;
        }
        let source = self.sources.entry(*from.ip()).or_default();
        if *source >= 50 {
            return None;
        }
        *source += 1;
        self.count += 1;
        let Proto::Request(Request::V1(request)) = Proto::decode(data)? else {
            return None;
        };
        let reply = match request {
            RequestV1::Prepare { tx, .. } => {
                if self.challenges.len() >= 4096 {
                    return None;
                }
                let token: Token = rand::random();
                self.challenges.insert(from, (now + CHALLENGE_TTL, token));
                ResponseV1::Prepared {
                    tx,
                    addr: from,
                    token,
                }
            }
            RequestV1::Put { tx, token, value } => {
                // Require a fresh, single-use challenge from this exact UDP
                // socket before accepting a canonical, signed endpoint record.
                let (expires, expected) = self.challenges.get(&from)?;
                if *expires <= now || blake3::hash(expected) != blake3::hash(&token) {
                    return None;
                }
                self.challenges.remove(&from);
                let record = SignedRecord::decode(&value, from)?;
                if record.encode() != value {
                    return None;
                }
                self.server.put_local(from, value).ok()?;
                ResponseV1::Stored { tx, addr: from }
            }
            RequestV1::Get { tx, addr } => ResponseV1::Value {
                tx,
                addr,
                value: self.server.get_local(addr),
            },
        };
        Some(Proto::Response(Response::V1(reply)))
    }
}

/// Run until cancelled. Bind a UDP socket explicitly before calling this
/// function. No private files, user data, or store paths are involved.
pub async fn serve(socket: UdpSocket) -> Result<()> {
    let mut index = Index::new();
    let mut input = [0; MAX_DGRAM + 1];
    let mut output = [0; MAX_DGRAM];
    loop {
        let (size, from) = socket.recv_from(&mut input).await?;
        let SocketAddr::V4(addr) = from else { continue };
        if let Some(answer) = index.answer(addr, &input[..size])
            && let Ok(reply) = answer.encode(&mut output)
            && reply.len() <= size
        {
            let _ = socket.send_to(reply, from).await;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn packet(request: RequestV1) -> Vec<u8> {
        Proto::Request(Request::V1(request))
            .encode(&mut [0; MAX_DGRAM])
            .unwrap()
            .to_vec()
    }

    #[tokio::test(start_paused = true)]
    async fn test_public_directory_udp_challenge() -> Result<()> {
        // Oracle: only the challenged socket may publish once, before expiry,
        // and only for a record signed over that same socket.
        let mut index = Index::new();
        let from: SocketAddrV4 = "127.0.0.1:1001".parse().unwrap();
        let other = "127.0.0.1:1002".parse().unwrap();
        let challenge = packet(RequestV1::Prepare {
            tx: 1,
            padding: [0; 24],
        });
        let key = iroh::SecretKey::generate();
        let value = SignedRecord::sign(&key, from).encode();
        for mode in 0..3 {
            let Some(Proto::Response(Response::V1(ResponseV1::Prepared { token, .. }))) =
                index.answer(from, &challenge)
            else {
                anyhow::bail!("missing challenge")
            };
            let put = packet(RequestV1::Put {
                tx: 2,
                token,
                value: value.clone(),
            });
            assert!(index.answer(other, &put).is_none());
            match mode {
                0 => {
                    tokio::time::advance(CHALLENGE_TTL).await;
                    assert!(index.answer(from, &put).is_none());
                }
                1 => {
                    let bad = packet(RequestV1::Put {
                        tx: 3,
                        token,
                        value: vec![0; 64],
                    });
                    assert!(index.answer(from, &bad).is_none());
                }
                _ => {
                    assert!(index.answer(from, &put).is_some());
                    assert!(index.answer(from, &put).is_none());
                }
            }
        }
        assert_eq!(index.server.get_local(from), Some(value));
        Ok(())
    }
}
