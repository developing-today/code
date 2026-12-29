//! Real loopback WebSockets and iroh. Oracle: only the authorized signed
//! current document suffix is observable. A live commit, a missing-ack
//! resume and a durable cold fold must all name identical operations.

use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use axum::{
    Router,
    extract::ws::{WebSocket, WebSocketUpgrade},
    routing::get,
};
use futures::{SinkExt as _, StreamExt as _};
use id_core::hex::hex_encode;
use iroh::endpoint::{Endpoint, RelayMode, presets};
use iroh::{EndpointAddr, TransportAddr};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message as Frame,
};

use super::*;
use crate::graph::carrier::session::{SessionCarrier, control_upgrade};
use crate::graph::carrier::{ALPN, websocket_upgrade};
use crate::graph::catchup::EndReason;
use crate::graph::directory::{Carrier, Target};

type Client = WebSocketStream<MaybeTlsStream<TcpStream>>;
const LIMIT: Duration = Duration::from_secs(30);

struct Member {
    editor: Policy,
    peer: [u8; 32],
    host: String,
}

impl GraphHost for Member {
    fn authorize(&self, d: &Descriptor, access: Access<'_>) -> bool {
        match access {
            Access::Open(s, first, _) => s.host == self.host && first.head == d.origin,
            Access::Read(_, viewer) => *viewer == self.peer && self.editor.live.load(SeqCst),
            other => self.editor.authorize(d, other),
        }
    }

    fn canonical(&self, d: &Descriptor, pm: &Value) -> Result<Value> {
        self.editor.canonical(d, pm)
    }

    fn fold(&self, d: &Descriptor, pm: &Value, version: u64, frame: &[u8]) -> Result<Value> {
        self.editor.fold(d, pm, version, frame)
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

async fn socket(control: bool) -> Result<(Client, WebSocket)> {
    let (tx, rx) = oneshot::channel();
    let tx = Arc::new(tokio::sync::Mutex::new(Some(tx)));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let address = listener.local_addr()?;
    let router = Router::new().route(
        "/",
        get(move |upgrade: WebSocketUpgrade| {
            let tx = Arc::clone(&tx);
            async move {
                let upgrade = if control {
                    control_upgrade(upgrade)
                } else {
                    websocket_upgrade(upgrade)
                };
                upgrade.on_upgrade(move |socket| async move {
                    if let Some(sender) = tx.lock().await.take() {
                        let _ = sender.send(socket);
                    }
                })
            }
        }),
    );
    let task = tokio::spawn(async move { axum::serve(listener, router).await });
    let (client, _) = connect_async(format!("ws://{address}/")).await?;
    let server = rx.await?;
    task.abort();
    Ok((client, server))
}

struct Pair {
    data: Client,
    control: Client,
    host: tokio::task::JoinHandle<Result<()>>,
    bridge: Option<tokio::task::JoinHandle<Result<()>>>,
}

impl Pair {
    async fn connect(
        document: &Arc<GraphDocument>,
        host: &Endpoint,
        peer: &Endpoint,
        target: &Target,
    ) -> Result<Self> {
        let ((data, steps), (control, proofs)) = tokio::try_join!(socket(false), socket(true))?;
        let pin = *host.id().as_bytes();
        let viewer = *peer.id().as_bytes();
        let (session, bridge) = match target.carrier {
            Carrier::WebSocket => (
                SessionCarrier::websocket(steps, proofs, target, pin, viewer, move |id| {
                    id == viewer
                })?,
                None,
            ),
            Carrier::Iroh => {
                let mut address = EndpointAddr::from(host.id());
                for socket in host.bound_sockets().iter() {
                    address.addrs.insert(TransportAddr::Ip(*socket));
                }
                let accept = async {
                    let connection = host.accept().await.context("host stopped")?.await?;
                    SessionCarrier::accept(connection, target, pin, viewer, move |id| id == viewer)
                        .await
                };
                let dial = SessionCarrier::connect(peer, address, target, move |id| id == pin);
                let (session, client) = tokio::try_join!(accept, dial)?;
                let bridge = tokio::spawn(client.bridge(steps, proofs, viewer));
                (session, Some(bridge))
            }
        };
        let doc = Arc::clone(document);
        let host = tokio::spawn(async move { session.serve(&doc).await });
        Ok(Self {
            data,
            control,
            host,
            bridge,
        })
    }

    async fn send(&mut self, value: Value) -> Result<()> {
        self.control
            .send(Frame::Text(value.to_string().into()))
            .await?;
        Ok(())
    }

    async fn reply(&mut self) -> Result<Value> {
        let Some(Ok(Frame::Text(value))) = self.control.next().await else {
            bail!("closed before control response");
        };
        Ok(serde_json::from_str(&value)?)
    }

    async fn join(&mut self, snapshot: &Snapshot) -> Result<()> {
        self.send(json!({"type":"join","resume":{"snapshot":snapshot,"through":null}}))
            .await
    }

    async fn page(&mut self) -> Result<Value> {
        self.send(json!({"type":"page"})).await?;
        let value = self.reply().await?;
        ensure!(value["type"] == "page" && value.get("page").is_some());
        Ok(value["page"].clone())
    }

    async fn propose(&mut self, signed: &SignedBatch) -> Result<()> {
        self.send(json!({"type":"reserve","header":signed.header}))
            .await?;
        assert_eq!(self.reply().await?, json!({"type":"reserved"}));
        self.data
            .send(Frame::Binary(signed.frame.clone().into()))
            .await?;
        Ok(())
    }

    async fn stopped(self) -> Result<()> {
        let Self {
            data,
            control,
            host,
            bridge,
        } = self;
        drop((data, control));
        let _closed_or_disconnected = host.await?;
        if let Some(bridge) = bridge {
            let _closed_or_disconnected = bridge.await?;
        }
        Ok(())
    }
}

async fn exercise(carrier: Carrier) -> Result<()> {
    let host = endpoint(4).await?;
    let peer = endpoint(10).await?;
    let member = Arc::new(Member {
        editor: Policy::new(None),
        peer: *peer.id().as_bytes(),
        host: hex_encode(host.id().as_bytes()),
    });
    let dir = tempfile::tempdir()?;
    let log = Arc::new(DocumentLog::open(dir.path().join("session.redb"))?);
    let d = Descriptor::new(
        &hex(1),
        "namespace",
        &graph(2),
        "rich",
        &graph(3),
        "private",
    )?;
    let s = Session {
        doc: d.id()?,
        session: "two-nodes".to_owned(),
        host: member.host.clone(),
        initial_head: d.origin.clone(),
        initial_version: 0,
    };
    let origin = GraphDocument::create(Arc::clone(&log), member.clone(), d, &initial("rich"))?;
    let open = || {
        GraphDocument::open(
            Arc::clone(&log),
            member.clone(),
            s.clone(),
            &origin.head,
            "private",
        )
    };
    let doc = Arc::new(open()?);
    let mut target = Target {
        carrier,
        host: *host.id().as_bytes(),
        doc: s.doc.clone(),
        session: s.session.clone(),
        head: s.initial_head.clone(),
        roster: graph(5),
    };
    let mut pair = Pair::connect(&doc, &host, &peer, &target).await?;
    pair.join(&origin).await?;
    let start = pair.reply().await?;
    assert_eq!(start["type"], "start");
    assert_eq!(start["start"]["start"], 0);
    assert_eq!(start["target"]["doc"], s.doc);
    assert_eq!(pair.page().await?, Value::Null);
    // An authorized second author is not the principal of this transport.
    let first = insert(0, 6, "!")?;
    pair.propose(&log.sign(&s, &key(11), &graph(5), &first)?)
        .await?;
    assert!(pair.reply().await.is_err());
    pair.stopped().await?;
    assert!(log.batches(&s, "private")?.is_empty());

    let mut pair = Pair::connect(&doc, &host, &peer, &target).await?;
    pair.join(&origin).await?;
    assert_eq!(pair.reply().await?["start"]["end"], 0);
    assert_eq!(pair.page().await?, Value::Null);
    let signed = log.sign(&s, &key(10), &graph(5), &first)?;
    pair.propose(&signed).await?;
    let proof = pair.reply().await?;
    let (batch, _, _) = signed.decode()?;
    assert_eq!(
        proof,
        json!({"type":"evidence","batch":batch,"header":signed.header})
    );
    // Lose the binary echo before applying the committed prefix.
    pair.stopped().await?;
    let mut stale = Pair::connect(&doc, &host, &peer, &target).await?;
    stale.join(&origin).await?;
    assert!(stale.reply().await.is_err());
    stale.stopped().await?;
    target.head.clone_from(&batch.operation);
    let mut resumed = Pair::connect(&doc, &host, &peer, &target).await?;
    resumed.join(&origin).await?;
    assert_eq!(resumed.reply().await?["start"]["end"], 1);
    let page = resumed.page().await?;
    assert_eq!(
        page,
        json!({
            "start":0, "end":1, "batches":[{"batch":batch,"signed":signed}],
        })
    );
    assert_eq!(resumed.page().await?, Value::Null);
    // Both authors sign at the same base. The remote commit overtakes our
    // proposal while in flight. Its receipt must remain on the stream and
    // a fresh signature on the rebased prefix must still be accepted.
    let stale_edit = log.sign(&s, &key(10), &graph(5), &insert(1, 7, "?")?)?;
    let winner = log.sign(&s, &key(11), &graph(5), &insert(1, 7, "x")?)?;
    let competing = doc.accept(&winner)?;
    assert_eq!(resumed.reply().await?["batch"], json!(competing));
    assert_eq!(
        resumed.data.next().await.context("missing winner")??,
        Frame::Binary(winner.frame.into())
    );
    resumed.propose(&stale_edit).await?;
    let second = log.sign(&s, &key(10), &graph(5), &insert(2, 8, "?")?)?;
    resumed.propose(&second).await?;
    let proof = resumed.reply().await?;
    assert_eq!(proof["batch"]["sequence"], 2);
    assert_eq!(proof["header"], json!(second.header));
    assert_eq!(
        resumed.data.next().await.context("missing edit")??,
        Frame::Binary(second.frame.into())
    );
    doc.end_session(EndReason::HostLost)?;
    assert!(resumed.reply().await.is_err());
    resumed.stopped().await?;
    let folded = open()?.subscribe(member.peer)?.0;
    assert_eq!(folded.version, 3);
    assert_eq!(folded.pm["content"][0]["content"][0]["text"], "hello!x?");
    tokio::join!(peer.close(), host.close());
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn websocket_proofs_match_the_durable_range_after_a_lost_echo() -> Result<()> {
    timeout(LIMIT, exercise(Carrier::WebSocket)).await?
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn iroh_proofs_match_the_durable_range_after_a_lost_echo() -> Result<()> {
    timeout(LIMIT, exercise(Carrier::Iroh)).await?
}

#[test]
fn transport_revocation_during_fold_prevents_durable_acceptance() -> Result<()> {
    let f = Fixture::create("rich", None)?;
    let signed = f.sign(10, &insert(0, 6, "!")?)?;
    let active = |_: &Batch| f.policy.folds.load(SeqCst) == 0;
    assert!(f.document.accept_scoped(&signed, active).is_err());
    assert_eq!(f.policy.folds.load(SeqCst), 1);
    assert!(f.log.batches(&f.session, "private")?.is_empty());
    assert_eq!(f.view()?.version, 0);
    Ok(())
}
