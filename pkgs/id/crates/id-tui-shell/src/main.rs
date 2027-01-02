//! `id-tui-shell`: the terminal shell for an `id` world session
//! (#12818).
//!
//! ```text
//! id-tui-shell (--ticket <uri> | --ticket-file <path>) [--addr <ip:port>]... [--no-relay]
//! id-tui-shell --node <node-id> --capability <cap> [--world <name>]
//!              [--module-hash <hash> [--release-identity <id>]]
//!              [--addr <ip:port>]... [--no-relay]
//! ```
//!
//! A host with an active module admits only joins that name that
//! module (#19253). Before each join the shell asks the world for its
//! active module and verifies it as the browser shell does: a signed
//! release whose publisher the host's trust list accepted. A world
//! running anything else is refused unless `--module-hash` (and, for
//! a signed bundle, `--release-identity`) pins the module explicitly.
//!
//! Dials the world host the way `id world join` does, joins with the
//! capability, and runs [`App`] in the terminal: host frames and keys
//! go in, contract-checked frames come out, and the three panels are
//! redrawn after each. When the host stream ends the shell redials and
//! resumes from its last applied sequence; a host refusal ends the
//! session with the host's message.

#[path = "../../../cartridges/session.rs"]
mod cartridges;
mod machine;

use std::io::{Read, Write as _};
use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use id::commands::world::{TicketRelease, TicketTarget};
use id::frames::{read_frame, write_frame};
use id::world_net::{WorldClient, route_frame};
use id_tui_shell::app::{App, Input, Step};
use id_tui_shell::frames::{self, ModuleIdentity};
use id_tui_shell::release::{self, VerifiedRelease};
use id_tui_shell::term;
use id_tui_shell::term_caps::{MouseMode, TerminalCapabilities, TerminalProbe};
use iroh::endpoint::{RecvStream, RelayMode, SendStream, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, TransportAddr};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture,
};
use ratatui::crossterm::execute;
use serde_json::Value;
use tokio::sync::mpsc;

const USAGE: &str = "Usage: id-tui-shell (--ticket <uri> | --ticket-file <path>) [--addr <ip:port>]... [--no-relay] [--mouse] [--bell]\n\
                     \x20      id-tui-shell --node <node-id> --capability <cap> \
                     [--world <name>] [--module-hash <hash> [--release-identity <id>]] \
                     [--addr <ip:port>]... [--no-relay] [--mouse] [--bell]";

/// How many times a dropped session is redialed before the shell gives
/// up, and the longest wait between tries.
const REDIAL_TRIES: u32 = 6;
const REDIAL_MAX_WAIT: Duration = Duration::from_secs(30);
/// How long the release preflight waits for the host's `module_info`.
const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(30);

/// Where and how to join.
#[derive(Default)]
struct Args {
    node: String,
    capability: String,
    world: Option<String>,
    module_hash: Option<String>,
    release_identity: Option<String>,
    addrs: Vec<SocketAddr>,
    no_relay: bool,
    mouse: bool,
    bell: bool,
    ticket: Option<TicketRelease>,
}

const TICKET_REFUSAL: &str =
    "Invitation refused. Check the world and ask the host for a fresh ticket.";

fn read_ticket(path: &str) -> Result<String> {
    // Allow a single trailing CRLF beyond the wire limit, but never
    // allocate an unbounded file or print a secret mistaken for a path.
    let source = std::fs::File::open(path);
    let file = source.map_err(|_| anyhow::anyhow!("cannot open ticket file"))?;
    let limit = TicketTarget::MAX_TEXT_BYTES + 2;
    let mut text = String::new();
    file.take(limit as u64 + 1)
        .read_to_string(&mut text)
        .context("cannot read ticket file")?;
    anyhow::ensure!(text.len() <= limit, "ticket file is too large");
    Ok(text)
}

fn parse_args(mut iter: impl Iterator<Item = String>) -> Result<Args> {
    let mut args = Args::default();
    let mut ticket = None;
    let mut manual = false;
    while let Some(flag) = iter.next() {
        let mut value = |name: &str| -> Result<String> {
            iter.next()
                .with_context(|| format!("{name} needs a value\n{USAGE}"))
        };
        manual |= matches!(
            flag.as_str(),
            "--node" | "--capability" | "--world" | "--module-hash" | "--release-identity"
        );
        match flag.as_str() {
            "--ticket" | "--ticket-file" => {
                anyhow::ensure!(ticket.is_none(), "provide only one ticket");
                let input = value(&flag)?;
                ticket = Some(if flag == "--ticket-file" {
                    read_ticket(&input)?
                } else {
                    input
                });
            }
            "--node" => args.node = value("--node")?,
            "--capability" => args.capability = value("--capability")?,
            "--world" => args.world = Some(value("--world")?),
            "--module-hash" => args.module_hash = Some(value("--module-hash")?),
            "--release-identity" => args.release_identity = Some(value("--release-identity")?),
            "--addr" => {
                let text = value("--addr")?;
                args.addrs.push(
                    text.parse()
                        .with_context(|| format!("invalid --addr\n{USAGE}"))?,
                );
            }
            "--no-relay" => args.no_relay = true,
            "--mouse" => args.mouse = true,
            "--bell" => args.bell = true,
            _ => bail!("unknown argument\n{USAGE}"),
        }
    }
    if let Some(text) = ticket {
        anyhow::ensure!(!manual, "use only --addr or --no-relay with a ticket");
        let target = TicketTarget::decode(&text, &args.addrs).map_err(anyhow::Error::msg)?;
        // Reject capabilities beyond the shell contract before dialing.
        frames::join(&target.capability, None, None)?;
        args.node = target.node;
        args.capability = target.capability;
        args.world = Some(target.world);
        args.addrs = target.addrs;
        args.ticket = Some(target.release);
    }
    if args.node.is_empty() || args.capability.is_empty() {
        bail!("--node and --capability are required\n{USAGE}");
    }
    if args.release_identity.is_some() && args.module_hash.is_none() {
        bail!("--release-identity needs --module-hash\n{USAGE}");
    }
    Ok(args)
}

/// Bind the client endpoint the way `id world join` does: the shared
/// client keypair, a public endpoint when no direct addresses are
/// given, a relay-free one otherwise.
async fn bind(args: &Args) -> Result<(Endpoint, EndpointAddr)> {
    let node = &args.node;
    if node.len() != 64 || !node.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("`{node}` is not a node ID (expected 64 hex characters)");
    }
    let id: EndpointId = node.parse().context("parse node ID")?;
    let key = id::load_or_create_keypair(id::CLIENT_KEY_FILE)
        .await
        .context("load client keypair")?;
    let endpoint = if args.addrs.is_empty() {
        id::connectivity::public_builder(id::connectivity::RelayPolicy::from_no_relay(
            args.no_relay,
        ))
        .secret_key(key)
        .bind()
        .await?
    } else {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .secret_key(key)
            .bind()
            .await?
    };
    let addr = EndpointAddr::from_parts(id, args.addrs.iter().copied().map(TransportAddr::Ip));
    Ok((endpoint, addr))
}

/// Messages into the loop: a connection's input, tagged with which
/// connection it came from so a stale reader is ignored, or a key.
enum Message {
    Connection(u64, Input),
    Key(Input),
}

/// Read host frames into the loop until the stream ends.
fn spawn_reader(
    generation: u64,
    mut recv: RecvStream,
    messages: mpsc::Sender<Message>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let input = match read_frame(&mut recv).await {
                Ok(Some(body)) => match serde_json::from_slice::<Value>(&body) {
                    Ok(frame) => Input::Host(frame),
                    Err(_) => Input::HostClosed,
                },
                Ok(None) | Err(_) => Input::HostClosed,
            };
            let closed = input == Input::HostClosed;
            if messages
                .send(Message::Connection(generation, input))
                .await
                .is_err()
                || closed
            {
                break;
            }
        }
    })
}

/// One live connection: its send half and its reader.
struct Connection {
    send: SendStream,
    reader: tokio::task::JoinHandle<()>,
    client: iroh::endpoint::Connection,
}

impl Connection {
    fn close(self) {
        self.reader.abort();
        self.client.close(0_u32.into(), b"done");
    }
}

/// The release preflight (#19253): ask the world for its active module
/// on the session stream, verify the reply, and bind the app's join to
/// the verified release, or to none when no module is active. The join
/// that follows on the same stream is rechecked by the host.
async fn preflight_release(
    send: &mut SendStream,
    recv: &mut RecvStream,
    args: &Args,
    app: &mut App,
) -> Result<Option<VerifiedRelease>> {
    let world = args.world.as_deref();
    let query = frames::info(app.capability())?;
    write_frame(send, route_frame(&query, world).as_bytes())
        .await
        .context("send release preflight query")?;
    let body = tokio::time::timeout(PREFLIGHT_TIMEOUT, read_frame(recv))
        .await
        .context("release preflight timed out")?
        .context("read release preflight reply")?
        .context("the host closed the stream before answering the release preflight")?;
    let reply: Value = serde_json::from_slice(&body).context("decode release preflight reply")?;
    let release = if let Some(ticket) = &args.ticket {
        let name = world.context(TICKET_REFUSAL)?;
        Some(release::verify_ticket(&reply, name, ticket).context(TICKET_REFUSAL)?)
    } else {
        release::verify_module_info(&reply)?
    };
    app.set_module_identity(release.as_ref().map(|release| release.identity.clone()));
    Ok(release)
}

/// Dial, open a session stream, start its reader, and send the opening
/// frames: after the release preflight, unless the module identity was
/// pinned on the command line.
async fn open(
    endpoint: &Endpoint,
    addr: &EndpointAddr,
    args: &Args,
    app: &mut App,
    size: (u16, u16),
    generation: u64,
    messages: &mpsc::Sender<Message>,
) -> Result<Connection> {
    let client = WorldClient::connect(endpoint, addr.clone())
        .await
        .context("connect to world host")?;
    let (client, mut send, mut recv) = client.into_parts();
    let world = args.world.as_deref();
    if args.ticket.is_some() || args.module_hash.is_none() {
        let release = preflight_release(&mut send, &mut recv, args, app).await?;
        // The first connection names the publisher it verified; a
        // redial keeps the reconnect status the loop shows.
        if let (0, Some(release)) = (generation, release) {
            app.set_status(Some(format!(
                "verified release from publisher {}",
                release.publisher.get(..12).unwrap_or(&release.publisher)
            )));
        }
    }
    for frame in app.opening_frames(size.0, size.1)? {
        write_frame(&mut send, route_frame(&frame, world).as_bytes())
            .await
            .context("send opening frame")?;
    }
    let reader = spawn_reader(generation, recv, messages.clone());
    Ok(Connection {
        send,
        reader,
        client,
    })
}

async fn run(
    terminal: &mut DefaultTerminal,
    args: &Args,
    caps: TerminalCapabilities,
    endpoint: &Endpoint,
    addr: &EndpointAddr,
    messages_tx: &mpsc::Sender<Message>,
    messages: &mut mpsc::Receiver<Message>,
) -> Result<()> {
    let world = args.world.as_deref();
    let mut app = match &args.module_hash {
        Some(module_hash) => App::with_module_identity(
            &args.capability,
            ModuleIdentity {
                module_hash: module_hash.clone(),
                release_identity: args.release_identity.clone(),
            },
        ),
        None => App::new(&args.capability),
    };
    app.set_capabilities(caps);
    // A pinned module skips the preflight; otherwise every connection
    // verifies the world's current release before it joins.
    let size = terminal.size()?;
    let mut generation = 0;
    let mut connection = open(
        endpoint,
        addr,
        args,
        &mut app,
        (size.width, size.height),
        generation,
        messages_tx,
    )
    .await?;
    // Fold every frame in order, but coalesce paints when there is a
    // backlog. Flush before waiting for more input and during a flood.
    let mut pending = 0;
    loop {
        if pending >= 16 || messages.is_empty() {
            terminal.draw(|frame| app.draw(frame))?;
            pending = 0;
        }
        let Some(message) = messages.recv().await else {
            return Ok(());
        };
        pending += 1;
        let input = match message {
            Message::Connection(from, _) if from != generation => continue,
            Message::Connection(_, input) | Message::Key(input) => input,
        };
        if args.ticket.is_some()
            && let Input::Host(frame) = &input
            && (frame["type"] == "error"
                || (frame["type"] == "snapshot" && frame["snapshot"]["world_id"].as_str() != world))
        {
            connection.close();
            bail!(TICKET_REFUSAL);
        }
        let step = match app.handle(input) {
            Some(Step::Send(frame)) => {
                match write_frame(&mut connection.send, route_frame(&frame, world).as_bytes()).await
                {
                    Ok(()) => None,
                    Err(_) => app.handle(Input::HostClosed),
                }
            }
            other => other,
        };
        if app.take_pending_bell() {
            let bytes = app.capabilities().audio.bell_bytes();
            if !bytes.is_empty() {
                let mut stdout = std::io::stdout();
                let _ = stdout.write_all(bytes);
                let _ = stdout.flush();
            }
        }
        match step {
            None | Some(Step::Send(_)) => {}
            Some(Step::Quit) => {
                connection.close();
                return Ok(());
            }
            Some(Step::End(message)) => {
                connection.close();
                let message = id_tui_shell::present::escape_free(&message);
                bail!("world host refused the session: {message}");
            }
            Some(Step::Reconnect) => {
                terminal.draw(|frame| app.draw(frame))?;
                connection.close();
                generation += 1;
                let mut wait = Duration::from_secs(1);
                let mut tries = 0;
                connection = loop {
                    let size = terminal.size()?;
                    match open(
                        endpoint,
                        addr,
                        args,
                        &mut app,
                        (size.width, size.height),
                        generation,
                        messages_tx,
                    )
                    .await
                    {
                        Ok(connection) => {
                            app.set_status(Some(id_tui_shell::app::RECONNECTING.to_owned()));
                            break connection;
                        }
                        Err(error) => {
                            tries += 1;
                            if tries >= REDIAL_TRIES {
                                return Err(error.context("redial world host"));
                            }
                            app.set_status(Some(format!("reconnecting: {error}")));
                            terminal.draw(|frame| app.draw(frame))?;
                            tokio::time::sleep(wait).await;
                            wait = (wait * 2).min(REDIAL_MAX_WAIT);
                        }
                    }
                };
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    if cartridges::dispatch(machine::present)? {
        return Ok(());
    }
    let mut options = std::env::args().skip(1).peekable();
    if matches!(options.peek().map(String::as_str), Some("-h" | "--help")) {
        println!("{USAGE}\n       id-tui-shell --cartridges");
        return Ok(());
    }
    let args = match parse_args(options) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error:#}");
            std::process::exit(2);
        }
    };
    let (endpoint, addr) = bind(&args).await?;

    let caps = TerminalCapabilities::negotiate(TerminalProbe::from_env(args.mouse, args.bell), &[]);
    let mouse_enabled = caps.mouse == MouseMode::Sgr1006;

    let mut terminal = ratatui::try_init().context("open terminal")?;
    let _ = execute!(std::io::stdout(), EnableBracketedPaste);
    if mouse_enabled {
        let _ = execute!(std::io::stdout(), EnableMouseCapture);
    }

    // Apply backpressure on busy worlds instead of indefinitely queuing
    // decoded frames while the terminal is drawing or reconnecting.
    let (messages_tx, mut messages) = mpsc::channel(64);
    let keys_tx = messages_tx.clone();
    // Keys and mouse events are read on their own thread once the terminal is
    // in raw mode, and reach the loop through the same channel as host frames.
    let spawn = std::thread::Builder::new()
        .name("id-tui-shell-keys".to_owned())
        .spawn(move || {
            while let Ok(event) = event::read() {
                if let Some(key) = term::key(&event) {
                    if keys_tx
                        .blocking_send(Message::Key(Input::Key(key)))
                        .is_err()
                    {
                        break;
                    }
                } else if mouse_enabled
                    && let Some(mouse) = term::mouse(&event)
                    && keys_tx
                        .blocking_send(Message::Key(Input::Mouse(mouse)))
                        .is_err()
                {
                    break;
                }
            }
        })
        .context("spawn key reader");
    if let Err(error) = spawn {
        if mouse_enabled {
            let _ = execute!(std::io::stdout(), DisableMouseCapture);
        }
        let _ = execute!(std::io::stdout(), DisableBracketedPaste);
        ratatui::restore();
        return Err(error);
    }

    let result = run(
        &mut terminal,
        &args,
        caps,
        &endpoint,
        &addr,
        &messages_tx,
        &mut messages,
    )
    .await;
    if mouse_enabled {
        let _ = execute!(std::io::stdout(), DisableMouseCapture);
    }
    let _ = execute!(std::io::stdout(), DisableBracketedPaste);
    ratatui::restore();
    endpoint.close().await;
    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::Write;

    use super::{Args, TicketTarget, parse_args};

    // A canonical, unpadded base32 version-1 ticket fixture. The fields
    // below use synthetic IDs and a nonfunctional test capability.
    const URI: &str = concat!(
        "id://ticket/PMRHMZLSONUW63RCHIYSYITON5SGKIR2EIYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGE",
        "YTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJRGEYTCMJREIWCE53POJWGIIR2EJQXEZLO",
        "MERCYITDMFYGCYTJNRUXI6JCHIRGO5LFON2C25DFON2C233ONR4SELBCNVXWI5LMMVPWQYLTNARDUIRSGIZDEM",
        "RSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZDEMRSGIZD",
        "EMRSGIZDEIRMEJZGK3DFMFZWKX3JMRSW45DJOR4SEORCGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGM",
        "ZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZTGMZCFQRHA5LCNRUXG2DFOIRDUIRU",
        "GQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DINBUGQ2DIN",
        "BUGQ2DINBUGQ2DIIRMEJSW4ZDQN5UW45C7NBUW45DTEI5FWIRRGI3S4MBOGAXDCORUGI2DEIS5PU",
    );

    fn parse(args: &[&str]) -> anyhow::Result<Args> {
        parse_args(args.iter().map(|s| (*s).to_owned()))
    }

    /// Oracle: ticket metadata is an expectation rather than a
    /// manual pin, so every connection must verify its signed release.
    #[test]
    fn an_invitation_configures_the_world_and_keeps_preflight_enabled() {
        let args = parse(&["--ticket", URI]).unwrap();
        assert_eq!(args.node, "11".repeat(32));
        assert_eq!(args.world.as_deref(), Some("arena"));
        assert_eq!(args.capability, "guest-test-only");
        assert_eq!(args.addrs[0].to_string(), "127.0.0.1:4242");
        assert!(args.module_hash.is_none() && args.release_identity.is_none());
        let expected = args.ticket.unwrap();
        assert_eq!(expected.module_hash, "22".repeat(32));
        assert_eq!(expected.release_identity, "33".repeat(32));
        assert_eq!(expected.publisher, "44".repeat(32));
        let other = parse(&["--addr", "[::1]:42", "--ticket", URI, "--no-relay"]).unwrap();
        assert_eq!(other.addrs.len(), 1);
        assert_eq!(other.addrs[0].to_string(), "[::1]:42");
        assert!(other.no_relay);
        assert_eq!(other.ticket, Some(expected));
    }

    /// Oracle: mixing trust or identity modes fails before any dial,
    /// and parsing diagnostics never include the supplied bearer.
    #[test]
    fn ticket_and_manual_identity_inputs_cannot_be_mixed() {
        for flag in [
            "--node",
            "--world",
            "--capability",
            "--module-hash",
            "--release-identity",
            "--ticket",
        ] {
            for argv in [["--ticket", URI, flag, "x"], [flag, "x", "--ticket", URI]] {
                let err = parse(&argv).err().unwrap();
                assert!(!format!("{err:#}").contains(URI));
            }
        }
        for argv in [
            vec![URI],
            vec!["--ticket", "bad-secret"],
            vec!["--ticket-file", URI],
            vec!["--addr", URI],
        ] {
            let err = parse(&argv).err().unwrap();
            let message = format!("{err:#}");
            assert!(!message.contains(URI) && !message.contains("bad-secret"));
        }
        let args = parse(&[
            "--node",
            "node",
            "--capability",
            "guest",
            "--module-hash",
            "pin",
        ])
        .unwrap();
        assert!(args.ticket.is_none());
        assert_eq!(args.module_hash.as_deref(), Some("pin"));
    }

    /// Oracle: a file holding the QR payload plus a newline is equivalent
    /// to the URI. An overlong file cannot be silently truncated.
    #[test]
    fn ticket_file_is_bounded_and_reads_the_same_payload() {
        let path = std::env::temp_dir().join(format!("id-tui-ticket-{}", std::process::id()));
        let mut file = std::fs::File::create_new(&path).unwrap();
        writeln!(file, "{URI}").unwrap();
        let argv = ["--ticket-file", path.to_str().unwrap()];
        let parsed = parse(&argv);
        file.write_all(&vec![b' '; TicketTarget::MAX_TEXT_BYTES])
            .unwrap();
        drop(file);
        let rejected = parse(&argv);
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            parsed.unwrap().ticket,
            parse(&["--ticket", URI]).unwrap().ticket
        );
        assert!(rejected.is_err());
    }

    #[test]
    fn mouse_and_bell_flags_parse_for_manual_and_ticket_sessions() {
        let manual = parse(&[
            "--node",
            "node",
            "--capability",
            "guest",
            "--mouse",
            "--bell",
        ])
        .unwrap();
        assert!(manual.mouse);
        assert!(manual.bell);

        let ticketed = parse(&["--ticket", URI, "--mouse", "--bell"]).unwrap();
        assert!(ticketed.mouse);
        assert!(ticketed.bell);
    }
}
