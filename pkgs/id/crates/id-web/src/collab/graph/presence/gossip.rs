//! One secret topic per session epoch. Only the trusted native embedder
//! distributes a fresh random epoch key to the cleared roster. A topic ID is
//! not a decryption key. Sign before sealing because a forwarding neighbor
//! need not be the original editor. Stop the entire epoch on any withdrawal.

use std::collections::BTreeMap;
use std::sync::{
    Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::Duration;

use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, Payload},
};
use anyhow::{Context as _, anyhow};
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use futures::StreamExt as _;
use hkdf::Hkdf;
use iroh::{Endpoint, EndpointId};
use iroh_gossip::{
    api::{Event, GossipSender, JoinOptions},
    net::Gossip,
    proto::TopicId,
};
use sha2::Sha256;
use tokio::{task::JoinHandle, time::timeout};

use super::*;

const MAX_PEERS: usize = 32;
const MAX_PACKET: usize = MAX_FRAME + 12 + 16 + 32 + 8 + 64;

/// A trusted, in-memory capability. Install a new random secret at every
/// authorized native node whenever an editor leaves or any grant changes.
/// Neither this object nor its inputs belong in the browser or directory.
pub struct GossipGrant {
    document: Weak<GraphDocument>,
    members: BTreeSet<Peer>,
    generation: watch::Receiver<u64>,
    retired: AtomicBool,
    topic: [u8; 32],
    cipher: Aes256Gcm,
}

impl GossipGrant {
    /// Supersede any prior topic on this document before admitting a roster.
    /// The embedding host provisions the same fresh 32 random bytes over
    /// its confidential authenticated channel to the named members only.
    pub fn rotate(
        document: &Arc<GraphDocument>,
        members: &[Peer],
        secret: [u8; 32],
    ) -> Result<Arc<Self>> {
        let _state = document.lock()?;
        document
            .presence
            .generation
            .send_modify(|n| *n = n.wrapping_add(1));
        ensure!(
            (1..=MAX_PEERS).contains(&members.len()) && secret != [0; 32],
            "invalid grant"
        );
        let roster: BTreeSet<_> = members.iter().copied().collect();
        ensure!(roster.len() == members.len(), "duplicate member");
        for member in &roster {
            document.readable(member)?;
            VerifyingKey::from_bytes(member)?;
        }
        let context = serde_json::to_vec(&("id/graph/presence/v1", &document.session, &roster))?;
        // hkdf-audit: info=graph presence topic and encryption key labels, scoped by session and roster
        let hk = Hkdf::<Sha256>::new(Some(&context), &secret);
        let mut topic = [0; 32];
        let mut key = [0; 32];
        // hkdf-audit: info=versioned graph presence discovery topic
        hk.expand(b"id/graph/presence/topic/v1", &mut topic)
            .map_err(|_| anyhow!("topic key"))?;
        // hkdf-audit: info=versioned graph presence encryption key
        hk.expand(b"id/graph/presence/aes-256-gcm/v1", &mut key)
            .map_err(|_| anyhow!("cursor key"))?;
        Ok(Arc::new(Self {
            document: Arc::downgrade(document),
            members: roster,
            generation: document.presence.generation.subscribe(),
            retired: AtomicBool::new(false),
            topic,
            cipher: Aes256Gcm::new(&key.into()),
        }))
    }

    fn current(&self) -> Result<Arc<GraphDocument>> {
        let doc = self.document.upgrade().context("session ended")?;
        if self.generation.has_changed()?
            || self.members.iter().any(|key| doc.readable(key).is_err())
        {
            self.retired.store(true, Ordering::Release);
        }
        ensure!(
            !self.retired.load(Ordering::Acquire),
            "presence epoch closed"
        );
        Ok(doc)
    }

    fn seal(&self, signer: &SigningKey, sequence: u64, frame: &[u8]) -> Result<Vec<u8>> {
        let mut body = self.topic.to_vec();
        body.extend_from_slice(signer.verifying_key().as_bytes());
        body.extend_from_slice(&sequence.to_be_bytes());
        body.extend_from_slice(frame);
        let signature = signer.sign(&body);
        body.extend_from_slice(&signature.to_bytes());
        let nonce: [u8; 12] = rand::random();
        let sealed = self
            .cipher
            .encrypt(
                &nonce.into(),
                Payload {
                    msg: &body[32..],
                    aad: &self.topic,
                },
            )
            .map_err(|_| anyhow!("seal cursor"))?;
        let mut packet = nonce.to_vec();
        packet.extend_from_slice(&sealed);
        Ok(packet)
    }

    fn receive(
        &self,
        packet: &[u8],
        local: Peer,
        seen: &mut BTreeMap<Peer, u64>,
    ) -> Result<Notice> {
        ensure!(
            (133..=MAX_PACKET).contains(&packet.len()),
            "invalid presence size"
        );
        let nonce: [u8; 12] = packet[..12].try_into()?;
        let body = self
            .cipher
            .decrypt(
                &nonce.into(),
                Payload {
                    msg: &packet[12..],
                    aad: &self.topic,
                },
            )
            .map_err(|_| anyhow!("seal mismatch"))?;
        let peer: Peer = body[..32].try_into()?;
        ensure!(
            self.members.contains(&peer) && peer != local,
            "unlisted sender"
        );
        let (data, signed) = body.split_at(body.len() - 64);
        let mut transcript = self.topic.to_vec();
        transcript.extend_from_slice(data);
        VerifyingKey::from_bytes(&peer)?
            .verify_strict(&transcript, &Signature::from_bytes(signed.try_into()?))?;
        let seq = u64::from_be_bytes(data[32..40].try_into()?);
        ensure!(seq > seen.get(&peer).copied().unwrap_or(0), "stale cursor");
        let message = cursor(&data[40..]).context("expected cursor")?;
        let doc = self.current()?;
        let notice = Notice::new(&doc, peer, message, || true)?;
        seen.insert(peer, seq);
        Ok(notice)
    }
}

/// One long-lived native presence node per local editor and epoch. Reuse
/// it across browser reconnects to retain per-sender replay protection.
pub struct GossipPeer {
    pub(crate) local: Peer,
    grant: Arc<GossipGrant>,
    signer: SigningKey,
    next: AtomicU64,
    sender: GossipSender,
    events: broadcast::Sender<Notice>,
    pump: JoinHandle<()>,
}

impl Drop for GossipPeer {
    fn drop(&mut self) {
        self.pump.abort();
    }
}

impl GossipPeer {
    pub(crate) fn matches(&self, local: Peer, target: &super::super::directory::Target) -> bool {
        self.local == local
            && self.grant.current().is_ok_and(|doc| {
                doc.session.doc == target.doc
                    && doc.session.session == target.session
                    && doc.session.host == id_core::hex::hex_encode(&target.host)
            })
    }

    /// Supply an explicitly configured, private gossip router. No public
    /// discovery, service or transport fallback is started by this method.
    pub async fn join(
        grant: Arc<GossipGrant>,
        gossip: &Gossip,
        endpoint: &Endpoint,
    ) -> Result<Self> {
        let local = *endpoint.id().as_bytes();
        ensure!(grant.members.contains(&local), "missing membership");
        let doc = grant.current()?;
        let mut bootstrap = BTreeSet::new();
        for key in grant.members.iter().filter(|k| **k != local) {
            bootstrap.insert(EndpointId::from_bytes(key)?);
        }
        let opts = JoinOptions {
            bootstrap,
            subscription_capacity: QUEUE,
        };
        let mut topic = timeout(
            Duration::from_secs(12),
            gossip.subscribe_with_opts(TopicId::from_bytes(grant.topic), opts),
        )
        .await??;
        if grant.members.len() > 1 {
            timeout(Duration::from_secs(12), topic.joined()).await??;
        }
        grant.current()?;
        doc.admit_editor(local)?;
        let (sender, mut input) = topic.split();
        let events = broadcast::channel(QUEUE).0;
        let out = events.clone();
        let active = Arc::clone(&grant);
        let mut changed = active.generation.clone();
        let mut stopped = doc.termination.subscribe();
        let pump = tokio::spawn(async move {
            let mut seen = BTreeMap::new();
            loop {
                tokio::select! {
                    biased;
                    _ = changed.changed() => break,
                    _ = stopped.changed() => break,
                    event = input.next() => match event {
                        Some(Ok(Event::Received(msg))) => {
                            if let Ok(notice) = active.receive(&msg.content, local, &mut seen) {
                                let _ = out.send(notice);
                            }
                        }
                        Some(Ok(Event::NeighborUp(_) | Event::NeighborDown(_))) => {}
                        _ => break,
                    }
                }
            }
        });
        Ok(Self {
            local,
            grant,
            signer: SigningKey::from_bytes(&endpoint.secret_key().to_bytes()),
            next: AtomicU64::new(1),
            sender,
            events,
            pump,
        })
    }

    /// Broadcast only canonical, authenticated cursor/remove frames.
    pub async fn send(&self, bytes: &[u8]) -> Result<()> {
        let doc = self.grant.current()?;
        let message = cursor(bytes).context("expected cursor")?;
        let frame = doc.canonical_cursor(self.local, message)?;
        let seq = self
            .next
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| anyhow!("presence sequence exhausted"))?;
        let packet = self.grant.seal(&self.signer, seq, &frame)?;
        let mut changed = self.grant.generation.clone();
        let mut stopped = doc.termination.subscribe();
        self.grant.current()?;
        ensure!(!self.pump.is_finished(), "presence listener closed");
        tokio::select! {
            biased;
            _ = changed.changed() => anyhow::bail!("presence epoch closed"),
            _ = stopped.changed() => anyhow::bail!("session closed"),
            sent = timeout(Duration::from_secs(1), self.sender.broadcast(packet.into())) => sent??,
        }
        self.grant.current()?;
        Ok(())
    }

    /// Live events only. Slow readers skip evicted frames.
    pub fn subscribe(&self) -> GossipReader {
        GossipReader {
            input: self.events.subscribe(),
            grant: self.grant.clone(),
            local: self.local,
        }
    }
}

/// Live feed for native presentation or the authorized local browser bridge.
pub struct GossipReader {
    input: broadcast::Receiver<Notice>,
    grant: Arc<GossipGrant>,
    local: Peer,
}

impl GossipReader {
    /// Check the full clearance set after every await, including buffered events.
    pub async fn recv(&mut self) -> Result<Vec<u8>> {
        let mut changed = self.grant.generation.clone();
        let mut stopped = self.grant.current()?.termination.subscribe();
        loop {
            self.grant.current()?;
            let event = tokio::select! {
                biased;
                _ = changed.changed() => anyhow::bail!("presence epoch closed"),
                _ = stopped.changed() => anyhow::bail!("session closed"),
                event = self.input.recv() => event,
            };
            match event {
                Ok(notice) => {
                    let doc = self.grant.current()?;
                    if let Some(frame) = notice.visible(&doc, self.local) {
                        return Ok(frame.to_vec());
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(e) => return Err(e.into()),
            }
        }
    }
}
