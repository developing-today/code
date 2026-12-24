//! Explicit replay exchange over Iroh. One request per connection, no peer
//! forwarding, automatic replication or fallback to a different provider.

use std::{path::Path, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use id_core::connectivity::{connect, within};
pub use id_store::replay_graph::{Evidence, MAX_BYTES, PAGE, ReplayGraph, Trust, check_id};
use iroh::{
    Endpoint, EndpointAddr, EndpointId,
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

use crate::checked_json::from_slice_unique;

/// One byte opcode followed by either a JSON query or exact deposit bytes.
/// Successful replies contain raw JSON. Stream rejection is a negative reply.
pub const ALPN: &[u8] = b"/id/replay/1";
const DEPOSIT: u8 = 1;
const QUERY: u8 = 2;
const TIMEOUT: Duration = Duration::from_secs(30);
const HEADER: usize = 256;

/// Default maximum concurrent replay connections served by one [`Replica`].
pub const DEFAULT_MAX_CONCURRENT_SLOTS: usize = 8;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, tag = "op", rename_all = "snake_case")]
enum Query {
    Get {
        id: String,
        include_untrusted: bool,
    },
    Page {
        after: Option<String>,
        include_untrusted: bool,
    },
}

/// Public-only handler. No endpoint can write unless explicitly allowed.
#[derive(Debug, Clone)]
pub struct Replica {
    graph: Arc<ReplayGraph>,
    writers: Vec<EndpointId>,
    slots: Arc<Semaphore>,
}

impl Replica {
    /// Open a dedicated public replay store with [`DEFAULT_MAX_CONCURRENT_SLOTS`].
    pub fn open(dir: &Path, pins: &[String], writers: &[EndpointId]) -> Result<Self> {
        Self::open_with_slots(dir, pins, writers, DEFAULT_MAX_CONCURRENT_SLOTS)
    }

    /// Open a dedicated public replay store with an explicit concurrency slot cap
    /// (clamped to at least 1 so the replica can always serve requests).
    pub fn open_with_slots(
        dir: &Path,
        pins: &[String],
        writers: &[EndpointId],
        max_concurrent_slots: usize,
    ) -> Result<Self> {
        Ok(Self {
            graph: Arc::new(ReplayGraph::open(dir, pins)?),
            writers: writers.to_vec(),
            slots: Arc::new(Semaphore::new(max_concurrent_slots.max(1))),
        })
    }

    /// Number of immediately available concurrency permits on this replica.
    #[must_use]
    pub fn available_slots(&self) -> usize {
        self.slots.available_permits()
    }

    /// Number of authorized writer endpoints configured on this replica.
    #[must_use]
    pub fn writer_count(&self) -> usize {
        self.writers.len()
    }

    /// Return `true` when `peer` is authorized to deposit into this replica.
    #[must_use]
    pub fn is_writer(&self, peer: &EndpointId) -> bool {
        self.writers.contains(peer)
    }

    fn answer(&self, request: &[u8], can_write: bool) -> Result<Vec<u8>> {
        let (&op, body) = request.split_first().context("empty request")?;
        match op {
            DEPOSIT if can_write => Ok(self.graph.put(body, None)?.id.into_bytes()),
            QUERY if body.len() <= HEADER => match from_slice_unique(body)? {
                Query::Get {
                    id,
                    include_untrusted,
                } => Ok(self.graph.get(&id, include_untrusted)?.1),
                Query::Page {
                    after,
                    include_untrusted,
                } => Ok(serde_json::to_vec(
                    &self.graph.page(after.as_deref(), include_untrusted)?,
                )?),
            },
            _ => bail!("replay request denied"),
        }
    }

    async fn serve(&self, conn: Connection) -> Result<()> {
        let permit = Arc::clone(&self.slots).try_acquire_owned()?;
        let can_write = self.writers.contains(&conn.remote_id());
        let (mut send, mut recv) = conn.accept_bi().await?;
        let request = recv
            .read_to_end(1 + if can_write { MAX_BYTES } else { HEADER })
            .await?;
        let replica = self.clone();
        let (response, _permit) =
            tokio::task::spawn_blocking(move || (replica.answer(&request, can_write), permit))
                .await?;
        send.write_all(&response?).await?;
        send.finish()?;
        let _ = conn.closed().await;
        Ok(())
    }
}

impl ProtocolHandler for Replica {
    async fn accept(&self, conn: Connection) -> Result<(), AcceptError> {
        within(TIMEOUT, "serving a replay", self.serve(conn))
            .await
            .map_err(|e| AcceptError::from_boxed(e.into()))
    }
}

async fn exchange(
    endpoint: &Endpoint,
    peer: EndpointAddr,
    opcode: u8,
    body: &[u8],
    limit: usize,
) -> Result<Vec<u8>> {
    ensure!(endpoint.id() != peer.id, "refusing self replication");
    within(TIMEOUT, "exchanging a replay", async {
        let conn = connect(endpoint, peer, ALPN).await?;
        let (mut send, mut recv) = conn.open_bi().await?;
        send.write_all(&[opcode]).await?;
        send.write_all(body).await?;
        send.finish()?;
        let bytes = recv.read_to_end(limit).await?;
        conn.close(0u32.into(), b"complete");
        Ok(bytes)
    })
    .await
}

/// Submit a locally stored, explicitly selected public envelope. The only
/// acknowledgement accepted is its exact content ID.
pub async fn deposit(
    graph: &ReplayGraph,
    endpoint: &Endpoint,
    peer: EndpointAddr,
    id: &str,
    include_untrusted: bool,
) -> Result<()> {
    let (_, bytes) = graph.get(id, include_untrusted)?;
    let ack = exchange(endpoint, peer, DEPOSIT, &bytes, 64).await?;
    ensure!(ack == id.as_bytes(), "incorrect deposit acknowledgement");
    Ok(())
}

/// Pull one object. The requested ID is checked against the bytes even if
/// the remote endpoint is an authorized depositor.
pub async fn pull(
    graph: &ReplayGraph,
    endpoint: &Endpoint,
    peer: EndpointAddr,
    id: &str,
    include_untrusted: bool,
) -> Result<Evidence> {
    check_id(id)?;
    let query = Query::Get {
        id: id.to_owned(),
        include_untrusted,
    };
    let bytes = exchange(
        endpoint,
        peer,
        QUERY,
        &serde_json::to_vec(&query)?,
        MAX_BYTES,
    )
    .await?;
    graph.put(&bytes, Some(id))
}

fn check_page(ids: &[String], after: Option<&str>) -> Result<()> {
    ensure!(ids.len() <= PAGE, "oversized replay page");
    let mut previous = after.unwrap_or("");
    for id in ids {
        check_id(id)?;
        ensure!(id.as_str() > previous, "replay cursor did not advance");
        previous = id;
    }
    Ok(())
}

/// Result of a bounded replication step.
#[derive(Debug, Serialize)]
pub struct Progress {
    /// Exclusive cursor for the next page. None means the scan completed.
    pub next: Option<String>,
    /// Count of newly copied objects.
    pub copied: usize,
    /// Newly copied objects hidden under local policy.
    pub quarantined: usize,
}

impl Progress {
    /// Return `true` when this page reached the end of the remote scan.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.next.is_none()
    }

    /// Count of newly copied objects that passed local pin verification.
    #[must_use]
    pub const fn pinned(&self) -> usize {
        self.copied.saturating_sub(self.quarantined)
    }
}

/// Mirror one bounded page from one explicit peer. Re-run with the returned
/// cursor for the next page. A failed step may safely be retried.
pub async fn mirror_page(
    graph: &ReplayGraph,
    endpoint: &Endpoint,
    peer: EndpointAddr,
    after: Option<&str>,
    include_untrusted: bool,
) -> Result<Progress> {
    if let Some(id) = after {
        check_id(id)?;
    }
    let query = Query::Page {
        after: after.map(str::to_owned),
        include_untrusted,
    };
    let body = exchange(
        endpoint,
        peer.clone(),
        QUERY,
        &serde_json::to_vec(&query)?,
        PAGE * 68,
    )
    .await?;
    let ids: Vec<String> = from_slice_unique(&body)?;
    check_page(&ids, after)?;
    let mut result = Progress {
        next: None,
        copied: 0,
        quarantined: 0,
    };
    for id in &ids {
        if !graph.contains(id)? {
            let e = pull(graph, endpoint, peer.clone(), id, include_untrusted).await?;
            result.copied = result.copied.saturating_add(1);
            if e.trust != Trust::Pinned {
                result.quarantined = result.quarantined.saturating_add(1);
            }
        }
    }
    if ids.len() == PAGE {
        result.next = ids.last().cloned();
    }
    Ok(result)
}

mod https;
pub use https::{fetch_https, mirror_https_page};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::hex::hex_encode;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use ed25519_dalek::{Signer as _, SigningKey};
    use iroh::{
        TransportAddr,
        endpoint::{RelayMode, presets},
        protocol::Router,
    };
    use proptest::prelude::*;
    use tempfile::tempdir;

    const FIXTURE: &str = r#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":null,"issuer":"ea4a6c63e29c520abef5507b132ec5f9954776aebebe7b92421eea691446d22c","payload":"e30=","signature":"51e27e2fbe2dbb19c96e090ad3f74fa90f967947bd2d17723c86658f91811c6a4830c3ed14636cd4477772d8b10495a99aa89929c154031e64d68c9b6f7bfd08"}"#;
    const ID: &str = "18ee18c005fdf486188adf97a43f31bdf55a9f60aeeab08d4cb351806a6f7a86";
    fn pins() -> [String; 1] {
        [hex_encode(
            &SigningKey::from_bytes(&[7; 32]).verifying_key().to_bytes(),
        )]
    }

    fn sign(seed: u8, previous: Option<&str>, payload: &[u8]) -> String {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let issuer = hex_encode(&key.verifying_key().to_bytes());
        let body = format!(
            r#"{{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"run","previous":{},"issuer":"{}","payload":"{}"}}"#,
            serde_json::to_string(&previous).unwrap(),
            issuer,
            STANDARD.encode(payload)
        );
        let sig = hex_encode(&key.sign(body.as_bytes()).to_bytes());
        format!(r#"{},"signature":"{}"}}"#, &body[..body.len() - 1], sig)
    }

    // Oracle: independently generated Ed25519 / SHA256 cross-runtime golden vector,
    // with a successor, pin rotation, unsigned and malformed evidence.
    #[test]
    fn test_replay_golden_and_rotation() {
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &pins()).unwrap();
        assert_eq!(sign(7, None, b"{}"), FIXTURE);
        let put = graph.put(FIXTURE.as_bytes(), Some(ID)).unwrap();
        assert_eq!(put.trust, Trust::Pinned);
        let next = sign(7, Some(ID), b"next");
        let child = graph.put(next.as_bytes(), None).unwrap();
        assert!(graph.predecessor(&child.id).unwrap().is_some());
        assert!(graph.predecessor(ID).unwrap().is_none());
        let invalid = FIXTURE.replace("\"signature\":\"", "\"signature\":\"x");
        let unsigned = r#"{"schema":"id.replay.public/v1","namespace":"public/replays","kind":"encrypted","previous":null,"issuer":null,"payload":"AA==","signature":null}"#;
        for (wire, status) in [
            (invalid.as_str(), Trust::Invalid),
            (unsigned, Trust::Unsigned),
        ] {
            assert!(graph.put(wire.as_bytes(), Some(ID)).is_err());
            let e = graph.put(wire.as_bytes(), None).unwrap();
            assert_eq!(e.trust, status);
            assert!(graph.get(&e.id, false).is_err());
            assert_eq!(graph.get(&e.id, true).unwrap().1, wire.as_bytes());
        }
        assert_eq!(graph.get(ID, false).unwrap().1, FIXTURE.as_bytes());
        assert_eq!(graph.page(None, false).unwrap().len(), 2);
        assert!(
            graph
                .put(
                    FIXTURE.replace("public/replays", "private/save").as_bytes(),
                    None
                )
                .is_err()
        );
        assert!(graph.put(&vec![b'x'; MAX_BYTES + 1], None).is_err());
        drop(graph);
        let graph = ReplayGraph::open(dir.path(), &[]).unwrap();
        assert!(graph.page(None, false).unwrap().is_empty());
        assert_eq!(graph.get(ID, true).unwrap().0.trust, Trust::Unpinned);
        assert_eq!(graph.page(None, true).unwrap().len(), 4);
    }

    // Oracle: string caps in the browser are UTF-16 code-unit limits.
    #[test]
    fn test_replay_quarantine_bounds() {
        let dir = tempdir().unwrap();
        let graph = ReplayGraph::open(dir.path(), &pins()).unwrap();
        for (field, cap) in [("issuer", 256), ("signature", 512)] {
            let prefix = format!(r#""{field}":""#);
            let start = FIXTURE.find(&prefix).unwrap() + prefix.len();
            let end = start + FIXTURE[start..].find('"').unwrap();
            let limited = FIXTURE.replace(&FIXTURE[start..end], &"🟡".repeat(cap / 2));
            let oversized = limited.replace(&prefix, &format!("{prefix}x"));
            assert_eq!(
                graph.put(limited.as_bytes(), None).unwrap().trust,
                Trust::Invalid
            );
            assert!(graph.put(oversized.as_bytes(), None).is_err());
        }
        let (duplicate, _) = crate::checked_json::with_duplicated_first_key(FIXTURE.as_bytes());
        assert!(graph.put(&duplicate, None).is_err());
        assert!(
            graph
                .put(FIXTURE.replace("e30=", "e30").as_bytes(), None)
                .is_err()
        );
    }

    proptest! {
        // Oracle: valid pages are strictly increasing, bounded and exclude the cursor.
        #[test]
        fn test_replay_page_model(raw in proptest::collection::vec(any::<u8>(),0..40), cursor in any::<u8>()){
            let ids:Vec<_>=raw.iter().map(|n|format!("{n:064x}")).collect();
            let valid=raw.len()<=PAGE && raw.first().is_none_or(|first|*first>cursor) && raw.windows(2).all(|pair|pair[0]<pair[1]);
            prop_assert_eq!(check_page(&ids,Some(&format!("{cursor:064x}"))).is_ok(),valid);
        }
    }

    async fn endpoint() -> Endpoint {
        Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .bind()
            .await
            .unwrap()
    }
    fn address(ep: &Endpoint) -> EndpointAddr {
        EndpointAddr::from_parts(
            ep.id(),
            ep.bound_sockets()
                .iter()
                .filter(|s| s.is_ipv4())
                .map(|socket| TransportAddr::Ip(([127, 0, 0, 1], socket.port()).into())),
        )
    }

    // Oracle: only the authorized client's deposit is accepted. Two stores agree
    // byte-for-byte after explicit pull, with no forwarding and local trust checks.
    #[tokio::test]
    async fn test_replay_two_hosts_and_client() {
        let (a, b, c) = (endpoint().await, endpoint().await, endpoint().await);
        let (ad, bd, cd) = (tempdir().unwrap(), tempdir().unwrap(), tempdir().unwrap());
        let first = Replica::open(ad.path(), &pins(), &[c.id()]).unwrap();
        let second = Replica::open(bd.path(), &pins(), &[]).unwrap();
        let local = ReplayGraph::open(cd.path(), &pins()).unwrap();
        let _ra = Router::builder(a.clone())
            .accept(ALPN, first.clone())
            .spawn();
        let _rb = Router::builder(b.clone())
            .accept(ALPN, second.clone())
            .spawn();
        local.put(FIXTURE.as_bytes(), None).unwrap();
        assert!(deposit(&local, &b, address(&a), ID, false).await.is_err());
        assert!(!first.graph.contains(ID).unwrap());
        deposit(&local, &c, address(&a), ID, false).await.unwrap();
        assert!(!second.graph.contains(ID).unwrap());
        let tampered = FIXTURE.replace("e30=", "e10=");
        let bad = local.put(tampered.as_bytes(), None).unwrap();
        assert_eq!(bad.trust, Trust::Invalid);
        deposit(&local, &c, address(&a), &bad.id, true)
            .await
            .unwrap();
        let step = mirror_page(&second.graph, &b, address(&a), None, false)
            .await
            .unwrap();
        assert_eq!((step.copied, step.quarantined), (1, 0));
        assert!(!second.graph.contains(&bad.id).unwrap());
        let retry = mirror_page(&second.graph, &b, address(&a), None, true)
            .await
            .unwrap();
        assert_eq!((retry.copied, retry.quarantined), (1, 1));
        assert!(pull(&local, &c, address(&b), &bad.id, false).await.is_err());
        let fresh = tempdir().unwrap();
        let dest = ReplayGraph::open(fresh.path(), &pins()).unwrap();
        let verified = pull(&dest, &c, address(&b), ID, false).await.unwrap();
        assert_eq!(verified.trust, Trust::Pinned);
        assert_eq!(dest.get(ID, false).unwrap().1, FIXTURE.as_bytes());
        assert!(
            mirror_page(&local, &a, address(&a), None, false)
                .await
                .is_err()
        );
        assert!(
            fetch_https(&local, "http://127.0.0.1", ID, false)
                .await
                .is_err()
        );
    }

    #[test]
    fn replica_slots_and_progress_helpers() {
        let dir = tempdir().unwrap();
        let writer = iroh_base::SecretKey::from_bytes(&[3_u8; 32]).public();
        let other = iroh_base::SecretKey::from_bytes(&[4_u8; 32]).public();

        let clamped = Replica::open_with_slots(dir.path(), &pins(), &[writer], 0).unwrap();
        assert_eq!(clamped.available_slots(), 1);
        assert_eq!(clamped.writer_count(), 1);
        assert!(clamped.is_writer(&writer));
        assert!(!clamped.is_writer(&other));

        let done = Progress {
            next: None,
            copied: 5,
            quarantined: 2,
        };
        assert!(done.is_complete());
        assert_eq!(done.pinned(), 3);

        let more = Progress {
            next: Some(ID.to_owned()),
            copied: 1,
            quarantined: 2,
        };
        assert!(!more.is_complete());
        assert_eq!(more.pinned(), 0);
    }

    #[test]
    fn check_page_rejects_oversized_and_non_advancing_cursors() {
        let a = "0".repeat(64);
        let b = format!("{}1", "0".repeat(63));
        assert!(check_page(&[a.clone(), b.clone()], None).is_ok());
        assert!(check_page(&[a.clone()], Some(&a)).is_err());
        assert!(check_page(&[b, a], None).is_err());
        let oversized = vec!["0".repeat(64); PAGE + 1];
        assert!(check_page(&oversized, None).is_err());
    }
}
