//! Ephemeral session cursors (#32508). Empty queues on join, no snapshots,
//! no historical lookup and no path to DocumentLog. Directory existence and
//! a roster pointer remain visible independently of this admission check.
//! A client-supplied name, ID or idle age never identifies another editor.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use anyhow::{Result, ensure};
use tokio::sync::{broadcast, watch};

use crate::collab::{CollabMessage, is_single_msgpack_value};

use super::GraphDocument;

mod gossip;
pub use gossip::{GossipGrant, GossipPeer, GossipReader};

type Peer = [u8; 32];
const QUEUE: usize = 32;
const MAX_MEMBERS: usize = 256;
const MAX_FRAME: usize = 512;

pub(super) struct Hub {
    pub(super) sockets: broadcast::Sender<Notice>,
    joined: Mutex<BTreeSet<Peer>>,
    generation: watch::Sender<u64>,
}

impl Hub {
    pub(super) fn new() -> Self {
        Self {
            sockets: broadcast::channel(QUEUE).0,
            joined: Mutex::new(BTreeSet::new()),
            generation: watch::channel(0).0,
        }
    }
}

impl GraphDocument {
    // Historical admission is separate from the replaceable active set.
    // Neither leaving nor changing the epoch forgets a past participant.
    pub(super) fn admit_editor(&self, viewer: Peer) -> Result<()> {
        let _state = self.lock()?;
        self.readable(&viewer)?;
        let mut joined = self
            .presence
            .joined
            .lock()
            .map_err(|_| anyhow::anyhow!("roster unavailable"))?;
        ensure!(
            joined.len() < MAX_MEMBERS || joined.contains(&viewer),
            "session roster full"
        );
        joined.insert(viewer);
        Ok(())
    }

    /// Host-only input to the signed close record. Never send this list to
    /// clients or use it for admission. Include independently known editors
    /// on recovery, then recheck historical authorization at close.
    pub fn closed_participants(&self) -> Result<Vec<Peer>> {
        ensure!(self.end_reason().is_some(), "session still live");
        let joined = self
            .presence
            .joined
            .lock()
            .map_err(|_| anyhow::anyhow!("roster unavailable"))?;
        Ok(joined.iter().copied().collect())
    }

    fn display_id(&self, peer: Peer) -> Result<u64> {
        let bytes = serde_json::to_vec(&("id/cursor/v1", &self.session, peer))?;
        let hash = p2panda_core::Hash::digest(bytes);
        let id = u64::from_be_bytes(hash.as_bytes()[..8].try_into()?) >> 11;
        Ok(id.max(1))
    }

    fn canonical_cursor(&self, peer: Peer, frame: CollabMessage) -> Result<Vec<u8>> {
        let client_id = self.display_id(peer)?;
        let message = match frame {
            CollabMessage::Cursor { head, anchor, .. } => CollabMessage::Cursor {
                client_id,
                head,
                anchor,
                name: None,
                idle_secs: None,
            },
            CollabMessage::CursorRemove { .. } => CollabMessage::CursorRemove { client_id },
            _ => anyhow::bail!("expected cursor"),
        };
        Ok(message.encode())
    }
}

pub(super) fn cursor(bytes: &[u8]) -> Option<CollabMessage> {
    if bytes.is_empty() || bytes.len() > MAX_FRAME {
        return None;
    }
    let msg = match CollabMessage::decode(bytes) {
        Some(msg) => msg,
        None if is_single_msgpack_value(bytes) => {
            let (4, client_id, head, anchor) =
                rmp_serde::from_slice::<(u8, u64, u32, u32)>(bytes).ok()?
            else {
                return None;
            };
            CollabMessage::Cursor {
                client_id,
                head,
                anchor,
                name: None,
                idle_secs: None,
            }
        }
        None => return None,
    };
    match msg {
        CollabMessage::Cursor { .. } | CollabMessage::CursorRemove { .. } => Some(msg),
        _ => None,
    }
}

#[derive(Clone)]
pub(super) struct Notice {
    author: Peer,
    frame: Arc<[u8]>,
    // Re-evaluate the original authenticated transport after every queue.
    current: Arc<dyn Fn() -> bool + Send + Sync>,
}

impl Notice {
    fn new(
        document: &GraphDocument,
        author: Peer,
        message: CollabMessage,
        current: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Result<Self> {
        document.readable(&author)?;
        let frame = document.canonical_cursor(author, message)?.into();
        ensure!(current(), "presence withdrawn");
        Ok(Self {
            author,
            frame,
            current: Arc::new(current),
        })
    }

    pub(super) fn visible(&self, document: &GraphDocument, viewer: Peer) -> Option<&[u8]> {
        if self.author != viewer
            && (self.current)()
            && document.readable(&self.author).is_ok()
            && document.readable(&viewer).is_ok()
        {
            Some(&self.frame)
        } else {
            None
        }
    }
}

pub(super) fn publish(
    document: &GraphDocument,
    author: Peer,
    message: CollabMessage,
    current: impl Fn() -> bool + Send + Sync + 'static,
) -> Result<()> {
    let notice = Notice::new(document, author, message, current)?;
    let _ = document.presence.sockets.send(notice);
    Ok(())
}
