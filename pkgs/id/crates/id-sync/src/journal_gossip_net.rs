//! Streams the journal gossip exchange between two peers, over Iroh
//! (`/id-journal-gossip/1`) or any ordered byte stream (slice of
//! `IDEA-0686`, #27653).
//!
//! [`crate::journal_gossip_exchange`] decides what each message says.
//! This module carries those messages in turns. A turn is any number of
//! length-prefixed frames, one message each, closed by an empty frame
//! (no message encodes to zero bytes). Each side answers the turn it
//! reads with a turn of its own, and a side that has nothing to say
//! sends an empty turn and stops. The opener starts with its summaries.
//!
//! [`GossipState`] is what a peer holds between exchanges: its log, the
//! journals it follows and the policy check. With verifiers, the check
//! is [`JournalGossipVerifier`] per journal, and records it promotes
//! after a rotation lands are published to the log at the end of each
//! turn.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use id_core::frames::{read_frame_from, write_frame_to};
use id_core::graph::journal::JournalId;
use id_core::graph::journal_gossip::{GossipLog, GossipRecord};
use id_core::graph::journal_gossip_verify::JournalGossipVerifier;
use iroh::endpoint::Connection;
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::journal_gossip_exchange::{ExchangeError, GossipMessage, GossipPeer};

/// ALPN for journal maintenance gossip. Fields may be added within
/// version 1; removing or changing one needs `/id-journal-gossip/2`.
pub const JOURNAL_GOSSIP_ALPN: &[u8] = b"/id-journal-gossip/1";

/// The most turns one exchange may take, both sides counted.
pub const MAX_TURNS: usize = 8;

/// The most messages one turn may carry.
pub const MAX_MESSAGES_PER_TURN: usize = 4_096;

const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a side waits for the other to finish once its own part is
/// done, so a closing connection never drops the last turn.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

type AcceptFn = Box<dyn FnMut(&GossipRecord) -> bool + Send>;

enum Policy {
    Custom(AcceptFn),
    Verified(BTreeMap<[u8; 32], JournalGossipVerifier>),
}

impl std::fmt::Debug for Policy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Custom(_) => f.write_str("Custom"),
            Self::Verified(map) => f.debug_tuple("Verified").field(&map.len()).finish(),
        }
    }
}

/// What one exchange did on this side.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExchangeTally {
    /// Turns read from the other side.
    pub turns: usize,
    /// Messages sent.
    pub sent: usize,
    /// Messages received.
    pub received: usize,
    /// Records newly held, promoted ones included.
    pub admitted: usize,
    /// Records the policy check refused or a full journal turned away.
    pub refused: usize,
    /// Records that were malformed or misfiled.
    pub rejected: usize,
}

/// A peer's gossip log, followed journals and policy check.
#[derive(Debug)]
pub struct GossipState {
    log: GossipLog,
    peer: GossipPeer,
    policy: Policy,
}

const fn key(journal: &JournalId) -> [u8; 32] {
    *journal.content_id().digest()
}

impl GossipState {
    /// A state that follows `journals` and checks each new record with
    /// `accept`.
    pub fn new(
        log: GossipLog,
        journals: &[JournalId],
        accept: impl FnMut(&GossipRecord) -> bool + Send + 'static,
    ) -> Self {
        Self {
            log,
            peer: GossipPeer::new(journals),
            policy: Policy::Custom(Box::new(accept)),
        }
    }

    /// A state that follows exactly the verifiers' journals and checks
    /// each record with its journal's verifier.
    pub fn verified(
        log: GossipLog,
        verifiers: impl IntoIterator<Item = JournalGossipVerifier>,
    ) -> Self {
        let verifiers: BTreeMap<[u8; 32], JournalGossipVerifier> = verifiers
            .into_iter()
            .map(|verifier| (key(&verifier.chain().journal_id), verifier))
            .collect();
        let journals: Vec<JournalId> = verifiers
            .values()
            .map(|verifier| verifier.chain().journal_id)
            .collect();
        Self {
            log,
            peer: GossipPeer::new(&journals),
            policy: Policy::Verified(verifiers),
        }
    }

    /// The records held.
    #[must_use]
    pub const fn log(&self) -> &GossipLog {
        &self.log
    }

    /// The journals this state follows.
    #[must_use]
    pub fn journals(&self) -> Vec<JournalId> {
        self.peer.journals()
    }

    /// The opening turn: this peer's summaries.
    ///
    /// # Errors
    ///
    /// Returns the codec error when the summaries do not encode.
    pub fn opening(&self) -> Result<Vec<Vec<u8>>, ExchangeError> {
        Ok(vec![self.peer.open(&self.log).encode()?])
    }

    /// Answers one turn from the other side with this side's turn.
    ///
    /// # Errors
    ///
    /// Returns the codec or limit error for a bad message; records that
    /// fail are counted in `tally` instead.
    pub fn answer(
        &mut self,
        turn: Vec<Vec<u8>>,
        tally: &mut ExchangeTally,
    ) -> Result<Vec<Vec<u8>>, ExchangeError> {
        let Self { log, peer, policy } = self;
        let mut replies = Vec::new();
        for bytes in turn {
            let message = GossipMessage::decode(&bytes)?;
            tally.received += 1;
            let report = match policy {
                Policy::Custom(accept) => {
                    peer.handle(log, message, &mut |record| accept(record))?
                }
                Policy::Verified(verifiers) => peer.handle(log, message, &mut |record| {
                    verifiers
                        .get_mut(&key(&record.journal_id()))
                        .is_some_and(|verifier| verifier.check(record).accepts())
                })?,
            };
            tally.admitted += report.admitted;
            tally.refused += report.refused;
            tally.rejected += report.rejected;
            for reply in report.replies {
                replies.push(reply.encode()?);
            }
        }
        if let Policy::Verified(verifiers) = policy {
            for verifier in verifiers.values_mut() {
                for record in verifier.take_promoted() {
                    if matches!(
                        log.publish(&record),
                        Ok(id_core::graph::journal_gossip::Admitted::New(_))
                    ) {
                        tally.admitted += 1;
                    }
                }
            }
        }
        Ok(replies)
    }
}

async fn write_turn<W: AsyncWrite + Unpin>(send: &mut W, turn: &[Vec<u8>]) -> Result<()> {
    for message in turn {
        write_frame_to(send, message).await?;
    }
    write_frame_to(send, &[]).await
}

/// Reads one turn. `None` means the other side closed its stream
/// before starting a turn.
async fn read_turn<R: AsyncRead + Unpin>(recv: &mut R) -> Result<Option<Vec<Vec<u8>>>> {
    let mut turn = Vec::new();
    loop {
        match read_frame_from(recv).await? {
            None if turn.is_empty() => return Ok(None),
            None => bail!("stream ended inside a turn"),
            Some(frame) if frame.is_empty() => return Ok(Some(turn)),
            Some(frame) => {
                if turn.len() >= MAX_MESSAGES_PER_TURN {
                    bail!("turn exceeds {MAX_MESSAGES_PER_TURN} messages");
                }
                turn.push(frame);
            }
        }
    }
}

fn lock(state: &Mutex<GossipState>) -> Result<std::sync::MutexGuard<'_, GossipState>> {
    state
        .lock()
        .map_err(|_error| anyhow::anyhow!("gossip state lock poisoned"))
}

async fn converse<R, W>(
    state: &Mutex<GossipState>,
    recv: &mut R,
    send: &mut W,
    opener: bool,
) -> Result<ExchangeTally>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut tally = ExchangeTally::default();
    if opener {
        let opening = lock(state)?.opening()?;
        tally.sent += opening.len();
        write_turn(send, &opening).await?;
    }
    for _ in 0..MAX_TURNS {
        let Some(turn) = read_turn(recv).await? else {
            return Ok(tally);
        };
        tally.turns += 1;
        if turn.is_empty() {
            return Ok(tally);
        }
        let replies = lock(state)?.answer(turn, &mut tally)?;
        tally.sent += replies.len();
        write_turn(send, &replies).await?;
        if replies.is_empty() {
            return Ok(tally);
        }
    }
    bail!("gossip exchange exceeded {MAX_TURNS} turns")
}

/// Runs the exchange as the side that opens, over any stream pair.
///
/// # Errors
///
/// Fails on a stream error, a malformed message or too many turns.
pub async fn open_exchange<R, W>(
    state: &Mutex<GossipState>,
    recv: &mut R,
    send: &mut W,
) -> Result<ExchangeTally>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    converse(state, recv, send, true).await
}

/// Runs the exchange as the side that answers, over any stream pair.
///
/// # Errors
///
/// As [`open_exchange`].
pub async fn answer_exchange<R, W>(
    state: &Mutex<GossipState>,
    recv: &mut R,
    send: &mut W,
) -> Result<ExchangeTally>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    converse(state, recv, send, false).await
}

/// Opens an exchange with the node at `target` over Iroh.
///
/// # Errors
///
/// Fails when the peer cannot be reached, the exchange fails, or it
/// does not finish within a minute.
pub async fn gossip_with(
    endpoint: &Endpoint,
    target: impl Into<EndpointAddr>,
    state: &Mutex<GossipState>,
) -> Result<ExchangeTally> {
    let conn = id_core::connectivity::connect(endpoint, target, JOURNAL_GOSSIP_ALPN)
        .await
        .context("connecting to the gossip peer")?;
    let result = tokio::time::timeout(EXCHANGE_TIMEOUT, async {
        let (mut send, mut recv) = conn.open_bi().await.context("opening a stream")?;
        let tally = open_exchange(state, &mut recv, &mut send).await?;
        send.finish().context("finishing the stream")?;
        // The answering side closes once it has read to the end of this
        // stream; closing first could drop the last turn in flight.
        let _ = tokio::time::timeout(CLOSE_GRACE, conn.closed()).await;
        Ok::<_, anyhow::Error>(tally)
    })
    .await
    .unwrap_or_else(|_elapsed| Err(anyhow::anyhow!("gossip exchange timed out")));
    conn.close(0_u32.into(), b"done");
    result
}

type AfterExchange = Arc<dyn Fn(&GossipState, &ExchangeTally) + Send + Sync>;

/// Answers journal gossip over Iroh. Register with
/// `Router::builder(..).accept(JOURNAL_GOSSIP_ALPN, JournalGossipProtocol::new(state))`.
#[derive(Clone)]
pub struct JournalGossipProtocol {
    state: Arc<Mutex<GossipState>>,
    after: Option<AfterExchange>,
}

impl std::fmt::Debug for JournalGossipProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("JournalGossipProtocol")
            .field("state", &self.state)
            .field("after", &self.after.is_some())
            .finish()
    }
}

impl JournalGossipProtocol {
    /// Serves `state`.
    #[must_use]
    pub const fn new(state: Arc<Mutex<GossipState>>) -> Self {
        Self { state, after: None }
    }

    /// Runs `after` once an answered exchange has admitted new records,
    /// with the state locked, for example to write peer-sent rotations
    /// back into a journal store.
    #[must_use]
    pub fn with_after_exchange(
        mut self,
        after: impl Fn(&GossipState, &ExchangeTally) + Send + Sync + 'static,
    ) -> Self {
        self.after = Some(Arc::new(after));
        self
    }
}

impl ProtocolHandler for JournalGossipProtocol {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        let (mut send, mut recv) = conn.accept_bi().await.map_err(AcceptError::from_err)?;
        let outcome = tokio::time::timeout(
            EXCHANGE_TIMEOUT,
            answer_exchange(&self.state, &mut recv, &mut send),
        )
        .await;
        match outcome {
            Ok(Ok(tally)) => {
                if tally.admitted > 0
                    && let Some(after) = &self.after
                    && let Ok(state) = self.state.lock()
                {
                    after(&state, &tally);
                }
                let _ = send.finish();
                // Read to the end of the opener's stream, so its last turn
                // has arrived before the connection closes.
                let _ = tokio::time::timeout(CLOSE_GRACE, async {
                    while let Ok(Some(_frame)) = read_frame_from(&mut recv).await {}
                })
                .await;
                conn.close(0_u32.into(), b"done");
                Ok(())
            }
            Ok(Err(error)) => {
                let _ = send.reset(0_u32.into());
                Err(AcceptError::from_boxed(error.into()))
            }
            Err(_elapsed) => {
                let _ = send.reset(0_u32.into());
                Err(AcceptError::from_boxed("gossip exchange timed out".into()))
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;
    use id_core::graph::journal_gossip::GossipLimits;
    use id_core::graph::journal_reconcile::WriterKeyFence;
    use id_core::id_shape::{ContentId, HashProfile};
    use id_core::signed_envelope::EnvelopeId;

    use super::*;

    fn journal(n: u8) -> JournalId {
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, [n; 32]))
    }

    fn state_with(seqs: &[u64], accept: bool) -> Mutex<GossipState> {
        let mut log = GossipLog::new(GossipLimits::default());
        for seq in seqs {
            log.publish(&GossipRecord::Fence(WriterKeyFence {
                journal_id: journal(1),
                scope_digest: [9; 32],
                fenced_writer_key: SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes(),
                fenced_after_seq: *seq,
            }))
            .unwrap();
        }
        Mutex::new(GossipState::new(log, &[journal(1)], move |_| accept))
    }

    async fn exchange(
        a: &Mutex<GossipState>,
        b: &Mutex<GossipState>,
    ) -> (ExchangeTally, ExchangeTally) {
        let (left, right) = tokio::io::duplex(1 << 16);
        let (mut left_recv, mut left_send) = tokio::io::split(left);
        let (mut right_recv, mut right_send) = tokio::io::split(right);
        let (opened, answered) = tokio::join!(
            open_exchange(a, &mut left_recv, &mut left_send),
            answer_exchange(b, &mut right_recv, &mut right_send),
        );
        (opened.unwrap(), answered.unwrap())
    }

    #[tokio::test]
    async fn two_peers_converge_over_a_stream_in_five_turns() {
        let a = state_with(&[1, 2, 3], true);
        let b = state_with(&[3, 4, 5, 6], true);
        let (opened, answered) = exchange(&a, &b).await;
        let j = journal(1);
        let (sa, sb) = (
            a.lock().unwrap().log().summary(&j),
            b.lock().unwrap().log().summary(&j),
        );
        assert_eq!(sa, sb);
        assert_eq!(sa.count, 6);
        assert_eq!(opened.admitted, 3);
        assert_eq!(answered.admitted, 2);
        assert_eq!(opened.turns + answered.turns, 5);

        let (opened, answered) = exchange(&a, &b).await;
        assert_eq!(opened.sent, 1);
        assert_eq!(answered.sent, 0);
        assert_eq!(opened.turns + answered.turns, 2);
    }

    #[tokio::test]
    async fn two_nodes_converge_over_iroh_and_the_hook_sees_what_landed() {
        use iroh::endpoint::{RelayMode, presets};
        use iroh::protocol::Router;
        use std::sync::atomic::{AtomicUsize, Ordering};

        async fn endpoint() -> Endpoint {
            Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .bind()
                .await
                .unwrap()
        }
        let server = endpoint().await;
        let client = endpoint().await;
        let server_state = Arc::new(state_with(&[1, 2], true));
        let seen = Arc::new(AtomicUsize::new(0));
        let hook_seen = Arc::clone(&seen);
        let protocol = JournalGossipProtocol::new(Arc::clone(&server_state)).with_after_exchange(
            move |state, tally| {
                assert_eq!(state.journals(), vec![journal(1)]);
                hook_seen.fetch_add(tally.admitted, Ordering::SeqCst);
            },
        );
        let router = Router::builder(server.clone())
            .accept(JOURNAL_GOSSIP_ALPN, protocol)
            .spawn();
        let addr = EndpointAddr::from_parts(
            server.id(),
            server.bound_sockets().iter().map(|addr| {
                let ip = if addr.ip().is_unspecified() {
                    std::net::Ipv4Addr::LOCALHOST.into()
                } else {
                    addr.ip()
                };
                iroh::TransportAddr::Ip(std::net::SocketAddr::new(ip, addr.port()))
            }),
        );
        let dialer = state_with(&[2, 3, 4], true);
        let tally = gossip_with(&client, addr, &dialer).await.unwrap();
        assert_eq!(tally.admitted, 1);
        let j = journal(1);
        // The server finishes its side after the dialer's last turn.
        for _ in 0..50 {
            if seen.load(Ordering::SeqCst) == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(seen.load(Ordering::SeqCst), 2);
        assert_eq!(
            server_state.lock().unwrap().log().summary(&j),
            dialer.lock().unwrap().log().summary(&j)
        );
        assert_eq!(dialer.lock().unwrap().log().summary(&j).count, 4);
        let _ = router.shutdown().await;
    }

    #[tokio::test]
    async fn a_refusing_policy_keeps_records_out() {
        let a = state_with(&[1, 2], true);
        let b = state_with(&[], false);
        let (_opened, answered) = exchange(&a, &b).await;
        assert_eq!(answered.refused, 2);
        assert_eq!(b.lock().unwrap().log().summary(&journal(1)).count, 0);
    }

    #[tokio::test]
    async fn a_malformed_turn_ends_the_exchange_with_an_error() {
        let b = state_with(&[1], true);
        let (left, right) = tokio::io::duplex(1 << 16);
        let (_left_recv, mut left_send) = tokio::io::split(left);
        let (mut right_recv, mut right_send) = tokio::io::split(right);
        write_turn(&mut left_send, &[vec![0xFF, 0xFF]])
            .await
            .unwrap();
        let outcome = answer_exchange(&b, &mut right_recv, &mut right_send).await;
        assert!(outcome.is_err());
    }
}
