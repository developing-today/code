//! Private two-node loopback driver. Each editor owns its own signing key,
//! redb file and independent verified fold. Only the test driver can request
//! signing through stdin. The network host only sees signed operations.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::{
    Router,
    extract::ws::{WebSocket, WebSocketUpgrade},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse as _, Response},
    routing::get,
};
use id_web::graph::carrier::{
    ALPN,
    session::{SessionCarrier, control_upgrade},
    websocket_upgrade,
};
use id_web::graph::directory::Target;
use id_web::graph::presence::{GossipGrant, GossipPeer};
use iroh::endpoint::{Endpoint, RelayMode, presets};
use iroh::{EndpointAddr, TransportAddr};
use iroh::{address_lookup::MemoryLookup, protocol::Router as PeerRouter};
use iroh_gossip::net::{GOSSIP_ALPN, Gossip};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::*;

#[path = "distinct.rs"]
pub(super) mod distinct;

const WAIT: Duration = Duration::from_secs(20);

struct Node {
    signer: SigningKey,
    log: Arc<DocumentLog>,
    replica: GraphDocument,
    endpoint: Option<Endpoint>,
}

impl Node {
    async fn create(root: &Path, policy: &Arc<Policy>, seed: u8, peer: bool) -> Result<Self> {
        let mut node = Self::replica(root.join(format!("node-{seed}.redb")), policy, key(seed))?;
        if peer {
            node.endpoint = Some(endpoint(seed).await?);
        }
        Ok(node)
    }

    fn replica(path: PathBuf, policy: &Arc<Policy>, signer: SigningKey) -> Result<Self> {
        let log = Arc::new(DocumentLog::open(path)?);
        GraphDocument::create(
            Arc::clone(&log),
            policy.clone(),
            policy.descriptor.clone(),
            &policy.initial,
        )?;
        let replica = open(&log, policy)?;
        Ok(Self {
            signer,
            log,
            replica,
            endpoint: None,
        })
    }

    fn verify(&self, batch: &Batch, signed: &SignedBatch) -> bool {
        // Never query the host log to attest a replica edit. Verify the
        // projection before advancing this editor's own chains and PM state.
        signed
            .decode()
            .is_ok_and(|(decoded, _, _)| &decoded == batch)
            && self
                .replica
                .accept(signed)
                .is_ok_and(|accepted| &accepted == batch)
    }
}

async fn endpoint(seed: u8) -> Result<Endpoint> {
    Ok(Endpoint::builder(presets::Minimal)
        .secret_key(iroh::SecretKey::from_bytes(&[seed; 32]))
        .clear_ip_transports()
        .bind_addr((Ipv4Addr::LOCALHOST, 0))?
        .alpns(vec![ALPN.to_vec()])
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await?)
}

async fn link(
    host: &Endpoint,
    node: &Endpoint,
    target: &Target,
    viewer: [u8; 32],
) -> Result<(SessionCarrier, SessionCarrier)> {
    let pin = *host.id().as_bytes();
    ensure!(target.host == pin && node.id().as_bytes() == &viewer);
    let mut address = EndpointAddr::from(host.id());
    for socket in host.bound_sockets().iter() {
        address.addrs.insert(TransportAddr::Ip(*socket));
    }
    let accept = async {
        let connection = host.accept().await.context("host stopped")?.await?;
        SessionCarrier::accept(connection, target, pin, viewer, move |key| key == viewer).await
    };
    let connect = SessionCarrier::connect(node, address, target, move |key| key == pin);
    tokio::try_join!(accept, connect)
}

struct Ticket {
    origin: String,
    used: AtomicBool,
    control: bool,
    tx: mpsc::Sender<(bool, WebSocket)>,
}

impl Ticket {
    async fn upgrade(self: Arc<Self>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
        if headers.get("origin").and_then(|v| v.to_str().ok()) != Some(self.origin.as_str())
            || self.used.swap(true, Ordering::SeqCst)
        {
            return StatusCode::FORBIDDEN.into_response();
        }
        let upgrade = if self.control {
            control_upgrade(upgrade)
        } else {
            websocket_upgrade(upgrade)
        };
        upgrade.on_upgrade(move |socket| async move {
            let _ = self.tx.send((self.control, socket)).await;
        })
    }
}

enum Channel {
    Local(Arc<GraphDocument>),
    Pair(
        Arc<GraphDocument>,
        SessionCarrier,
        SessionCarrier,
        Arc<GossipPeer>,
    ),
    Guest(SessionCarrier),
}

// Each connection gets a fresh listener and two independent single-use
// capability URLs. The embedder passes them to the authorized context only.
async fn connect(
    viewer: [u8; 32],
    target: Target,
    origin: &str,
    channel: Channel,
) -> Result<JoinHandle<Result<()>>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let (tx, mut rx) = mpsc::channel(2);
    let mut app = Router::new();
    let mut endpoints = Vec::new();
    for control in [false, true] {
        let mut random = [0; 32];
        rand::fill(&mut random);
        let path = format!("/{}", hex_encode(&random));
        let ticket = Arc::new(Ticket {
            origin: origin.to_owned(),
            control,
            tx: tx.clone(),
            used: AtomicBool::new(false),
        });
        app = app.route(
            &path,
            get(move |headers: HeaderMap, upgrade: WebSocketUpgrade| {
                Arc::clone(&ticket).upgrade(headers, upgrade)
            }),
        );
        endpoints.push(format!("ws://{address}{path}"));
    }
    reply(&json!({
        "data":endpoints[0], "control":endpoints[1],
        "presence":!matches!(&channel, Channel::Guest(_)),
        "target":{"doc":target.doc, "host":hex_encode(&target.host),
            "session":target.session, "head":target.head},
    }))?;
    Ok(tokio::spawn(async move {
        let mut server = std::pin::pin!(async move { axum::serve(listener, app).await });
        let sockets = async {
            let (a, first) = rx.recv().await.context("first socket")?;
            let (b, second) = rx.recv().await.context("second socket")?;
            ensure!(a != b, "duplicate socket");
            Ok::<_, anyhow::Error>(if a { (second, first) } else { (first, second) })
        };
        let (data, control) = tokio::select! {
            result = &mut server => { result?; bail!("listener stopped"); },
            pair = timeout(WAIT, sockets) => pair??,
        };
        match channel {
            Channel::Guest(client) => client.bridge(data, control, viewer).await,
            Channel::Pair(document, host, client, presence) => tokio::select! {
                result = host.serve(&document) => result,
                result = client.bridge_with_presence(data, control, viewer, Some(presence)) => result,
            },
            Channel::Local(document) => {
                let session = SessionCarrier::websocket(
                    data,
                    control,
                    &target,
                    target.host,
                    viewer,
                    move |identity| identity == viewer,
                )?;
                session.serve(&document).await
            }
        }
    }))
}

fn resolve(
    document: &GraphDocument,
    session: &Session,
    viewer: [u8; 32],
    directory: &mut Directory,
    serial: u64,
    carrier: Carrier,
) -> Result<Target> {
    let host = ed25519_dalek::SigningKey::from_bytes(&[91; 32]);
    let pin = host.verifying_key().to_bytes();
    let view = document.subscribe(viewer)?.0;
    let head = view
        .through
        .as_ref()
        .map_or(&session.initial_head, |tip| &tip.operation);
    let hint = SignedHint::issue(&host, session, head, &graph(b"roster"), serial, 100, 1_000)?;
    directory.ingest(&session.doc, pin, &hint.wire()?, 110)?;
    let observed = document.subscribe(viewer)?.0;
    let observed = observed
        .through
        .as_ref()
        .map_or(&session.initial_head, |tip| &tip.operation);
    let Lookup::Found(target) = directory.lookup(
        &session.doc,
        pin,
        Some((&session.session, observed)),
        110,
        Membership::Member,
        carrier,
    ) else {
        bail!("verified session not found");
    };
    Ok(target)
}

// Dedicated endpoints keep the gossip-only network separate from the
// point-to-point edit carrier. Both networks pin the same editor keys.
async fn presence_pair(
    document: &Arc<GraphDocument>,
    members: &[[u8; 32]; 2],
) -> Result<([Arc<GossipPeer>; 2], [PeerRouter; 2])> {
    let grant = GossipGrant::rotate(document, members, rand::random())?;
    let lookup = MemoryLookup::new();
    let endpoint = |seed: u8| {
        Ok::<_, anyhow::Error>(
            Endpoint::builder(presets::Minimal)
                .secret_key(iroh::SecretKey::from_bytes(&[seed; 32]))
                .clear_ip_transports()
                .bind_addr((Ipv4Addr::LOCALHOST, 0))?
                .address_lookup(lookup.clone())
                .relay_mode(RelayMode::Disabled),
        )
    };
    let left = endpoint(92)?.bind().await?;
    let right = endpoint(93)?.bind().await?;
    lookup.add_endpoint_info(left.addr());
    lookup.add_endpoint_info(right.addr());
    let route = |node: &Endpoint| {
        let gossip = Gossip::builder().spawn(node.clone());
        let router = PeerRouter::builder(node.clone())
            .accept(GOSSIP_ALPN, gossip.clone())
            .spawn();
        (gossip, router)
    };
    let (a, ra) = route(&left);
    let (b, rb) = route(&right);
    let (first, second) = tokio::try_join!(
        GossipPeer::join(Arc::clone(&grant), &a, &left),
        GossipPeer::join(grant, &b, &right),
    )?;
    Ok(([Arc::new(first), Arc::new(second)], [ra, rb]))
}

pub(super) async fn run(
    mut input: impl io::BufRead,
    root: &Path,
    policy: Arc<Policy>,
    document: GraphDocument,
    log: Arc<DocumentLog>,
    origin: String,
    peer: bool,
) -> Result<()> {
    let addr: SocketAddr = origin
        .strip_prefix("http://")
        .context("loopback origin")?
        .parse()?;
    ensure!(
        addr.ip() == Ipv4Addr::LOCALHOST && addr.port() != 0,
        "invalid loopback origin"
    );
    let document = Arc::new(document);
    let mut tasks = Vec::new();
    let mut directory = Directory::default();
    let nodes = [
        Node::create(root, &policy, 92, peer).await?,
        Node::create(root, &policy, 93, peer).await?,
    ];
    let presence = if peer {
        Some(presence_pair(&document, &policy.members).await?)
    } else {
        None
    };
    let authority = if peer {
        Some(endpoint(91).await?)
    } else {
        None
    };
    let carrier = if peer {
        Carrier::Iroh
    } else {
        Carrier::WebSocket
    };
    let mut serial = 0;
    while let Some(command) = request::<Request>(&mut input)? {
        match command {
            Request::Connect { sender, stale } => {
                let viewer = policy.member(sender)?;
                serial += 1;
                ensure!(serial <= 32, "too many fixture connections");
                let mut target = resolve(
                    &document,
                    &policy.session,
                    viewer,
                    &mut directory,
                    serial,
                    carrier,
                )?;
                // Simulate a previously valid hint surviving a host commit.
                if stale {
                    target.head = "ff".repeat(32);
                }
                let channel = if let Some(host) = &authority {
                    let node = nodes[sender].endpoint.as_ref().context("missing peer")?;
                    let (local, client) =
                        timeout(WAIT, link(host, node, &target, viewer)).await??;
                    let peers = &presence.as_ref().context("missing presence")?.0;
                    Channel::Pair(
                        Arc::clone(&document),
                        local,
                        client,
                        Arc::clone(&peers[sender]),
                    )
                } else {
                    Channel::Local(Arc::clone(&document))
                };
                tasks.push(connect(viewer, target, &origin, channel).await?);
            }
            Request::Sign { sender, frame } => {
                let node = nodes.get(sender).context("unknown signer")?;
                let signed =
                    node.log
                        .sign(&policy.session, &node.signer, &policy.authority, &frame)?;
                reply(&json!({"header":signed.header}))?;
            }
            Request::Verify {
                sender,
                batch,
                frame,
                header,
            } => {
                let node = nodes.get(sender).context("unknown verifier")?;
                let valid = node.verify(&batch, &SignedBatch { frame, header });
                reply(&json!({"valid":valid}))?;
            }
            Request::Restart => {
                let before = document.subscribe(policy.members[0])?.0;
                document.end_session(EndReason::HostLost)?;
                for handle in tasks {
                    // Offline editors may already have closed either half.
                    let _closed_or_disconnected = timeout(WAIT, handle).await??;
                }
                for (node, member) in nodes.iter().zip(policy.members) {
                    let replica = node.replica.subscribe(member)?.0;
                    ensure!(
                        replica.pm == before.pm
                            && replica.through == before.through
                            && replica.version == before.version,
                        "editor log diverged from host"
                    );
                }
                if let Some((peers, routers)) = presence {
                    drop(peers);
                    for router in routers {
                        router.shutdown().await?;
                    }
                }
                // The fixture still holds the historical host key after the
                // live sockets end. Reject missing readers or a wrong prefix.
                let roster = document.closed_participants()?;
                let signer = ed25519_dalek::SigningKey::from_bytes(&[91; 32]);
                let close = id_store::collab_graph::SessionClose {
                    participants: &roster,
                    opened_at: 100,
                    closed_at: 200,
                    ceiling: "private",
                    expected_through: before.through.as_ref(),
                    expected_head: None,
                };
                let admitted = |session: &Session, class: &str, participants: &[[u8; 32]]| {
                    session == &policy.session
                        && class == policy.descriptor.classification
                        && session.host == hex_encode(signer.verifying_key().as_bytes())
                        && participants.len() == policy.members.len()
                        && policy
                            .members
                            .iter()
                            .all(|member| participants.contains(member))
                };
                let summary = document.record_session_close(&signer, close, admitted)?;
                ensure!(document.record_session_close(&signer, close, admitted)? == summary);
                ensure!(
                    summary
                        .record
                        .op_log
                        .as_ref()
                        .map_or(0, |range| range.count)
                        == before.through.as_ref().map_or(0, |tip| tip.sequence + 1)
                );
                drop(document);
                drop(log);
                let recovered = Arc::new(DocumentLog::open_existing(root.join("document.redb"))?);
                ensure!(
                    recovered
                        .session_close(&policy.session, "private")?
                        .as_ref()
                        == Some(&summary)
                );
                let entries = recovered.session_changelog(&policy.session.doc, "private")?;
                ensure!(
                    entries.len() == 1
                        && id_store::talk_page::verify_chain(
                            summary.entry.signed().object_id(),
                            None,
                            &entries,
                        )? == Some(summary.entry.checkpoint()?)
                );
                ensure!(
                    open(&recovered, &policy).is_err(),
                    "closed session admitted"
                );
                let host: Arc<dyn GraphHost> = policy.clone();
                let view = GraphDocument::replay_closed(
                    Arc::clone(&recovered),
                    host,
                    policy.session.clone(),
                    &policy.descriptor.origin,
                    "private",
                    policy.members[1],
                )?;
                ensure!(
                    before.pm == view.pm
                        && before.through == view.through
                        && before.version == view.version,
                    "durable replay diverged"
                );
                if let Some(host) = authority {
                    host.close().await;
                }
                return reply(
                    &json!({"pm":view.pm, "version":view.version, "through":view.through}),
                );
            }
            _ => bail!("command not admitted in socket mode"),
        }
    }
    bail!("missing host-loss replay")
}
