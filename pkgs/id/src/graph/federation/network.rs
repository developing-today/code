//! Bounded request / reply streams. Adjacent peers authenticate using Iroh.
//! Direct callbacks carry a signed destination response and require explicit
//! opt-in. A relay receives only an acknowledgement for those calls.
use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::SigningKey;
use id_core::json_unique::parse_json_without_duplicate_keys;
use iroh::{Endpoint, EndpointAddr, TransportAddr, endpoint::Connection};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::time::Duration;
use tokio::time::timeout;

use super::{
    GraphStore, Plan, evidence, now,
    policy::{Mode, Policy},
    proof::{Answer, Request},
};
use crate::graph::{cli, transport};

pub(super) const ALPN: &[u8] = b"/id-graph-query/1";
const FORMAT: &str = "id.graph-query.v1";
const MAX_REQUEST: usize = 128 << 10;
const MAX_RESPONSE: usize = 8 << 20;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    format: String,
    addr: EndpointAddr,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Reply {
    Rows(Answer),
    Delivered,
}

pub(super) fn publish(endpoint: &Endpoint, path: &Path, relay: bool) -> Result<()> {
    let ticket = Ticket {
        format: FORMAT.to_owned(),
        addr: transport::address(endpoint, relay)?,
    };
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("invalid ticket path")?)?;
    serde_json::to_writer(&mut file, &ticket)?;
    file.flush()?;
    file.persist_noclobber(path)?;
    Ok(())
}

fn pinned(mut addr: EndpointAddr, peer: &str, relay: bool) -> Result<EndpointAddr> {
    ensure!(
        addr.id.to_string() == peer && addr.addrs.len() <= 64,
        "wrong peer or invalid address count"
    );
    addr.addrs.retain(|a| {
        matches!(a, TransportAddr::Ip(_)) || (relay && matches!(a, TransportAddr::Relay(_)))
    });
    ensure!(!addr.addrs.is_empty(), "no usable peer address");
    Ok(addr)
}

fn lookup(policy: &Policy, peer: &str, relay: bool) -> Result<EndpointAddr> {
    let file = policy.peers.get(peer).context("missing peer")?;
    let ticket: Ticket =
        serde_json::from_value(cli::request(file).context("cannot read local peer ticket")?)?;
    ensure!(ticket.format == FORMAT, "expected graph query ticket");
    pinned(ticket.addr, peer, relay)
}

fn encode<T: Serialize>(value: &T, limit: usize) -> Result<Vec<u8>> {
    let data = serde_json::to_vec(value)?;
    ensure!(data.len() <= limit, "graph message too large");
    Ok(data)
}

fn decode<T: DeserializeOwned>(data: &[u8]) -> Result<T> {
    Ok(serde_json::from_value(parse_json_without_duplicate_keys(
        std::str::from_utf8(data)?,
    )?)?)
}

async fn rpc(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    bytes: Vec<u8>,
    max_reply: usize,
) -> Result<Reply> {
    let peer = addr.id;
    let conn = id_core::connectivity::connect(endpoint, addr, ALPN).await?;
    ensure!(conn.remote_id() == peer, "unexpected connected peer");
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(&bytes).await?;
    send.finish()?;
    let response = recv.read_to_end(max_reply).await?;
    conn.close(0u32.into(), b"received");
    decode(&response)
}

async fn respond(
    conn: &Connection,
    mut send: iroh::endpoint::SendStream,
    reply: &Reply,
) -> Result<()> {
    send.write_all(&encode(reply, MAX_RESPONSE)?).await?;
    send.finish()?;
    // Retain the connection until the requester acknowledges delivery.
    let _ = timeout(Duration::from_secs(2), conn.closed()).await;
    Ok(())
}

async fn callback(endpoint: &Endpoint, peer: &str, request: &Request) -> Result<Answer> {
    for _ in 0..8 {
        let incoming = endpoint
            .accept()
            .await
            .context("callback listener closed")?;
        let receive = async {
            let conn = incoming.await?;
            ensure!(
                conn.remote_id().to_string() == peer,
                "unexpected direct responder"
            );
            let (send, mut recv) = conn.accept_bi().await?;
            let answer: Answer = decode(&recv.read_to_end(MAX_RESPONSE).await?)?;
            request.verify(&answer, now()?)?;
            respond(&conn, send, &Reply::Delivered).await?;
            Ok::<_, anyhow::Error>(answer)
        };
        // A delayed callback from another route must not occupy this slot.
        if let Ok(Ok(answer)) = timeout(Duration::from_secs(10), receive).await {
            return Ok(answer);
        }
    }
    bail!("no valid direct response")
}

pub(super) async fn ask(
    endpoint: &Endpoint,
    policy: &Policy,
    request: &Request,
    relay: bool,
) -> Result<Answer> {
    let path = request.path()?;
    let first = lookup(policy, &path[0], relay)?;
    let bytes = encode(request, MAX_REQUEST)?;
    if request.plan["direct"] == true {
        let peer = path.last().context("missing last hop")?;
        let (ack, answer) = tokio::try_join!(
            rpc(endpoint, first, bytes, 128),
            callback(endpoint, peer, request)
        )?;
        ensure!(
            matches!(ack, Reply::Delivered),
            "missing direct delivery acknowledgement"
        );
        return Ok(answer);
    }
    let Reply::Rows(answer) = rpc(endpoint, first, bytes, MAX_RESPONSE).await? else {
        bail!("missing graph reply")
    };
    request.verify(&answer, now()?)?;
    Ok(answer)
}

pub(super) struct Host<'a> {
    pub endpoint: &'a Endpoint,
    pub policy: &'a Policy,
    pub signer: &'a SigningKey,
    pub store: &'a GraphStore,
    pub seen: BTreeSet<String>,
    pub relay: bool,
}

impl Host<'_> {
    pub async fn handle(&mut self, conn: Connection) -> Result<()> {
        let caller = conn.remote_id().to_string();
        ensure!(self.policy.callers.contains(&caller), "unauthorized caller");
        let (send, request) = timeout(Duration::from_secs(10), async {
            let (send, mut recv) = conn.accept_bi().await?;
            let request: Request = decode(&recv.read_to_end(MAX_REQUEST).await?)?;
            Ok::<_, anyhow::Error>((send, request))
        })
        .await??;
        request.check(now()?)?;
        let plan: Plan = serde_json::from_value(request.plan.clone())?;
        let path = request.path()?;
        let next = self.policy.authorize(
            &request.origin,
            &caller,
            &self.endpoint.id().to_string(),
            &path,
            &plan,
        )?;
        ensure!(
            plan.direct == plan.callback.is_some() && (!plan.direct || path.len() > 1),
            "invalid callback"
        );
        ensure!(self.seen.insert(request.id()), "duplicate query");
        let reply = if let Some(peer) = next {
            let addr = lookup(self.policy, &peer, self.relay)?;
            let bytes = encode(&request, MAX_REQUEST)?;
            let reply = rpc(
                self.endpoint,
                addr,
                bytes,
                if plan.direct { 128 } else { MAX_RESPONSE },
            )
            .await?;
            match &reply {
                Reply::Rows(answer) if !plan.direct => request.verify(answer, now()?)?,
                Reply::Delivered if plan.direct => {}
                _ => bail!("wrong return path"),
            }
            reply
        } else {
            let mut rows = Vec::new();
            let mut remaining = MAX_RESPONSE - 1024;
            for q in &plan.query {
                ensure!(now()? < plan.expires, "expired query");
                let part = self.store.query(q)?;
                remaining -= encode(&part, remaining)?.len();
                rows.push(part);
            }
            let pack = match plan.mode {
                Mode::Ids => Value::Null,
                mode => evidence::export_scoped(
                    self.store,
                    rows[0].as_array().context("missing projected rows")?,
                    mode == Mode::Content,
                    &self.policy.relations,
                )?,
            };
            ensure!(
                pack.as_str().map_or(0, str::len) <= remaining,
                "result pack and rows exceed limit"
            );
            let payload = Value::Object(
                [
                    ("rows".to_owned(), Value::Array(rows)),
                    ("evidence".to_owned(), pack),
                ]
                .into_iter()
                .collect(),
            );
            let answer = request.answer(self.signer, payload, now()?)?;
            if let Some(addr) = plan.callback {
                let addr = pinned(addr, &request.origin, self.relay)?;
                let ack = rpc(self.endpoint, addr, encode(&answer, MAX_RESPONSE)?, 128).await?;
                ensure!(
                    matches!(ack, Reply::Delivered),
                    "missing callback acknowledgement"
                );
                Reply::Delivered
            } else {
                Reply::Rows(answer)
            }
        };
        respond(&conn, send, &reply).await
    }
}
