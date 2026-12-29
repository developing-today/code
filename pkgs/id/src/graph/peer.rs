//! One bounded graph exchange. Send a pinned reference inventory, then
//! only the requested unique payloads. Neither side accepts remote paths.
use std::collections::BTreeMap;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use iroh::endpoint::{RecvStream, SendStream};
use serde_json::{Value, json};
use tempfile::NamedTempFile;

use id_cli::cli::graph::{FetchArgs, Transfer};
use id_core::json_unique::from_slice_without_duplicate_keys;
use id_core::portable_graph::{
    MAX_HEADER, MAX_PACK, Objects, PREFIX, cid, inventory, reference_pack,
};

use super::{GraphStore, pack, roster, transport};

const ACK: &[u8] = b"stored";
const FRAME_LIMIT: usize = MAX_HEADER + 64;

/// Only local host settings can authorize the authenticated remote key.
pub(super) struct Access {
    pub peer: Option<String>,
    pub group: Option<String>,
    pub events: Option<PathBuf>,
}

impl Access {
    fn check(&self, remote: &str) -> Result<()> {
        ensure!(
            self.peer.is_some() || self.group.is_some(),
            "choose --peer or --group"
        );
        if let Some(peer) = &self.peer {
            ensure!(remote == peer, "unexpected receiving peer");
        }
        if let Some(group) = &self.group {
            roster::require_member(
                self.events.as_deref().context("missing events directory")?,
                group,
                remote,
            )?;
        }
        Ok(())
    }
}

async fn write_frame(send: &mut SendStream, bytes: &[u8]) -> Result<()> {
    ensure!(bytes.len() <= FRAME_LIMIT, "oversize graph frame");
    send.write_all(&u32::try_from(bytes.len())?.to_be_bytes())
        .await?;
    send.write_all(bytes).await?;
    Ok(())
}

async fn read_frame(recv: &mut RecvStream) -> Result<Vec<u8>> {
    let mut length = [0; 4];
    recv.read_exact(&mut length).await?;
    let len = usize::try_from(u32::from_be_bytes(length))?;
    ensure!((1..=FRAME_LIMIT).contains(&len), "bad graph frame size");
    let mut bytes = vec![0; len];
    recv.read_exact(&mut bytes).await?;
    Ok(bytes)
}

fn report(pin: &str, remote: &str, descriptors: usize, hashes: usize, bytes: u64) -> Value {
    json!({"pin":pin,"peer":remote,"descriptors":descriptors,
           "transferred_hashes":hashes,"transferred_bytes":bytes})
}

pub(super) async fn offer(
    store: &GraphStore,
    objects: Objects,
    pin: &str,
    auth: &Access,
    path: &Path,
    options: &Transfer,
) -> Result<Value> {
    tokio::time::timeout(Duration::from_secs(options.timeout), async {
        if let Some(peer) = &auth.peer {
            let id: iroh::EndpointId = peer.parse()?;
            ensure!(id.to_string() == *peer, "expected canonical peer ID");
        }
        let reference = reference_pack(&objects)?;
        let (endpoint, ticket) =
            transport::listen(pin, options.relay, options.operator_relay).await?;
        let mut tmp = NamedTempFile::new_in(path.parent().context("expected ticket path")?)?;
        serde_json::to_writer(&mut tmp, &ticket)?;
        tmp.flush()?;
        tmp.persist_noclobber(path)
            .context("choose a new ticket path")?;
        eprintln!(
            "Waiting for one graph recipient. Ticket written to {}",
            path.display()
        );
        let (conn, mut send, mut recv) =
            transport::accept(&endpoint, |remote| auth.check(remote)).await?;
        let remote = conn.remote_id().to_string();
        send.write_all(&[u8::from(options.content)]).await?;
        write_frame(&mut send, &reference).await?;
        let request: Value = from_slice_without_duplicate_keys(&read_frame(&mut recv).await?)?;
        let wanted = pack::requested(&objects, &request)?;
        ensure!(options.content || wanted.is_empty(), "reference-only offer");
        let files = inventory(&wanted)?;
        let bytes: u64 = files.values().sum();
        ensure!(bytes <= MAX_PACK, "source transfer exceeds pack limit");
        if !files.is_empty() {
            auth.check(&remote)?;
        }
        let mut buffer = vec![0; 65536];
        for (hash, size) in &files {
            // Verify before releasing a single byte from a damaged cache.
            // One temporary file bounds memory regardless of payload size.
            let mut checked = tempfile::tempfile()?;
            store.write_content(hash, *size, &mut checked)?;
            checked.rewind()?;
            loop {
                let n = checked.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                send.write_all(&buffer[..n]).await?;
            }
        }
        send.finish()?;
        ensure!(
            recv.read_to_end(ACK.len()).await? == ACK,
            "missing receiver confirmation"
        );
        conn.close(0u32.into(), b"stored");
        endpoint.close().await;
        Ok(report(pin, &remote, objects.len(), files.len(), bytes))
    })
    .await
    .context("graph offer timed out")?
}

pub(super) async fn fetch(
    store: &mut GraphStore,
    ticket: &Value,
    options: &FetchArgs,
) -> Result<Value> {
    tokio::time::timeout(Duration::from_secs(options.transfer.timeout), async {
        let (endpoint, conn, mut send, mut recv, pin) = transport::connect(
            ticket,
            options.transfer.relay,
            options.transfer.operator_relay,
            &options.from,
            options.expect_pin.as_deref(),
        )
        .await?;
        let mut flags = [0];
        recv.read_exact(&mut flags).await?;
        ensure!(flags[0] <= 1, "unknown graph transfer flags");
        if options.transfer.content {
            ensure!(flags[0] == 1, "sender offered references only");
        }
        let reference = read_frame(&mut recv).await?;
        ensure!(
            cid(&reference) == pin,
            "graph inventory differs from ticket"
        );
        let objects = pack::reference(&reference)?;
        let sizes = inventory(&objects)?;
        let mut hashes = Vec::new();
        let mut bytes = 0u64;
        if options.transfer.content {
            // Even a warm cache costs I/O. Bound the scan independently
            // of the download and let the exchange deadline make progress.
            ensure!(
                sizes.values().sum::<u64>() <= MAX_PACK,
                "content inventory exceeds 4 GiB, select fewer roots"
            );
            for (hash, size) in &sizes {
                if store.needs_content(hash, *size)? {
                    bytes += *size;
                    ensure!(
                        bytes <= options.max_bytes,
                        "requested content exceeds byte budget"
                    );
                    hashes.push(hash.clone());
                }
                tokio::task::yield_now().await;
            }
        }
        let request = pack::request(&objects, &hashes)?;
        write_frame(&mut send, &serde_json::to_vec(&request)?).await?;
        let mut staged = BTreeMap::new();
        let mut buffer = vec![0; 65536];
        // Requests use inventory order. Do not accept remote file IDs,
        // sizes or framing outside this locally computed list.
        for hash in &hashes {
            let mut remaining = sizes[hash];
            let mut tmp = NamedTempFile::new_in(&store.bucket)?;
            let mut digest = blake3::Hasher::new();
            while remaining != 0 {
                let n = usize::try_from(remaining.min(buffer.len() as u64))?;
                recv.read_exact(&mut buffer[..n]).await?;
                digest.update(&buffer[..n]);
                tmp.write_all(&buffer[..n])?;
                remaining -= n as u64;
            }
            ensure!(
                format!("{PREFIX}{}", digest.finalize().to_hex()) == *hash,
                "graph content digest mismatch"
            );
            staged.insert(hash.clone(), tmp.into_temp_path());
        }
        ensure!(
            recv.read_to_end(0).await?.is_empty(),
            "unexpected trailing graph bytes"
        );
        store.merge(&objects, staged)?;
        send.write_all(ACK).await?;
        send.finish()?;
        // Give the sender time to receive the application receipt before
        // closing the endpoint. The commit is idempotent if the receipt is lost.
        let _ = tokio::time::timeout(Duration::from_secs(2), conn.closed()).await;
        endpoint.close().await;
        Ok(report(
            &pin,
            &options.from,
            objects.len(),
            hashes.len(),
            bytes,
        ))
    })
    .await
    .context("graph fetch timed out")?
}
