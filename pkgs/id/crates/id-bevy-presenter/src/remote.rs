//! The link to a world hosted in another process (design §3, first
//! posture: the append gate stays outside the presenter).
//!
//! The protocol is one JSON object per line in each direction, request
//! then reply. Its only payloads are the bridge's own shapes: a journal
//! [`PositionBatch`], a shell-contract `input` frame carrying an intent,
//! a [`GateVerdict`], and the v1 device manifest. A presenter must say
//! hello with its manifest before anything else; the host validates it
//! with the standard manifest parser and answers with the provider names
//! the world grants.
//!
//! [`RemoteWorld`] is the presenter's side: it is the bridge's
//! [`JournalSource`] and [`AppendGate`], so the bridge runs unchanged
//! against a remote world. [`serve`] is the host's side.

use std::fmt;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use id_bevy_bridge::{AppendGate, GateVerdict, JournalSource, PositionBatch};
use id_caps::world_caps::DeviceManifest;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Most positions one `read_after` reply carries, whatever was asked.
pub const MAX_BATCHES_PER_READ: usize = 1024;

const REMOTE_RECONNECT_MAX_ATTEMPTS: u8 = 6;
const REMOTE_RECONNECT_INITIAL_BACKOFF: Duration = Duration::from_millis(100);
const REMOTE_RECONNECT_MAX_BACKOFF: Duration = Duration::from_secs(2);
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const TCP_IO_TIMEOUT: Duration = Duration::from_secs(5);

type Reader = Box<dyn BufRead + Send>;
type Writer = Box<dyn Write + Send>;
type Reconnector = Box<dyn FnMut() -> io::Result<(Reader, Writer)> + Send>;

#[derive(Debug, Clone, Copy)]
struct ReconnectPolicy {
    max_attempts: u8,
    initial_backoff: Duration,
    max_backoff: Duration,
}

impl ReconnectPolicy {
    const fn remote() -> Self {
        Self {
            max_attempts: REMOTE_RECONNECT_MAX_ATTEMPTS,
            initial_backoff: REMOTE_RECONNECT_INITIAL_BACKOFF,
            max_backoff: REMOTE_RECONNECT_MAX_BACKOFF,
        }
    }

    const fn disabled() -> Self {
        Self {
            max_attempts: 0,
            initial_backoff: Duration::ZERO,
            max_backoff: Duration::ZERO,
        }
    }

    fn delay_for_attempt(self, attempt: u8) -> Duration {
        let shift = u32::from(attempt.saturating_sub(1).min(31));
        self.initial_backoff
            .saturating_mul(1u32 << shift)
            .min(self.max_backoff)
    }
}

/// Whether the remote projection is current and how much reconnect budget remains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteFeedStatus {
    /// True from the first transport loss until a post-reconnect journal read succeeds.
    pub stale: bool,
    /// Reconnect attempts during the current stale period.
    pub reconnect_attempts: u8,
    /// True once all configured reconnect attempts have failed.
    pub reconnect_exhausted: bool,
}

impl RemoteFeedStatus {
    /// Whether the remote feed is current and has not exhausted reconnects.
    #[must_use]
    pub const fn is_healthy(&self) -> bool {
        !self.stale && !self.reconnect_exhausted
    }

    /// Whether the remote feed is currently stale and still eligible to reconnect.
    #[must_use]
    pub const fn is_reconnecting(&self) -> bool {
        self.stale && !self.reconnect_exhausted
    }
}

/// A request from the presenter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// Join: the presenter's v1 device manifest, in wire form.
    Hello {
        /// `DeviceManifest::to_json` output.
        device: serde_json::Value,
    },
    /// Up to `max` positions strictly after `after`.
    ReadAfter {
        /// The presenter's applied position.
        after: Option<u64>,
        /// The presenter's lag budget.
        max: usize,
    },
    /// How many positions exist strictly after `after`.
    PendingAfter {
        /// The presenter's applied position.
        after: Option<u64>,
    },
    /// Submit one shell-contract `input` frame to the append gate.
    Submit {
        /// The frame.
        frame: serde_json::Value,
    },
}

impl Request {
    /// Wire operation name matching the `#[serde(tag = "op")]` tag.
    #[must_use]
    pub const fn op_name(&self) -> &'static str {
        match self {
            Self::Hello { .. } => "hello",
            Self::ReadAfter { .. } => "read_after",
            Self::PendingAfter { .. } => "pending_after",
            Self::Submit { .. } => "submit",
        }
    }
}

/// The host's reply to one request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case", deny_unknown_fields)]
pub enum Reply {
    /// The manifest was accepted; these providers are granted.
    Welcome {
        /// Granted provider names.
        granted: Vec<String>,
    },
    /// The request was refused.
    Refused {
        /// Why.
        reason: String,
    },
    /// Journal positions, ascending.
    Batches {
        /// The positions.
        batches: Vec<PositionBatch>,
    },
    /// A pending count.
    Pending {
        /// Positions after the one asked about.
        pending: u64,
    },
    /// The gate journaled the intent.
    Accepted {
        /// The confirming position.
        position: u64,
    },
    /// The gate refused the intent.
    Rejected {
        /// The gate's reason.
        reason: String,
    },
}

/// What a host serves: a journal, an append gate and the world's
/// provider grants.
pub trait HostedWorld: JournalSource + AppendGate {
    /// The provider names the world grants a presenter.
    fn granted(&self) -> Vec<String>;

    /// Admit one more presenter whose manifest checked out, or say why
    /// not. Every admitted presenter departs once its link closes.
    ///
    /// # Errors
    ///
    /// Why the world will not admit another presenter now.
    fn admit(&self) -> Result<(), String> {
        Ok(())
    }

    /// A presenter admitted by [`Self::admit`] has gone.
    fn depart(&self) {}
}

/// Why a call to the host failed.
#[derive(Debug, Clone, Error, PartialEq, Eq)]
pub enum RemoteError {
    /// Reading or writing the link failed, or it closed.
    #[error("link to the host failed: {0}")]
    Link(String),
    /// The host's reply was not a reply.
    #[error("host sent an unreadable reply: {0}")]
    Garbled(String),
    /// The host answered with a reply that does not fit the request.
    #[error("host replied out of turn")]
    OutOfTurn,
    /// The host refused the request.
    #[error("host refused: {0}")]
    Refused(String),
}

struct Link {
    reader: Reader,
    writer: Writer,
    fault: Option<RemoteError>,
    reconnector: Option<Reconnector>,
    reconnect_policy: ReconnectPolicy,
    reconnect_attempts: u8,
    retry_at: Option<Instant>,
    stale: bool,
    hello_device: Option<serde_json::Value>,
}

/// The presenter's side of the link.
///
/// TCP links reconnect only safe reads and the idempotent hello handshake
/// with bounded backoff. The feed remains stale until a post-reconnect
/// `read_after` response is successfully received; submits are never replayed.
pub struct RemoteWorld {
    link: Mutex<Link>,
}

impl fmt::Debug for RemoteWorld {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteWorld")
            .field("fault", &self.fault())
            .field("status", &self.feed_status())
            .finish_non_exhaustive()
    }
}

impl RemoteWorld {
    /// A non-reconnecting link over `reader` and `writer`.
    pub fn new(reader: Box<dyn BufRead + Send>, writer: Box<dyn Write + Send>) -> Self {
        Self::with_reconnector(reader, writer, None, ReconnectPolicy::disabled())
    }

    fn with_reconnector(
        reader: Reader,
        writer: Writer,
        reconnector: Option<Reconnector>,
        reconnect_policy: ReconnectPolicy,
    ) -> Self {
        Self {
            link: Mutex::new(Link {
                reader,
                writer,
                fault: None,
                reconnector,
                reconnect_policy,
                reconnect_attempts: 0,
                retry_at: None,
                stale: false,
                hello_device: None,
            }),
        }
    }

    fn link(&self) -> MutexGuard<'_, Link> {
        self.link.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The fault that broke the current transport, if one is recorded.
    #[must_use]
    pub fn fault(&self) -> Option<RemoteError> {
        self.link().fault.clone()
    }

    /// Whether the remote journal feed is stale and how much retry budget remains.
    #[must_use]
    pub fn feed_status(&self) -> RemoteFeedStatus {
        let link = self.link();
        RemoteFeedStatus {
            stale: link.stale,
            reconnect_attempts: link.reconnect_attempts,
            reconnect_exhausted: link.stale
                && link.fault.is_some()
                && (link.reconnector.is_none()
                    || link.reconnect_attempts >= link.reconnect_policy.max_attempts),
        }
    }

    /// Send one request and read its reply.
    ///
    /// # Errors
    ///
    /// A refusal is an error but does not break the link. Safe reads
    /// reconnect with bounded backoff after a transport fault; a submit is
    /// never replayed automatically because its outcome may be ambiguous.
    pub fn call(&self, request: &Request) -> Result<Reply, RemoteError> {
        let mut link = self.link();
        if let Request::Hello { device } = request {
            link.hello_device = Some(device.clone());
        }
        if link.stale && matches!(request, Request::Submit { .. }) {
            return Err(RemoteError::Refused(
                "remote projection is stale; wait for it to reconnect and resync".to_owned(),
            ));
        }
        if link.fault.is_some()
            && (!matches!(
                request,
                Request::Hello { .. } | Request::ReadAfter { .. } | Request::PendingAfter { .. }
            ) || !link.try_reconnect())
        {
            return Err(link
                .fault
                .clone()
                .unwrap_or_else(|| RemoteError::Link("remote reconnect unavailable".to_owned())));
        }
        match exchange(&mut link, request) {
            Ok(Reply::Refused { reason }) => Err(RemoteError::Refused(reason)),
            Ok(reply) => {
                if matches!(request, Request::ReadAfter { .. })
                    && matches!(&reply, Reply::Batches { .. })
                {
                    link.mark_projection_fresh();
                }
                Ok(reply)
            }
            Err(fault) => {
                link.mark_fault(fault.clone());
                Err(fault)
            }
        }
    }

    /// Say hello with `device` and learn the providers the world grants.
    ///
    /// # Errors
    ///
    /// The host refused the manifest, or the link failed.
    pub fn hello(&self, device: &DeviceManifest) -> Result<Vec<String>, RemoteError> {
        match self.call(&Request::Hello {
            device: device.to_json(),
        })? {
            Reply::Welcome { granted } => Ok(granted),
            _ => Err(RemoteError::OutOfTurn),
        }
    }

    /// The whole journal, as the host holds it now.
    ///
    /// # Errors
    ///
    /// The link failed or the host replied out of turn.
    pub fn whole_journal(&self) -> Result<Vec<PositionBatch>, RemoteError> {
        let mut journal: Vec<PositionBatch> = Vec::new();
        loop {
            let after = journal.last().map(|batch| batch.position);
            let reply = self.call(&Request::ReadAfter {
                after,
                max: MAX_BATCHES_PER_READ,
            })?;
            let Reply::Batches { batches } = reply else {
                return Err(RemoteError::OutOfTurn);
            };
            if batches.is_empty() {
                return Ok(journal);
            }
            journal.extend(batches);
        }
    }
}

impl Link {
    fn mark_fault(&mut self, fault: RemoteError) {
        self.fault = Some(fault);
        self.stale = true;
        self.schedule_retry();
    }

    fn mark_projection_fresh(&mut self) {
        self.fault = None;
        self.retry_at = None;
        self.reconnect_attempts = 0;
        self.stale = false;
    }

    fn schedule_retry(&mut self) {
        if self.reconnector.is_none()
            || self.reconnect_attempts >= self.reconnect_policy.max_attempts
        {
            self.retry_at = None;
            return;
        }
        let next_attempt = self.reconnect_attempts.saturating_add(1);
        self.retry_at =
            Some(Instant::now() + self.reconnect_policy.delay_for_attempt(next_attempt));
    }

    fn fail_reconnect(&mut self, fault: RemoteError) {
        self.mark_fault(fault);
    }

    fn try_reconnect(&mut self) -> bool {
        if self.reconnect_attempts >= self.reconnect_policy.max_attempts
            || self
                .retry_at
                .is_none_or(|retry_at| Instant::now() < retry_at)
        {
            return false;
        }
        let Some(device) = self.hello_device.clone() else {
            return false;
        };
        self.reconnect_attempts = self.reconnect_attempts.saturating_add(1);
        let transport = match self.reconnector.as_mut() {
            Some(reconnect) => reconnect(),
            None => return false,
        };
        let (reader, writer) = match transport {
            Ok(transport) => transport,
            Err(error) => {
                self.fail_reconnect(RemoteError::Link(error.to_string()));
                return false;
            }
        };
        self.reader = reader;
        self.writer = writer;
        match exchange(self, &Request::Hello { device }) {
            Ok(Reply::Welcome { .. }) => {
                self.fault = None;
                self.retry_at = None;
                // Remain stale until a successful read_after is projected.
                true
            }
            Ok(Reply::Refused { reason }) => {
                self.fail_reconnect(RemoteError::Refused(reason));
                false
            }
            Ok(_) => {
                self.fail_reconnect(RemoteError::OutOfTurn);
                false
            }
            Err(fault) => {
                self.fail_reconnect(fault);
                false
            }
        }
    }
}

fn exchange(link: &mut Link, request: &Request) -> Result<Reply, RemoteError> {
    let mut encoded =
        serde_json::to_string(request).map_err(|error| RemoteError::Link(error.to_string()))?;
    encoded.push('\n');
    link.writer
        .write_all(encoded.as_bytes())
        .and_then(|()| link.writer.flush())
        .map_err(|error| RemoteError::Link(error.to_string()))?;
    let mut reply = String::new();
    let read = link
        .reader
        .read_line(&mut reply)
        .map_err(|error| RemoteError::Link(error.to_string()))?;
    if read == 0 {
        return Err(RemoteError::Link("the host closed the link".to_owned()));
    }
    serde_json::from_str(&reply).map_err(|error| RemoteError::Garbled(error.to_string()))
}

impl JournalSource for RemoteWorld {
    fn read_after(&self, after: Option<u64>, max: usize) -> Vec<PositionBatch> {
        match self.call(&Request::ReadAfter { after, max }) {
            Ok(Reply::Batches { batches }) => batches,
            _ => Vec::new(),
        }
    }

    fn pending_after(&self, after: Option<u64>) -> u64 {
        match self.call(&Request::PendingAfter { after }) {
            Ok(Reply::Pending { pending }) => pending,
            _ => 0,
        }
    }
}

impl AppendGate for RemoteWorld {
    fn submit(&self, frame: &serde_json::Value) -> GateVerdict {
        match self.call(&Request::Submit {
            frame: frame.clone(),
        }) {
            Ok(Reply::Accepted { position }) => GateVerdict::Accepted { position },
            Ok(Reply::Rejected { reason }) => GateVerdict::Rejected { reason },
            Ok(_) => GateVerdict::Rejected {
                reason: RemoteError::OutOfTurn.to_string(),
            },
            Err(error) => GateVerdict::Rejected {
                reason: error.to_string(),
            },
        }
    }
}

/// Answer one request for `world`. `admitted` records whether the
/// presenter has said hello and been admitted.
pub fn answer(world: &dyn HostedWorld, admitted: &mut bool, request: Request) -> Reply {
    match request {
        Request::Hello { .. } if *admitted => Reply::Welcome {
            granted: world.granted(),
        },
        Request::Hello { device } => match DeviceManifest::from_json(&device) {
            Ok(_) => match world.admit() {
                Ok(()) => {
                    *admitted = true;
                    Reply::Welcome {
                        granted: world.granted(),
                    }
                }
                Err(reason) => Reply::Refused { reason },
            },
            Err(error) => Reply::Refused {
                reason: format!("device manifest refused: {error:?}"),
            },
        },
        _ if !*admitted => Reply::Refused {
            reason: "say hello with a device manifest first".to_owned(),
        },
        Request::ReadAfter { after, max } => Reply::Batches {
            batches: world.read_after(after, max.min(MAX_BATCHES_PER_READ)),
        },
        Request::PendingAfter { after } => Reply::Pending {
            pending: world.pending_after(after),
        },
        Request::Submit { frame } => match world.submit(&frame) {
            GateVerdict::Accepted { position } => Reply::Accepted { position },
            GateVerdict::Rejected { reason } => Reply::Rejected { reason },
        },
    }
}

/// Serve `world` over `reader` and `writer` until the presenter closes
/// the link. An admitted presenter departs when the link ends, however
/// it ends.
///
/// # Errors
///
/// Reading or writing the link failed.
pub fn serve(
    world: &dyn HostedWorld,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> io::Result<()> {
    let mut admitted = false;
    let outcome = serve_lines(world, &mut admitted, reader, writer);
    if admitted {
        world.depart();
    }
    outcome
}

fn serve_lines(
    world: &dyn HostedWorld,
    admitted: &mut bool,
    reader: &mut dyn BufRead,
    writer: &mut dyn Write,
) -> io::Result<()> {
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let reply = match serde_json::from_str::<Request>(&line) {
            Ok(request) => answer(world, admitted, request),
            Err(error) => Reply::Refused {
                reason: format!("unreadable request: {error}"),
            },
        };
        let mut out = serde_json::to_string(&reply).map_err(io::Error::other)?;
        out.push('\n');
        writer.write_all(out.as_bytes())?;
        writer.flush()?;
    }
}

/// Start `program` with `args` as a host process and link to it over
/// its standard input and output.
///
/// # Errors
///
/// The process could not start or its pipes were not available.
pub fn spawn_host(program: &Path, args: &[String]) -> io::Result<(Child, RemoteWorld)> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        return Err(io::Error::other("host process has no pipes"));
    };
    let world = RemoteWorld::new(Box::new(BufReader::new(stdout)), Box::new(stdin));
    Ok((child, world))
}

/// Link to a world served on `addr` by [`listen`]. The initial connect is
/// bounded, and later transport drops get at most six reconnect attempts
/// with exponential backoff capped at two seconds.
///
/// # Errors
///
/// No address resolved or the initial connection failed.
pub fn connect_tcp(addr: impl ToSocketAddrs) -> io::Result<RemoteWorld> {
    let addresses: Vec<SocketAddr> = addr.to_socket_addrs()?.collect();
    let (reader, writer) = tcp_transport(&addresses)?;
    let reconnect_addresses = addresses;
    let reconnector: Reconnector = Box::new(move || tcp_transport(&reconnect_addresses));
    Ok(RemoteWorld::with_reconnector(
        reader,
        writer,
        Some(reconnector),
        ReconnectPolicy::remote(),
    ))
}

fn tcp_transport(addresses: &[SocketAddr]) -> io::Result<(Reader, Writer)> {
    let mut last_error = None;
    for address in addresses {
        match TcpStream::connect_timeout(address, TCP_CONNECT_TIMEOUT) {
            Ok(stream) => {
                stream.set_nodelay(true)?;
                stream.set_read_timeout(Some(TCP_IO_TIMEOUT))?;
                stream.set_write_timeout(Some(TCP_IO_TIMEOUT))?;
                let reader = BufReader::new(stream.try_clone()?);
                return Ok((Box::new(reader), Box::new(stream)));
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        io::Error::new(
            io::ErrorKind::AddrNotAvailable,
            "address resolved to no endpoints",
        )
    }))
}

/// A world's door for other presenters (design §3, host posture): each
/// connection is served on its own thread, through [`serve`], so every
/// presenter is admitted by the world's own [`HostedWorld::admit`].
///
/// Dropping the listener stops it taking new presenters; presenters
/// already admitted keep their links until they close them.
#[derive(Debug)]
pub struct Listener {
    addr: SocketAddr,
    stopped: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
}

/// Start admitting presenters to `world` on `addr`. Use port 0 for any
/// free port; [`Listener::addr`] says which one was taken.
///
/// # Errors
///
/// The address could not be bound.
pub fn listen<W: HostedWorld>(world: Arc<W>, addr: impl ToSocketAddrs) -> io::Result<Listener> {
    let listener = TcpListener::bind(addr)?;
    let addr = listener.local_addr()?;
    let stopped = Arc::new(AtomicBool::new(false));
    let stop = Arc::clone(&stopped);
    let accepting = std::thread::Builder::new()
        .name("id-bevy-world-door".to_owned())
        .spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(stream) = stream else {
                    continue;
                };
                let world = Arc::clone(&world);
                let _ = std::thread::Builder::new()
                    .name("id-bevy-world-link".to_owned())
                    .spawn(move || serve_stream(&*world, stream));
            }
        })?;
    Ok(Listener {
        addr,
        stopped,
        accepting: Some(accepting),
    })
}

fn serve_stream(world: &dyn HostedWorld, stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let Ok(reading) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reading);
    let mut writer = stream;
    let _ = serve(world, &mut reader, &mut writer);
}

impl Listener {
    /// The address presenters connect to.
    #[must_use]
    pub const fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Stop taking new presenters and wait for the door to close.
    pub fn stop(&mut self) {
        let Some(accepting) = self.accepting.take() else {
            return;
        };
        self.stopped.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the flag.
        let _ = TcpStream::connect(self.addr);
        let _ = accepting.join();
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Cursor, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    fn scripted_transport(replies: Vec<serde_json::Value>) -> (Reader, Writer) {
        let wire = replies
            .into_iter()
            .map(|reply| format!("{reply}\n"))
            .collect::<String>();
        (
            Box::new(BufReader::new(Cursor::new(wire.into_bytes()))),
            Box::new(Vec::<u8>::new()),
        )
    }

    fn read_request(reader: &mut BufReader<TcpStream>) -> io::Result<serde_json::Value> {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        Ok(serde_json::from_str(&line)?)
    }

    fn write_reply(stream: &mut TcpStream, reply: serde_json::Value) -> io::Result<()> {
        writeln!(stream, "{reply}")?;
        stream.flush()
    }

    fn accept_peer(listener: &TcpListener) -> io::Result<TcpStream> {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
                    return Ok(stream);
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(io::Error::new(
                            io::ErrorKind::TimedOut,
                            "presenter did not connect",
                        ));
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                Err(error) => return Err(error),
            }
        }
    }

    #[test]
    fn presenter_frame_stays_stale_until_the_reconnected_read_is_projected()
    -> Result<(), RemoteError> {
        let welcome = serde_json::json!({"reply":"welcome","granted":[]});
        let empty_page = serde_json::json!({"reply":"batches","batches":[]});
        let caught_up = serde_json::json!({"reply":"pending","pending":0});
        let mut initial = vec![welcome.clone()];
        for _ in 0..3 {
            initial.push(empty_page.clone());
            initial.push(caught_up.clone());
        }
        let reconnected = vec![
            welcome,
            serde_json::json!({"reply":"pending","pending":1}),
            serde_json::json!({
                "reply":"batches",
                "batches":[{"position":1,"deltas":[]}]
            }),
            caught_up,
        ];
        let reconnect_replies = reconnected.clone();
        let reconnector: Reconnector =
            Box::new(move || Ok(scripted_transport(reconnect_replies.clone())));
        let (initial_reader, initial_writer) = scripted_transport(initial);
        let remote = Arc::new(RemoteWorld::with_reconnector(
            initial_reader,
            initial_writer,
            Some(reconnector),
            ReconnectPolicy {
                max_attempts: 3,
                initial_backoff: Duration::ZERO,
                max_backoff: Duration::ZERO,
            },
        ));

        let mut session = crate::Session::join(&remote)?;
        assert!(
            !session
                .app_mut()
                .world()
                .resource::<crate::PresentedFrame>()
                .stale
        );

        // The original pipe ends. JournalTail sees no page, then its pending
        // check reconnects and re-handshakes, but the old projection remains
        // explicitly stale until the next read is applied.
        session.app_mut().update();
        assert!(
            session
                .app_mut()
                .world()
                .resource::<crate::PresentedFrame>()
                .stale
        );
        assert_eq!(remote.feed_status().reconnect_attempts, 1);

        session.app_mut().update();
        let frame = session
            .app_mut()
            .world()
            .resource::<crate::PresentedFrame>();
        assert!(!frame.stale);
        assert_eq!(frame.applied, Some(1));
        assert_eq!(remote.feed_status().reconnect_attempts, 0);
        Ok(())
    }

    #[test]
    fn reconnect_backoff_is_monotonic_and_capped_for_every_attempt() {
        let policy = ReconnectPolicy::remote();
        let mut previous = Duration::ZERO;
        for attempt in 1..=u8::MAX {
            let delay = policy.delay_for_attempt(attempt);
            assert!(
                delay >= previous,
                "attempt {attempt} backed off less than its predecessor"
            );
            assert!(
                delay <= REMOTE_RECONNECT_MAX_BACKOFF,
                "attempt {attempt} exceeded the cap"
            );
            previous = delay;
        }
        assert_eq!(
            policy.delay_for_attempt(1),
            REMOTE_RECONNECT_INITIAL_BACKOFF
        );
        assert_eq!(
            policy.delay_for_attempt(REMOTE_RECONNECT_MAX_ATTEMPTS),
            REMOTE_RECONNECT_MAX_BACKOFF
        );
    }

    #[test]
    fn reconnect_stops_after_the_configured_number_of_attempts() -> Result<(), RemoteError> {
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempt_counter = Arc::clone(&attempts);
        let reconnector: Reconnector = Box::new(move || {
            attempt_counter.fetch_add(1, Ordering::SeqCst);
            Err(io::Error::new(
                io::ErrorKind::ConnectionRefused,
                "still offline",
            ))
        });
        let (reader, writer) =
            scripted_transport(vec![serde_json::json!({"reply":"welcome","granted":[]})]);
        let remote = RemoteWorld::with_reconnector(
            reader,
            writer,
            Some(reconnector),
            ReconnectPolicy {
                max_attempts: 2,
                initial_backoff: Duration::ZERO,
                max_backoff: Duration::ZERO,
            },
        );
        remote.hello(&crate::device_manifest(640, 480))?;
        assert!(remote.read_after(None, 1).is_empty());
        assert!(remote.feed_status().stale);
        for _ in 0..3 {
            let _ = remote.pending_after(None);
        }
        let status = remote.feed_status();
        assert_eq!(status.reconnect_attempts, 2);
        assert!(status.reconnect_exhausted);
        assert!(status.stale);
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        Ok(())
    }

    #[test]
    fn tcp_link_recovers_after_peer_drop_and_reads_the_fresh_projection()
    -> Result<(), Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let (reconnected_tx, reconnected_rx) = mpsc::channel();
        let server = thread::spawn(move || -> io::Result<()> {
            let mut first = accept_peer(&listener)?;
            let mut first_reader = BufReader::new(first.try_clone()?);
            assert_eq!(read_request(&mut first_reader)?["op"], "hello");
            write_reply(
                &mut first,
                serde_json::json!({"reply":"welcome","granted":[]}),
            )?;
            assert_eq!(read_request(&mut first_reader)?["op"], "read_after");
            write_reply(
                &mut first,
                serde_json::json!({"reply":"batches","batches":[]}),
            )?;
            assert_eq!(read_request(&mut first_reader)?["op"], "pending_after");
            write_reply(
                &mut first,
                serde_json::json!({"reply":"pending","pending":0}),
            )?;
            drop(first_reader);
            drop(first);

            let mut second = accept_peer(&listener)?;
            let mut second_reader = BufReader::new(second.try_clone()?);
            assert_eq!(read_request(&mut second_reader)?["op"], "hello");
            write_reply(
                &mut second,
                serde_json::json!({"reply":"welcome","granted":[]}),
            )?;
            assert_eq!(read_request(&mut second_reader)?["op"], "read_after");
            reconnected_tx.send(()).map_err(io::Error::other)?;
            write_reply(
                &mut second,
                serde_json::json!({
                    "reply":"batches",
                    "batches":[{"position":1,"deltas":[]}]
                }),
            )?;
            Ok(())
        });

        let remote = connect_tcp(address)?;
        remote.hello(&crate::device_manifest(640, 480))?;
        assert!(remote.read_after(None, 1).is_empty());
        assert_eq!(remote.pending_after(None), 0);

        // The peer closes after the healthy projection. The first failed
        // read reports no data and records the stale link; later safe reads
        // reconnect, re-handshake, and return the new journal projection.
        assert!(remote.read_after(None, 1).is_empty());
        assert!(remote.feed_status().stale);
        let deadline = Instant::now() + Duration::from_secs(2);
        let recovered = loop {
            let batches = remote.read_after(None, 1);
            if !batches.is_empty() {
                break batches;
            }
            assert!(Instant::now() < deadline, "remote link did not recover");
            thread::sleep(Duration::from_millis(10));
        };
        reconnected_rx.recv_timeout(Duration::from_secs(1))?;
        assert_eq!(recovered[0].position, 1);
        assert!(remote.fault().is_none());
        assert!(!remote.feed_status().stale);
        server
            .join()
            .unwrap_or_else(|payload| std::panic::resume_unwind(payload))?;
        Ok(())
    }

    #[test]
    fn remote_feed_status_predicates_and_request_op_names() {
        let healthy = RemoteFeedStatus {
            stale: false,
            reconnect_attempts: 0,
            reconnect_exhausted: false,
        };
        assert!(healthy.is_healthy());
        assert!(!healthy.is_reconnecting());

        let reconnecting = RemoteFeedStatus {
            stale: true,
            reconnect_attempts: 1,
            reconnect_exhausted: false,
        };
        assert!(!reconnecting.is_healthy());
        assert!(reconnecting.is_reconnecting());

        let exhausted = RemoteFeedStatus {
            stale: true,
            reconnect_attempts: 3,
            reconnect_exhausted: true,
        };
        assert!(!exhausted.is_healthy());
        assert!(!exhausted.is_reconnecting());

        assert_eq!(
            Request::Hello {
                device: serde_json::json!({}),
            }
            .op_name(),
            "hello"
        );
        assert_eq!(
            Request::ReadAfter {
                after: None,
                max: 1
            }
            .op_name(),
            "read_after"
        );
        assert_eq!(
            Request::PendingAfter { after: Some(2) }.op_name(),
            "pending_after"
        );
        assert_eq!(
            Request::Submit {
                frame: serde_json::json!({}),
            }
            .op_name(),
            "submit"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn remote_request_rejects_unknown_fields() {
        let valid: Request =
            serde_json::from_str(r#"{"op":"hello","device":{}}"#).unwrap();
        assert_eq!(valid.op_name(), "hello");

        let extra_hello = serde_json::from_str::<Request>(
            r#"{"op":"hello","device":{},"grant_override":["admin"]}"#,
        )
        .unwrap_err();
        assert!(
            extra_hello.to_string().contains("unknown field"),
            "unexpected error: {extra_hello}"
        );

        let extra_read = serde_json::from_str::<Request>(
            r#"{"op":"read_after","after":1,"max":10,"extra":true}"#,
        )
        .unwrap_err();
        assert!(
            extra_read.to_string().contains("unknown field"),
            "unexpected error: {extra_read}"
        );

        let extra_submit = serde_json::from_str::<Request>(
            r#"{"op":"submit","frame":{},"bypass_gate":true}"#,
        )
        .unwrap_err();
        assert!(
            extra_submit.to_string().contains("unknown field"),
            "unexpected error: {extra_submit}"
        );
    }

    #[test]
    fn remote_reply_rejects_unknown_fields() {
        let valid: Reply =
            serde_json::from_str(r#"{"reply":"welcome","granted":["world"]}"#).unwrap();
        assert_eq!(
            valid,
            Reply::Welcome {
                granted: vec!["world".to_owned()],
            }
        );

        let extra_welcome = serde_json::from_str::<Reply>(
            r#"{"reply":"welcome","granted":[],"injected_cap":"root"}"#,
        )
        .unwrap_err();
        assert!(
            extra_welcome.to_string().contains("unknown field"),
            "unexpected error: {extra_welcome}"
        );

        let extra_refused = serde_json::from_str::<Reply>(
            r#"{"reply":"refused","reason":"denied","extra":1}"#,
        )
        .unwrap_err();
        assert!(
            extra_refused.to_string().contains("unknown field"),
            "unexpected error: {extra_refused}"
        );
    }
}
