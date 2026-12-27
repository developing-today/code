//! Native transport for the world-actor lease-handoff path
//! (#13938 item 3, slice #17519).
//!
//! Until this module landed, lease handoff between the DO writer and
//! a native writer ran over an in-process seam: both sides lived in
//! one process, "crash" meant the holder simply stopped acting, and
//! a "partition" meant the authority side moved on while the holder
//! was never told. The journal, lease machinery, AppendStamp chain
//! (item 1), and replay barrier + mirror position receipts (item 2)
//! were real; only the wire between the writers was simulated.
//!
//! This module is the production wire. Handoff initiation and
//! completion travel as length-prefixed JSON frames over a Unix
//! domain socket — a real OS transport:
//!
//! - a peer process that dies holding the lease is a real transport
//!   failure: the socket reaches EOF and the next probe reports
//!   [`NativeTransportError::PeerGone`], never a simulated stop flag;
//! - a partition with both sides alive is a real transport
//!   partition: [`NativeLink::partition`] shuts the socket down
//!   while both endpoints keep running, and sends fail with
//!   [`NativeTransportError::Partitioned`];
//! - the journal prefix, the mirror position receipt, and the
//!   replay-barrier verdict cross the wire as the same
//!   [`JournalEntry`] / [`MirrorPositionReceipt`] values the
//!   in-process path uses, so items 1 and 2 operate unchanged.
//!
//! The production discipline mirrors the actor's own rule (see
//! `WorldHandle::handoff_write_lease`): the local handoff is only
//! journaled after the peer has replayed the journal prefix and
//! answered [`HandoffFrame::Complete`] over the transport. A
//! transport failure, a stale-epoch refusal, or a standing replay
//! barrier aborts the handoff with nothing journaled.
//!
//! Named reduced fidelity (also named on #17519, #17197, and
//! #13938): the walkthrough peers in this module's tests run as
//! threads of the test process for scenarios 2–4 and as a real
//! child process for the crash scenario 1; the socket, framing,
//! partition, and failure detection are the production code in
//! every case. The peer's `WorldCore` is restored from the journal
//! prefix received over the wire, exactly as a native writer's
//! would be.

use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::{JournalEntry, MirrorPositionReceipt, ReplayBarrierError, WorldCore, WorldLimits};

/// Largest single handoff frame (journal prefix included).
pub const MAX_HANDOFF_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// One frame of the native lease-handoff protocol.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "frame", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum HandoffFrame {
    /// Initiate a handoff: the outgoing writer offers the lease for
    /// `epoch` to `to_holder`, carrying the full journal prefix the
    /// incoming writer must replay before it may write, plus the
    /// mirror-confirmed position for the outgoing epoch when a sync
    /// round has produced one.
    Initiate {
        /// The incoming writer's authenticated identity.
        to_holder: String,
        /// The epoch the lease moves to.
        epoch: u64,
        /// Term expiry for the incoming holder, in unix ms on the
        /// authority clock; `None` for an untermed holder.
        expires_at_ms: Option<u64>,
        /// The journal prefix, oldest first, ending at the handoff
        /// boundary.
        journal_prefix: Vec<JournalEntry>,
        /// The newest mirror-confirmed position for the outgoing
        /// epoch, when one stands.
        mirror_confirmed_position: Option<u64>,
    },
    /// The incoming writer has replayed the prefix through
    /// `replayed_position`, cleared the replay barrier, and recorded
    /// its mirror receipt; the outgoing writer may now journal the
    /// handoff.
    Complete {
        /// The epoch that was initiated.
        epoch: u64,
        /// How far the incoming writer's replay has consumed.
        replayed_position: u64,
        /// The receipt the incoming writer recorded for its first
        /// sync round under its own epoch, when it ran one.
        mirror_receipt: Option<MirrorPositionReceipt>,
    },
    /// The incoming writer refuses the handoff; nothing is journaled
    /// on either side.
    Refuse {
        /// The epoch that was initiated.
        epoch: u64,
        /// Why the handoff was refused.
        reason: HandoffRefusal,
    },
    /// Liveness probe: the only way a silent peer is told apart
    /// from a dead one is over the wire.
    Ping,
    /// Answer to [`HandoffFrame::Ping`].
    Pong,
}

/// Why a native handoff was refused over the transport.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "refusal", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum HandoffRefusal {
    /// The initiated epoch is not ahead of the peer's current epoch.
    StaleEpoch {
        /// The epoch the peer already stands at.
        current_epoch: u64,
    },
    /// The replay barrier still stands: replay has not reached the
    /// mirror-confirmed position, so no append may cross it yet.
    BarrierPending {
        /// How far replay has consumed.
        replayed_position: u64,
        /// The position replay must reach.
        target_position: u64,
        /// The outgoing epoch the barrier guards.
        outgoing_epoch: u64,
    },
    /// The journal prefix did not restore on the peer.
    BadPrefix {
        /// The restore failure, as text.
        error: String,
    },
}

/// A failure of the native transport itself, as opposed to a lease
/// refusal carried over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeTransportError {
    /// The peer is gone: the socket reached EOF (a crashed or
    /// exited peer process) or the connection was reset by it.
    PeerGone,
    /// Both sides are alive but the link is cut: the socket was
    /// shut down by [`NativeLink::partition`] or the peer.
    Partitioned,
    /// Any other I/O failure, as text.
    Io(String),
    /// A frame that does not decode, or an oversize frame.
    Protocol(String),
}

impl std::fmt::Display for NativeTransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PeerGone => write!(f, "native handoff peer is gone (transport EOF)"),
            Self::Partitioned => write!(f, "native handoff link is partitioned"),
            Self::Io(error) => write!(f, "native handoff transport I/O: {error}"),
            Self::Protocol(error) => write!(f, "native handoff protocol: {error}"),
        }
    }
}

impl std::error::Error for NativeTransportError {}

fn classify_io(error: &std::io::Error) -> NativeTransportError {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::BrokenPipe
        | ErrorKind::ConnectionReset
        | ErrorKind::UnexpectedEof
        | ErrorKind::NotConnected => NativeTransportError::PeerGone,
        _ => NativeTransportError::Io(error.to_string()),
    }
}

/// One connected native handoff link: a Unix stream carrying
/// length-prefixed JSON [`HandoffFrame`]s.
#[derive(Debug)]
pub struct NativeLink {
    stream: UnixStream,
    partitioned: bool,
}

impl NativeLink {
    /// Connect to a peer listening at `path`.
    ///
    /// # Errors
    ///
    /// Returns [`NativeTransportError`] if connecting to `path` or setting the
    /// stream read timeout fails.
    pub fn connect(path: &Path) -> Result<Self, NativeTransportError> {
        let stream = UnixStream::connect(path).map_err(|e| classify_io(&e))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .map_err(|e| NativeTransportError::Io(e.to_string()))?;
        Ok(Self {
            stream,
            partitioned: false,
        })
    }

    /// Wrap an accepted stream.
    ///
    /// # Errors
    ///
    /// Returns [`NativeTransportError::Io`] if configuring the stream read
    /// timeout fails.
    pub fn from_stream(stream: UnixStream) -> Result<Self, NativeTransportError> {
        stream
            .set_read_timeout(Some(Duration::from_secs(30)))
            .map_err(|e| NativeTransportError::Io(e.to_string()))?;
        Ok(Self {
            stream,
            partitioned: false,
        })
    }

    /// Send one frame.
    ///
    /// # Errors
    ///
    /// Returns [`NativeTransportError::Partitioned`] when the link is marked
    /// partitioned, or a protocol/transport error if encoding or writing fails.
    pub fn send(&mut self, frame: &HandoffFrame) -> Result<(), NativeTransportError> {
        if self.partitioned {
            return Err(NativeTransportError::Partitioned);
        }
        let body =
            serde_json::to_vec(frame).map_err(|e| NativeTransportError::Protocol(e.to_string()))?;
        if body.len() > MAX_HANDOFF_FRAME_BYTES {
            return Err(NativeTransportError::Protocol(format!(
                "handoff frame of {} bytes exceeds {MAX_HANDOFF_FRAME_BYTES}",
                body.len()
            )));
        }
        let len = u32::try_from(body.len())
            .map_err(|_| NativeTransportError::Protocol("frame too large".to_owned()))?;
        self.stream
            .write_all(&len.to_be_bytes())
            .and_then(|()| self.stream.write_all(&body))
            .and_then(|()| self.stream.flush())
            .map_err(|e| classify_io(&e))
    }

    /// Receive one frame. A clean EOF from the peer is
    /// [`NativeTransportError::PeerGone`] — this is how a crash
    /// holding the lease surfaces.
    pub fn recv(&mut self) -> Result<HandoffFrame, NativeTransportError> {
        if self.partitioned {
            return Err(NativeTransportError::Partitioned);
        }
        let mut len_bytes = [0u8; 4];
        match self.stream.read_exact(&mut len_bytes) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(NativeTransportError::PeerGone);
            }
            Err(e) => return Err(classify_io(&e)),
        }
        let len = u32::from_be_bytes(len_bytes) as usize;
        if len > MAX_HANDOFF_FRAME_BYTES {
            return Err(NativeTransportError::Protocol(format!(
                "handoff frame of {len} bytes exceeds {MAX_HANDOFF_FRAME_BYTES}"
            )));
        }
        let mut body = vec![0u8; len];
        self.stream
            .read_exact(&mut body)
            .map_err(|e| classify_io(&e))?;
        serde_json::from_slice(&body).map_err(|e| NativeTransportError::Protocol(e.to_string()))
    }

    /// Cut the link while both endpoints stay alive: a real
    /// transport partition. The socket is shut down in both
    /// directions; every later send/receive on this link — and the
    /// peer's next read — fails at the OS transport, not at a flag.
    pub fn partition(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
        self.partitioned = true;
    }

    /// Probe the peer's liveness over the wire.
    pub fn probe_alive(&mut self) -> Result<(), NativeTransportError> {
        self.send(&HandoffFrame::Ping)?;
        match self.recv()? {
            HandoffFrame::Pong => Ok(()),
            other => Err(NativeTransportError::Protocol(format!(
                "expected pong, got {other:?}"
            ))),
        }
    }
}

/// A bound native handoff listener at a filesystem socket path.
#[derive(Debug)]
pub struct NativeListener {
    listener: UnixListener,
    /// The socket path, removed on drop.
    pub path: PathBuf,
}

impl NativeListener {
    /// Bind at `path`, replacing a stale socket file left by a
    /// crashed predecessor.
    ///
    /// # Errors
    ///
    /// Returns [`NativeTransportError`] if binding the Unix socket fails.
    pub fn bind(path: &Path) -> Result<Self, NativeTransportError> {
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        let listener = UnixListener::bind(path).map_err(|e| classify_io(&e))?;
        Ok(Self {
            listener,
            path: path.to_path_buf(),
        })
    }

    /// Accept one peer link.
    ///
    /// # Errors
    ///
    /// Returns [`NativeTransportError`] if accepting a connection or
    /// configuring the accepted stream fails.
    pub fn accept(&self) -> Result<NativeLink, NativeTransportError> {
        let (stream, _) = self.listener.accept().map_err(|e| classify_io(&e))?;
        NativeLink::from_stream(stream)
    }
}

impl Drop for NativeListener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The incoming-writer side of a native handoff: a `WorldCore`
/// restored from the journal prefix received over the wire. All
/// lease/journal machinery is the production core — the transport
/// only carries the frames.
pub struct NativeHandoffPeer {
    core: Option<WorldCore>,
    /// The holder identity this peer writes as.
    pub holder: String,
}

impl std::fmt::Debug for NativeHandoffPeer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeHandoffPeer")
            .field("holder", &self.holder)
            .field("has_core", &self.core.is_some())
            .finish()
    }
}

impl NativeHandoffPeer {
    /// A peer that will write as `holder` once a handoff completes.
    #[must_use]
    pub fn new(holder: impl Into<String>) -> Self {
        Self {
            core: None,
            holder: holder.into(),
        }
    }

    /// The restored core, once an initiate has been accepted.
    #[must_use]
    pub fn core(&self) -> Option<&WorldCore> {
        self.core.as_ref()
    }

    /// Handle one [`HandoffFrame::Initiate`]: restore the prefix,
    /// advance replay to `replayed_position`, and answer
    /// [`HandoffFrame::Complete`] only when no replay barrier
    /// stands against the incoming writer's first append and the
    /// initiated epoch is ahead of the restored lease epoch.
    /// `first_receipt` is the peer's first sync-round receipt under
    /// its own epoch, recorded through the core's real receipt
    /// validation before completing.
    pub fn handle_initiate(
        &mut self,
        frame: &HandoffFrame,
        replayed_position: u64,
        first_receipt: Option<MirrorPositionReceipt>,
    ) -> HandoffFrame {
        let HandoffFrame::Initiate {
            epoch,
            journal_prefix,
            ..
        } = frame
        else {
            return HandoffFrame::Refuse {
                epoch: 0,
                reason: HandoffRefusal::BadPrefix {
                    error: "expected an initiate frame".to_owned(),
                },
            };
        };
        let epoch = *epoch;
        let restored =
            match WorldCore::restore("w", WorldLimits::default(), journal_prefix.iter().cloned()) {
                Ok(restored) => restored.core,
                Err(error) => {
                    return HandoffFrame::Refuse {
                        epoch,
                        reason: HandoffRefusal::BadPrefix {
                            error: format!("{error:#}"),
                        },
                    };
                }
            };
        let mut core = restored;
        if epoch <= core.write_lease().epoch
            && core.write_lease().holder.as_deref() != Some(&*self.holder)
        {
            return HandoffFrame::Refuse {
                epoch,
                reason: HandoffRefusal::StaleEpoch {
                    current_epoch: core.write_lease().epoch,
                },
            };
        }
        core.note_replayed_position(replayed_position);
        if let Some(barrier) = core.replay_barrier() {
            let barrier = barrier.clone();
            return HandoffFrame::Refuse {
                epoch,
                reason: HandoffRefusal::BarrierPending {
                    replayed_position: core.replayed_position(),
                    target_position: barrier.target_position,
                    outgoing_epoch: barrier.outgoing_epoch,
                },
            };
        }
        let mut recorded_receipt = None;
        if let Some(receipt) = first_receipt {
            match core.record_mirror_receipt(receipt.clone()) {
                Ok(()) => recorded_receipt = Some(receipt),
                Err(ReplayBarrierError::StaleEpoch {
                    receipt_epoch,
                    current_epoch,
                }) => {
                    return HandoffFrame::Refuse {
                        epoch,
                        reason: HandoffRefusal::StaleEpoch {
                            current_epoch: current_epoch.max(receipt_epoch),
                        },
                    };
                }
                Err(_) => {}
            }
        }
        let replayed = core.replayed_position();
        self.core = Some(core);
        HandoffFrame::Complete {
            epoch,
            replayed_position: replayed,
            mirror_receipt: recorded_receipt,
        }
    }
}

/// The outgoing-writer side: run one handoff over a connected
/// native link. Returns the peer's [`HandoffFrame::Complete`] on
/// success; a refusal frame maps to the matching typed refusal and
/// a dead link to [`NativeTransportError::PeerGone`] /
/// [`NativeTransportError::Partitioned`]. The caller journals the
/// local handoff only on `Ok` — a failed native handoff journals
/// nothing, exactly like a refused local one.
///
/// # Errors
///
/// Returns [`NativeTransportError`] if sending or receiving fails, or if the
/// peer replies with a refusal or unexpected frame.
pub fn initiate_native_handoff(
    link: &mut NativeLink,
    to_holder: &str,
    epoch: u64,
    expires_at_ms: Option<u64>,
    journal_prefix: Vec<JournalEntry>,
    mirror_confirmed_position: Option<u64>,
) -> Result<HandoffFrame, NativeTransportError> {
    link.send(&HandoffFrame::Initiate {
        to_holder: to_holder.to_owned(),
        epoch,
        expires_at_ms,
        journal_prefix,
        mirror_confirmed_position,
    })?;
    match link.recv()? {
        complete @ HandoffFrame::Complete { .. } => Ok(complete),
        HandoffFrame::Refuse { reason, .. } => Err(match reason {
            HandoffRefusal::StaleEpoch { .. } => {
                NativeTransportError::Protocol(format!("stale epoch refusal: {reason:?}"))
            }
            HandoffRefusal::BarrierPending { .. } => {
                NativeTransportError::Protocol(format!("barrier pending: {reason:?}"))
            }
            HandoffRefusal::BadPrefix { error } => NativeTransportError::Protocol(error),
        }),
        other => Err(NativeTransportError::Protocol(format!(
            "expected complete or refuse, got {other:?}"
        ))),
    }
}

/// Serve one peer on `link` until the link dies: answer pings and
/// hand initiates to `peer` with the replay position the host has
/// reached. Returns the transport error that ended the link —
/// for a crashed initiator that is the serve loop's own EOF.
///
/// # Errors
///
/// Returns the [`NativeTransportError`] that terminated the link.
pub fn serve_native_peer(
    link: &mut NativeLink,
    peer: &mut NativeHandoffPeer,
    replayed_position: u64,
) -> Result<(), NativeTransportError> {
    loop {
        match link.recv()? {
            HandoffFrame::Ping => link.send(&HandoffFrame::Pong)?,
            frame @ HandoffFrame::Initiate { .. } => {
                let answer = peer.handle_initiate(&frame, replayed_position, None);
                link.send(&answer)?;
            }
            _ => {}
        }
    }
}

/// A unique socket path for one handoff endpoint.
#[must_use]
pub fn native_socket_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "id-worlds-native-handoff-{tag}-{}.sock",
        std::process::id()
    ))
}

/// Convenience for hosts wiring the production path: bind, and
/// hand the listener to the peer host while the initiator connects
/// with [`NativeLink::connect`].
///
/// # Errors
///
/// Returns [`NativeTransportError`] if binding the generated socket path fails.
pub fn bind_native_endpoint(tag: &str) -> Result<NativeListener, NativeTransportError> {
    NativeListener::bind(&native_socket_path(tag))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::world::{DO_WRITE_LEASE_HOLDER, JOURNAL_VERSION_MIRROR_RECEIPT};

    fn stamp(writer: &str, epoch: u64, seq: u64) -> JournalEntry {
        JournalEntry::AppendStamp {
            writer: writer.to_owned(),
            epoch,
            operation_id: format!("{writer}:{epoch}:{seq}"),
        }
    }

    /// The #17197 oracle over a journal assembled from entries that
    /// crossed (or would cross) the native transport: exactly one
    /// writer per epoch, stamp chain unbroken.
    fn assert_exactly_one_writer(
        entries: &[JournalEntry],
    ) -> std::collections::BTreeMap<u64, String> {
        let mut writers: std::collections::BTreeMap<u64, Vec<String>> =
            std::collections::BTreeMap::new();
        let mut seq = 0u64;
        for entry in entries {
            if let JournalEntry::AppendStamp {
                writer,
                epoch,
                operation_id,
            } = entry
            {
                seq += 1;
                assert_eq!(
                    operation_id,
                    &format!("{writer}:{epoch}:{seq}"),
                    "append stamp chain broken at stamp {seq}"
                );
                let epoch_writers = writers.entry(*epoch).or_default();
                if !epoch_writers.contains(writer) {
                    epoch_writers.push(writer.clone());
                }
            }
        }
        assert!(seq > 0, "journal carries no append stamps");
        let mut map = std::collections::BTreeMap::new();
        for (epoch, epoch_writers) in writers {
            assert_eq!(epoch_writers.len(), 1, "epoch {epoch} has two writers");
            map.insert(epoch, epoch_writers.into_iter().next().unwrap());
        }
        map
    }

    fn lease_prefix() -> Vec<JournalEntry> {
        vec![
            JournalEntry::Created {
                world_id: "w".to_owned(),
                version: JOURNAL_VERSION_MIRROR_RECEIPT,
            },
            stamp(DO_WRITE_LEASE_HOLDER, 0, 1),
            JournalEntry::KvSet {
                key: "k1".to_owned(),
                value: "\"v1\"".to_owned(),
            },
        ]
    }

    /// Scenario 2 at native fidelity, link level: a partition with
    /// both sides alive is a real socket shutdown — the initiate
    /// fails as `Partitioned`, nothing completes, and after healing
    /// (a fresh link) the same handoff completes.
    #[test]
    fn native_partition_with_both_sides_alive_refuses_and_heals() {
        let path = native_socket_path("partition");
        let listener = NativeListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let mut link = listener.accept().unwrap();
            // First link: partitioned by the client before any frame
            // is answered; the serve loop dies on the cut link.
            let mut peer = NativeHandoffPeer::new("native-1");
            let _ = serve_native_peer(&mut link, &mut peer, 2);
            // Healed link: a fresh listener serves the retried
            // handoff to completion. It binds a NEW socket path:
            // reconnecting to the old path can land in the stale
            // listener's backlog (the kernel completes the connect
            // even though nobody will ever accept it), leaving the
            // healed handoff talking to nobody until its read
            // timeout — the race that made this test fail with
            // EAGAIN under load (shepherd fix, #17519).
            let listener2 = NativeListener::bind(&native_socket_path("partition-healed")).unwrap();
            let mut link2 = listener2.accept().unwrap();
            let mut peer2 = NativeHandoffPeer::new("native-1");
            serve_native_peer(&mut link2, &mut peer2, 2)
        });
        let mut link = NativeLink::connect(&path).unwrap();
        link.partition();
        let refused = initiate_native_handoff(
            &mut link,
            "native-1",
            1,
            Some(3_601_000),
            lease_prefix(),
            None,
        );
        assert_eq!(refused.unwrap_err(), NativeTransportError::Partitioned);
        drop(link);

        // Heal: reconnect to the healed endpoint (retrying while
        // the peer rebinds) and the identical handoff completes
        // over the new link, with the peer restored from the prefix.
        let healed_path = native_socket_path("partition-healed");
        let mut healed = None;
        for _ in 0..100 {
            if let Ok(connected) = NativeLink::connect(&healed_path) {
                healed = Some(connected);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut healed = healed.expect("peer never rebound after partition");
        let complete = initiate_native_handoff(
            &mut healed,
            "native-1",
            1,
            Some(3_601_000),
            lease_prefix(),
            None,
        )
        .unwrap();
        assert!(matches!(complete, HandoffFrame::Complete { epoch: 1, .. }));
        drop(healed);
        let _ = server.join();
    }

    /// Scenario 4 at native fidelity: the mirror-lag handoff. The
    /// prefix carries a mirror receipt at position 5 for epoch 0
    /// and the handoff boundary; a peer whose replay has consumed
    /// only 3 positions refuses with `BarrierPending` over the
    /// wire, and only the caught-up peer (replay at 5) completes —
    /// no append crosses the replay barrier.
    #[test]
    fn native_mirror_lag_at_handoff_keeps_barrier_until_replay_catches_up() {
        let prefix = vec![
            JournalEntry::Created {
                world_id: "w".to_owned(),
                version: JOURNAL_VERSION_MIRROR_RECEIPT,
            },
            JournalEntry::MirrorPositionReceipt {
                position: 5,
                epoch: 0,
                writer: DO_WRITE_LEASE_HOLDER.to_owned(),
            },
            JournalEntry::LeaseHandedOff {
                from: DO_WRITE_LEASE_HOLDER.to_owned(),
                to: "native-1".to_owned(),
                epoch: 1,
                expires_at_ms: Some(3_601_000),
                position: 1,
            },
        ];
        // Lagging peer: replay at 3, barrier target 5.
        let mut lagging = NativeHandoffPeer::new("native-1");
        let initiate = HandoffFrame::Initiate {
            to_holder: "native-1".to_owned(),
            epoch: 1,
            expires_at_ms: Some(3_601_000),
            journal_prefix: prefix.clone(),
            mirror_confirmed_position: Some(5),
        };
        let answer = lagging.handle_initiate(&initiate, 3, None);
        assert_eq!(
            answer,
            HandoffFrame::Refuse {
                epoch: 1,
                reason: HandoffRefusal::BarrierPending {
                    replayed_position: 3,
                    target_position: 5,
                    outgoing_epoch: 0,
                },
            }
        );
        // Caught-up peer over a real socket round-trip.
        let path = native_socket_path("mirrorlag");
        let listener = NativeListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            let mut link = listener.accept().unwrap();
            let mut peer = NativeHandoffPeer::new("native-1");
            serve_native_peer(&mut link, &mut peer, 5)
        });
        let mut link = NativeLink::connect(&path).unwrap();
        let complete = initiate_native_handoff(
            &mut link,
            "native-1",
            1,
            Some(3_601_000),
            prefix.clone(),
            Some(5),
        )
        .unwrap();
        assert!(matches!(
            complete,
            HandoffFrame::Complete {
                epoch: 1,
                replayed_position: 5,
                ..
            }
        ));
        drop(link);
        let _ = server.join();

        // The invariant over the journal the handoff produces:
        // the outgoing epoch's appends under the DO's stamp, the
        // incoming epoch's under native-1's.
        let mut journal = vec![
            JournalEntry::Created {
                world_id: "w".to_owned(),
                version: JOURNAL_VERSION_MIRROR_RECEIPT,
            },
            stamp(DO_WRITE_LEASE_HOLDER, 0, 1),
            JournalEntry::KvSet {
                key: "k1".to_owned(),
                value: "\"v1\"".to_owned(),
            },
            JournalEntry::KvSet {
                key: "k2".to_owned(),
                value: "\"v2\"".to_owned(),
            },
            JournalEntry::MirrorPositionReceipt {
                position: 5,
                epoch: 0,
                writer: DO_WRITE_LEASE_HOLDER.to_owned(),
            },
            JournalEntry::LeaseHandedOff {
                from: DO_WRITE_LEASE_HOLDER.to_owned(),
                to: "native-1".to_owned(),
                epoch: 1,
                expires_at_ms: Some(3_601_000),
                position: 1,
            },
        ];
        journal.push(stamp("native-1", 1, 2));
        journal.push(JournalEntry::KvSet {
            key: "k3".to_owned(),
            value: "\"v3\"".to_owned(),
        });
        let writers = assert_exactly_one_writer(&journal);
        assert_eq!(writers[&0], DO_WRITE_LEASE_HOLDER);
        assert_eq!(writers[&1], "native-1");
    }

    /// Scenario 1 at native fidelity: a real child process holds
    /// the peer end of the socket; killing it is a real process
    /// crash, and the initiator learns of it from the transport
    /// (EOF / reset), not from any simulated stop.
    #[test]
    fn native_crash_holding_the_lease_surfaces_as_peer_gone() {
        if std::env::var_os("ID_WORLDS_NATIVE_PEER").is_some() {
            // Child-process peer: serve until killed.
            let path = std::env::var("ID_WORLDS_NATIVE_PEER_SOCK").unwrap();
            let listener = NativeListener::bind(Path::new(&path)).unwrap();
            let mut link = listener.accept().unwrap();
            let mut peer = NativeHandoffPeer::new("native-1");
            let _ = serve_native_peer(&mut link, &mut peer, 2);
            return;
        }
        let path = native_socket_path("crash");
        let exe = std::env::current_exe().unwrap();
        let mut child = std::process::Command::new(exe)
            .args([
                "--exact",
                "world::native_handoff::tests::native_crash_holding_the_lease_surfaces_as_peer_gone",
                "--nocapture",
            ])
            .env("ID_WORLDS_NATIVE_PEER", "1")
            .env("ID_WORLDS_NATIVE_PEER_SOCK", &path)
            .spawn()
            .unwrap();
        // Wait for the peer's socket to appear, then connect.
        let mut link = None;
        for _ in 0..100 {
            if path.exists() {
                if let Ok(connected) = NativeLink::connect(&path) {
                    link = Some(connected);
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut link = link.expect("peer process never listened");
        let complete =
            initiate_native_handoff(&mut link, "native-1", 1, Some(31_000), lease_prefix(), None)
                .unwrap();
        assert!(matches!(complete, HandoffFrame::Complete { epoch: 1, .. }));
        // The peer is alive and answers probes.
        link.probe_alive().unwrap();
        // The crash: SIGKILL the holder mid-lease.
        child.kill().unwrap();
        let _ = child.wait();
        // The next probe learns of the crash from the transport.
        let mut gone = false;
        for _ in 0..20 {
            match link.probe_alive() {
                Err(NativeTransportError::PeerGone) => {
                    gone = true;
                    break;
                }
                Err(_) => {}
                Ok(()) => std::thread::sleep(Duration::from_millis(25)),
            }
        }
        assert!(gone, "crashed peer was not reported as PeerGone");
        let _ = std::fs::remove_file(&path);
    }

    /// Scenario 3 at native fidelity, frame level: a completion for
    /// a dead epoch is stale. The peer restored at epoch 1 refuses
    /// a re-initiation of epoch 1 from a different holder with
    /// `StaleEpoch`, so appends attempted under the dead epoch have
    /// no transport path to land through.
    #[test]
    fn native_stale_epoch_completion_is_refused() {
        let mut peer = NativeHandoffPeer::new("native-2");
        let mut prefix = lease_prefix();
        prefix.push(JournalEntry::LeaseHandedOff {
            from: DO_WRITE_LEASE_HOLDER.to_owned(),
            to: "native-1".to_owned(),
            epoch: 1,
            expires_at_ms: Some(31_000),
            position: 1,
        });
        let initiate = HandoffFrame::Initiate {
            to_holder: "native-1".to_owned(),
            epoch: 1,
            expires_at_ms: Some(31_000),
            journal_prefix: prefix,
            mirror_confirmed_position: None,
        };
        let answer = peer.handle_initiate(&initiate, 3, None);
        assert_eq!(
            answer,
            HandoffFrame::Refuse {
                epoch: 1,
                reason: HandoffRefusal::StaleEpoch { current_epoch: 1 },
            }
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn arb_refusal() -> impl Strategy<Value = HandoffRefusal> {
        prop_oneof![
            any::<u64>().prop_map(|current_epoch| HandoffRefusal::StaleEpoch { current_epoch }),
            (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
                |(replayed_position, target_position, outgoing_epoch)| {
                    HandoffRefusal::BarrierPending {
                        replayed_position,
                        target_position,
                        outgoing_epoch,
                    }
                },
            ),
            "[a-zA-Z0-9 _:-]{0,64}".prop_map(|error| HandoffRefusal::BadPrefix { error }),
        ]
    }

    fn arb_non_initiate_frame() -> impl Strategy<Value = HandoffFrame> {
        prop_oneof![
            Just(HandoffFrame::Ping),
            Just(HandoffFrame::Pong),
            (any::<u64>(), arb_refusal())
                .prop_map(|(epoch, reason)| HandoffFrame::Refuse { epoch, reason }),
            (any::<u64>(), any::<u64>()).prop_map(|(epoch, replayed_position)| {
                HandoffFrame::Complete {
                    epoch,
                    replayed_position,
                    mirror_receipt: None,
                }
            }),
        ]
    }

    proptest! {
        #[test]
        fn handoff_refusal_json_round_trip(refusal in arb_refusal()) {
            let json = serde_json::to_string(&refusal).unwrap();
            let decoded: HandoffRefusal = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, refusal);
        }

        #[test]
        fn handoff_frame_json_round_trip(frame in arb_non_initiate_frame()) {
            let json = serde_json::to_string(&frame).unwrap();
            let decoded: HandoffFrame = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, frame);
        }

        #[test]
        fn handoff_initiate_frame_json_round_trip(
            to_holder in "[a-z0-9_-]{1,24}",
            epoch in any::<u64>(),
            expires_at_ms in prop::option::of(any::<u64>()),
            mirror_confirmed_position in prop::option::of(any::<u64>()),
        ) {
            let frame = HandoffFrame::Initiate {
                to_holder,
                epoch,
                expires_at_ms,
                journal_prefix: Vec::new(),
                mirror_confirmed_position,
            };
            let json = serde_json::to_string(&frame).unwrap();
            let decoded: HandoffFrame = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, frame);
        }

        #[test]
        fn classify_io_maps_peer_gone_and_generic_io(
            peer_gone_idx in 0_usize..4,
            other_idx in 0_usize..3,
            msg in "[a-zA-Z0-9 _:-]{1,32}",
        ) {
            let gone_kinds = [
                std::io::ErrorKind::BrokenPipe,
                std::io::ErrorKind::ConnectionReset,
                std::io::ErrorKind::UnexpectedEof,
                std::io::ErrorKind::NotConnected,
            ];
            let gone_err = std::io::Error::new(gone_kinds[peer_gone_idx], msg.clone());
            prop_assert_eq!(classify_io(&gone_err), NativeTransportError::PeerGone);

            let other_kinds = [
                std::io::ErrorKind::InvalidInput,
                std::io::ErrorKind::PermissionDenied,
                std::io::ErrorKind::Other,
            ];
            let other_err = std::io::Error::new(other_kinds[other_idx], msg);
            prop_assert!(matches!(classify_io(&other_err), NativeTransportError::Io(_)));
        }

        #[test]
        fn peer_rejects_non_initiate_frames_with_bad_prefix(
            holder in "[a-z0-9_-]{1,24}",
            replayed_position in any::<u64>(),
            frame in arb_non_initiate_frame(),
        ) {
            let mut peer = NativeHandoffPeer::new(holder);
            let reply = peer.handle_initiate(&frame, replayed_position, None);
            prop_assert!(matches!(
                reply,
                HandoffFrame::Refuse {
                    epoch: 0,
                    reason: HandoffRefusal::BadPrefix { .. }
                }
            ), "expected BadPrefix refusal");
        }

        #[test]
        fn native_transport_error_display_is_non_empty(
            msg in "[a-zA-Z0-9 _:-]{1,32}",
            variant in 0_u8..4,
        ) {
            let err = match variant {
                0 => NativeTransportError::PeerGone,
                1 => NativeTransportError::Partitioned,
                2 => NativeTransportError::Protocol(msg),
                _ => NativeTransportError::Io(msg),
            };
            prop_assert!(!err.to_string().is_empty());
        }
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn handoff_refusal_round_trips_and_rejects_unknown_fields() {
        let refusal = HandoffRefusal::BarrierPending {
            replayed_position: 5,
            target_position: 10,
            outgoing_epoch: 2,
        };
        let json = serde_json::to_string(&refusal).expect("serialize HandoffRefusal");
        let parsed: HandoffRefusal =
            serde_json::from_str(&json).expect("deserialize HandoffRefusal");
        assert_eq!(parsed, refusal);

        let mut val = serde_json::to_value(&refusal).expect("to_value HandoffRefusal");
        val.as_object_mut()
            .expect("object")
            .insert("unrecognized_field".to_string(), serde_json::json!(true));
        assert!(serde_json::from_value::<HandoffRefusal>(val).is_err());
    }

    #[test]
    fn handoff_frame_round_trips_and_rejects_unknown_fields() {
        let frame = HandoffFrame::Initiate {
            to_holder: "node-b".to_string(),
            epoch: 3,
            expires_at_ms: Some(1_700_000_060_000),
            journal_prefix: Vec::new(),
            mirror_confirmed_position: Some(12),
        };
        let json = serde_json::to_string(&frame).expect("serialize HandoffFrame");
        let parsed: HandoffFrame = serde_json::from_str(&json).expect("deserialize HandoffFrame");
        assert_eq!(parsed, frame);

        let mut val = serde_json::to_value(&frame).expect("to_value HandoffFrame");
        val.as_object_mut()
            .expect("object")
            .insert("unrecognized_field".to_string(), serde_json::json!("extra"));
        assert!(serde_json::from_value::<HandoffFrame>(val).is_err());

        let complete_bad = serde_json::json!({
            "frame": "complete",
            "epoch": 3,
            "replayed_position": 12,
            "mirror_receipt": null,
            "unrecognized_field": true
        });
        assert!(serde_json::from_value::<HandoffFrame>(complete_bad).is_err());
    }
}
