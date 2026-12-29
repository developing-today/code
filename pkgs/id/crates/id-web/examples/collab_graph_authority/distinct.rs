//! Opt-in Fleet acceptance (#34280). A second, authenticated QUIC protocol
//! coordinates the two local test drivers. Only SessionCarrier moves edits.
//! A dedicated minimal endpoint has no IP transport or address publisher.

use super::*;
use id_core::connectivity::{await_home_relay, build_custom_relay_map};
use id_web::graph::carrier::{OPERATOR_RELAY, operator_address};
use iroh::endpoint::Connection;
use std::time::{SystemTime, UNIX_EPOCH};

const PROOF: &[u8] = b"/id-collab/fixture/1";
const DEADLINE: Duration = Duration::from_secs(90);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Keys {
    // These bytes arrive only on local stdin, never on the wire or argv.
    signer: [u8; 32],
    authority: Option<[u8; 32]>,
    remote: [u8; 32],
    host: [u8; 32],
}

impl Keys {
    pub(crate) fn members(&self, opening: &Value) -> Result<[[u8; 32]; 2]> {
        let local = *SigningKey::from_bytes(&self.signer)
            .verifying_key()
            .as_bytes();
        ensure!(
            opening["host"] == hex_encode(&self.host),
            "wrong pinned host"
        );
        ensure!(
            local != self.remote && ![local, self.remote].contains(&self.host),
            "duplicate identity"
        );
        if let Some(seed) = self.authority {
            ensure!(iroh::SecretKey::from_bytes(&seed).public().as_bytes() == &self.host);
            Ok([local, self.remote])
        } else {
            Ok([self.remote, local])
        }
    }

    fn local(&self) -> usize {
        usize::from(self.authority.is_none())
    }

    async fn endpoint(&self) -> Result<Endpoint> {
        let map = build_custom_relay_map(&[OPERATOR_RELAY.to_owned()])?;
        let endpoint = Endpoint::builder(presets::Minimal)
            .secret_key(iroh::SecretKey::from_bytes(
                self.authority.as_ref().unwrap_or(&self.signer),
            ))
            .clear_ip_transports()
            .relay_mode(RelayMode::Custom(map))
            .alpns(vec![PROOF.to_vec(), ALPN.to_vec()])
            .bind()
            .await?;
        await_home_relay(&endpoint, WAIT).await?;
        operator_address(&endpoint, self.remote)?;
        Ok(endpoint)
    }
}

fn now() -> Result<u64> {
    Ok(u64::try_from(
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
    )?)
}

fn machine() -> Result<[u8; 32]> {
    // Distinct processes or containers on the same Linux boot must fail.
    let boot = std::fs::read("/proc/sys/kernel/random/boot_id")?;
    ensure!(boot.len() >= 36, "missing kernel boot ID");
    Ok(*Hash::digest(boot).as_bytes())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Position {
    stage: u8,
    machine: [u8; 32],
    state: [u8; 32],
    head: String,
}

impl Position {
    fn new(stage: u8, view: &id_web::graph::View, session: &Session) -> Result<Self> {
        let state = serde_json::to_vec(&(
            &session.doc,
            &session.session,
            &view.pm,
            view.version,
            &view.through,
        ))?;
        Ok(Self {
            stage,
            machine: machine()?,
            state: *Hash::digest(state).as_bytes(),
            head: view
                .through
                .as_ref()
                .map_or(&session.initial_head, |tip| &tip.operation)
                .clone(),
        })
    }

    fn check(&self, other: &Self) -> Result<()> {
        ensure!(
            self.machine != other.machine,
            "two distinct machine boots required"
        );
        ensure!(self.stage == other.stage, "wrong rendezvous");
        // At the rejoin barrier the guest is deliberately two edits behind.
        ensure!(
            (self.state == other.state) == (self.stage != 2),
            "unexpected replica state"
        );
        Ok(())
    }
}

async fn incoming(node: &Endpoint, viewer: [u8; 32], protocol: &[u8]) -> Result<Connection> {
    let connection = node.accept().await.context("endpoint closed")?.await?;
    ensure!(
        connection.remote_id().as_bytes() == &viewer && connection.alpn() == protocol,
        "unexpected fixture participant"
    );
    Ok(connection)
}

fn hint(seed: &[u8; 32], session: &Session, head: &str, serial: u64) -> Result<Vec<u8>> {
    let clock = now()?;
    SignedHint::issue(
        &ed25519_dalek::SigningKey::from_bytes(seed),
        session,
        head,
        &graph(b"roster"),
        serial,
        clock.saturating_sub(20_000),
        clock + 70_000,
    )?
    .wire()
}

fn lookup(
    directory: &mut Directory,
    policy: &Policy,
    pin: [u8; 32],
    evidence: &[u8],
    observed: &str,
    carrier: Carrier,
) -> Result<Target> {
    let session = &policy.session;
    directory.ingest(&session.doc, pin, evidence, now()?)?;
    let Lookup::Found(target) = directory.lookup(
        &session.doc,
        pin,
        Some((&session.session, observed)),
        now()?,
        Membership::Member,
        carrier,
    ) else {
        bail!("unverified route");
    };
    Ok(target)
}

struct Remote {
    keys: Keys,
    endpoint: Endpoint,
    directory: Directory,
    next: u8,
    pending: Option<(Target, SessionCarrier)>,
}

impl Remote {
    async fn barrier(
        &mut self,
        stage: u8,
        document: &Arc<GraphDocument>,
        node: &Node,
        policy: &Policy,
    ) -> Result<Option<JoinHandle<Result<()>>>> {
        ensure!(
            stage == self.next && stage < 4 && self.pending.is_none(),
            "unexpected barrier"
        );
        self.next += 1;
        let anchor = self.keys.host;
        let guest = policy.members[1];
        let local = policy.members[self.keys.local()];
        let replica = node.replica.subscribe(local)?.0;
        let position = Position::new(stage, &replica, &policy.session)?;
        let join = matches!(stage, 0 | 2);
        if let Some(seed) = self.keys.authority {
            let connection = incoming(&self.endpoint, guest, PROOF).await?;
            let (mut tx, mut rx) = connection.accept_bi().await?;
            let remote: Position = serde_json::from_slice(&rx.read_to_end(1024).await?)?;
            position.check(&remote)?;
            let observed = document.subscribe(guest)?.0;
            ensure!(replica.through == observed.through && replica.pm == observed.pm);
            let evidence = hint(&seed, &policy.session, &position.head, u64::from(stage) + 2)?;
            let target = lookup(
                &mut self.directory,
                policy,
                anchor,
                &evidence,
                &position.head,
                Carrier::Iroh,
            )?;
            tx.write_all(&serde_json::to_vec(&(position, evidence))?)
                .await?;
            tx.finish()?;
            ensure!(tx.stopped().await?.is_none(), "peer abandoned rendezvous");
            if join {
                let conn = incoming(&self.endpoint, guest, ALPN).await?;
                let carrier =
                    SessionCarrier::accept(conn, &target, anchor, guest, move |id| id == guest)
                        .await?;
                let document = Arc::clone(document);
                return Ok(Some(tokio::spawn(
                    async move { carrier.serve(&document).await },
                )));
            }
        } else {
            let address = operator_address(&self.endpoint, anchor)?;
            let connection = self.endpoint.connect(address, PROOF).await?;
            ensure!(connection.remote_id().as_bytes() == &anchor);
            let (mut tx, mut rx) = connection.open_bi().await?;
            tx.write_all(&serde_json::to_vec(&position)?).await?;
            tx.finish()?;
            let (remote, evidence): (Position, Vec<u8>) =
                serde_json::from_slice(&rx.read_to_end(12 * 1024).await?)?;
            position.check(&remote)?;
            let target = lookup(
                &mut self.directory,
                policy,
                anchor,
                &evidence,
                &remote.head,
                Carrier::Iroh,
            )?;
            if join {
                let carrier =
                    SessionCarrier::connect_operator(&self.endpoint, &target, move |id| {
                        id == anchor
                    })
                    .await?;
                self.pending = Some((target, carrier));
            }
        }
        Ok(None)
    }
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Driver {
    Barrier { sync: u8 },
    Local(Request),
}

pub(crate) async fn run(
    mut input: impl io::BufRead,
    root: &Path,
    policy: Arc<Policy>,
    document: GraphDocument,
    log: Arc<DocumentLog>,
    origin: String,
    keys: Keys,
) -> Result<()> {
    let address: SocketAddr = origin
        .strip_prefix("http://")
        .context("local origin")?
        .parse()?;
    ensure!(address.ip() == Ipv4Addr::LOCALHOST && address.port() != 0);
    let sender = keys.local();
    let viewer = policy.member(sender)?;
    let document = Arc::new(document);
    let node = Node::replica(
        root.join("editor.redb"),
        &policy,
        SigningKey::from_bytes(&keys.signer),
    )?;
    let endpoint = keys.endpoint().await?;
    let mut remote = Remote {
        keys,
        endpoint,
        directory: Directory::default(),
        pending: None,
        next: 0,
    };
    let mut tasks = Vec::new();
    while let Some(command) = request::<Driver>(&mut input)? {
        match command {
            Driver::Barrier { sync } => {
                if let Some(task) =
                    timeout(DEADLINE, remote.barrier(sync, &document, &node, &policy)).await??
                {
                    tasks.push(task);
                }
                reply(&json!({"stage":sync}))?;
            }
            Driver::Local(Request::Connect {
                sender: index,
                stale: false,
            }) if index == sender => {
                let (target, channel) = if let Some(seed) = remote.keys.authority {
                    ensure!(tasks.is_empty(), "duplicate local editor");
                    let head = &policy.session.initial_head;
                    let bytes = hint(&seed, &policy.session, head, 1)?;
                    let target = lookup(
                        &mut remote.directory,
                        &policy,
                        remote.keys.host,
                        &bytes,
                        head,
                        Carrier::WebSocket,
                    )?;
                    (target, Channel::Local(Arc::clone(&document)))
                } else {
                    let (target, client) =
                        remote.pending.take().context("missing pinned session")?;
                    (target, Channel::Guest(client))
                };
                tasks.push(connect(viewer, target, &origin, channel).await?);
            }
            Driver::Local(Request::Sign {
                sender: index,
                frame,
            }) if index == sender => {
                let signed =
                    node.log
                        .sign(&policy.session, &node.signer, &policy.authority, &frame)?;
                reply(&json!({"header":signed.header}))?;
            }
            Driver::Local(Request::Verify {
                sender: index,
                batch,
                frame,
                header,
            }) if index == sender => {
                let valid = node.verify(&batch, &SignedBatch { frame, header });
                reply(&json!({"valid":valid}))?;
            }
            Driver::Local(Request::Restart) if remote.next == 4 => {
                let view = node.replica.subscribe(viewer)?.0;
                ensure!(view.version == 4);
                document.end_session(EndReason::HostLost)?;
                remote.endpoint.close().await;
                for task in tasks {
                    let _already_closed = timeout(WAIT, task).await??;
                }
                drop(document);
                drop(log);
                drop(node);
                let file = if sender == 0 {
                    "document.redb"
                } else {
                    "editor.redb"
                };
                let reopened = Arc::new(DocumentLog::open_existing(root.join(file))?);
                let restored = open(&reopened, &policy)?;
                let replay = restored.subscribe(viewer)?.0;
                ensure!(
                    replay.pm == view.pm
                        && replay.through == view.through
                        && replay.version == view.version
                );
                return reply(
                    &json!({"pm":replay.pm, "through":replay.through, "version":replay.version}),
                );
            }
            _ => bail!("command not admitted for this editor"),
        }
    }
    bail!("incomplete two-machine proof")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Oracle: two processes on one boot never prove distinct machines.
    // Normal barriers must agree, but a real offline rejoin starts behind.
    #[test]
    fn stages_require_distinct_boots_and_the_expected_state() {
        let mut host = Position {
            stage: 0,
            machine: [1; 32],
            state: [2; 32],
            head: "a".into(),
        };
        let mut guest = Position {
            stage: 0,
            machine: [1; 32],
            state: [2; 32],
            head: "a".into(),
        };
        assert!(host.check(&guest).is_err());
        guest.machine = [3; 32];
        assert!(host.check(&guest).is_ok());
        host.stage = 2;
        assert!(host.check(&guest).is_err());
        guest.stage = 2;
        assert!(host.check(&guest).is_err());
        host.state = [4; 32];
        assert!(host.check(&guest).is_ok());
        host.stage = 3;
        guest.stage = 3;
        assert!(host.check(&guest).is_err());
    }
}
