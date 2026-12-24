//! World records in iroh-docs: persistent, replicated structured data.
//!
//! A world program publishes records as a pure projection of its state (see
//! [`crate::world::WorldProgram::records`]). The host mirrors the current set
//! into one iroh-docs document per world:
//!
//! - **Durable**: with a persistent docs store, records survive restarts
//!   (they are also recomputable from the journal, so the doc is a cache of
//!   authoritative state, never a second source of truth).
//! - **Replicated**: anyone holding a join capability can ask for a
//!   *read-only* doc ticket and sync the records over Iroh with any
//!   iroh-docs node, including while the world keeps changing.
//! - **Single writer**: only the host's author writes. Readers get the
//!   namespace public key, so a replica cannot forge entries.
//!
//! Doc keys are the record key followed by `\0`. iroh-docs deletes by prefix,
//! and record keys cannot contain control characters, so the terminator makes
//! every delete exact. Values are the record's JSON encoding.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use futures_lite::StreamExt;
use iroh_blobs::{Hash, api::Store};
use iroh_docs::{
    AuthorId, DocTicket, NamespaceId,
    api::{
        Doc,
        protocol::{AddrInfoOptions, ShareMode},
    },
    engine::LiveEvent,
    protocol::Docs,
    store::Query,
};
use tokio::task::JoinHandle;

use crate::program_publish_state::ProgramPublishFact;
use crate::world::{
    MAX_RECORD_KEY_BYTES, MAX_RECORD_VALUE_BYTES, MAX_RECORDS, Records, WorldHandle,
};

/// The host side: one world's records document.
#[derive(Clone, Debug)]
pub struct RecordsStore {
    doc: Doc,
    author: AuthorId,
}

fn doc_key(key: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(key.len().saturating_add(1));
    bytes.extend_from_slice(key.as_bytes());
    bytes.push(0);
    bytes
}

fn record_key(doc_key: &[u8]) -> Option<&str> {
    std::str::from_utf8(doc_key.strip_suffix(&[0])?).ok()
}

/// Write `contents` to `path` durably: sync a temp file in the same
/// directory before renaming it over the real path.
async fn write_atomic(path: &Path, contents: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    id_core::durable_write::write_durable(path, &tmp, contents).with_context(|| {
        format!(
            "durably writing namespace file {} via {}",
            path.display(),
            tmp.display()
        )
    })?;
    Ok(())
}

impl RecordsStore {
    /// Open the world's records doc, creating it on first use. With
    /// `namespace_file`, the doc's namespace ID is remembered there so the
    /// same doc (and its replicas' tickets) survive restarts.
    ///
    /// # Errors
    ///
    /// Docs failures. A namespace file that cannot be read is ignored,
    /// and one that cannot be parsed is recreated with a warning: the
    /// file only points at a cache (the records are recomputable from
    /// the journal), so it must never brick the world's startup.
    pub async fn open(docs: &Docs, namespace_file: Option<&Path>) -> Result<Self> {
        let author = docs.author_default().await?;
        if let Some(path) = namespace_file
            && let Ok(text) = tokio::fs::read_to_string(path).await
        {
            match text.trim().parse::<NamespaceId>() {
                Ok(id) => match docs.open(id).await {
                    Ok(Some(doc)) => return Ok(Self { doc, author }),
                    Ok(None) => {
                        tracing::warn!(
                            "records doc {id} from {} is gone; creating a new one",
                            path.display()
                        );
                    }
                    // iroh-docs 0.101 stringifies its typed
                    // store::OpenError::NotFound ("Replica not found")
                    // through the RPC layer, so a gone doc surfaces as
                    // this error rather than the Ok(None) the Docs::open
                    // docs promise. It is the same case as Ok(None):
                    // warn and recreate. Any other error still fails.
                    Err(error) if error.to_string().contains("Replica not found") => {
                        tracing::warn!(
                            "records doc {id} from {} is gone ({error}); creating a new one",
                            path.display()
                        );
                    }
                    Err(error) => {
                        return Err(error).with_context(|| {
                            format!("open records doc {id} from {}", path.display())
                        });
                    }
                },
                Err(error) => {
                    tracing::warn!(
                        "records namespace in {} is unparseable ({error}); \
                         creating a new records doc and rewriting the namespace file",
                        path.display()
                    );
                }
            }
        }
        let doc = docs.create().await?;
        if let Some(path) = namespace_file {
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            write_atomic(path, doc.id().to_string().as_bytes()).await?;
        }
        Ok(Self { doc, author })
    }

    /// The document's namespace.
    #[must_use]
    pub fn namespace(&self) -> NamespaceId {
        self.doc.id()
    }

    /// A read-only ticket for replicating the records doc.
    ///
    /// # Errors
    ///
    /// Docs failures.
    pub async fn read_ticket(&self) -> Result<String> {
        let ticket = self
            .doc
            .share(ShareMode::Read, AddrInfoOptions::RelayAndAddresses)
            .await?;
        Ok(ticket.to_string())
    }

    /// Make the doc hold exactly `records`: write changed values, delete
    /// keys that disappeared. Unchanged records are not rewritten (the
    /// comparison is by content hash), so replicas only sync real changes.
    ///
    /// # Errors
    ///
    /// Docs failures.
    pub async fn reconcile(&self, records: &Records) -> Result<()> {
        let mut existing = std::collections::HashMap::new();
        let entries = self.doc.get_many(Query::all().build()).await?;
        tokio::pin!(entries);
        while let Some(entry) = entries.try_next().await? {
            if let Some(key) = record_key(entry.key()) {
                existing.insert(key.to_owned(), entry.content_hash());
            }
        }
        // Delete obsolete keys before writing additions (Codex review
        // on PR #6495): with add-before-delete, replacing one valid
        // MAX_RECORDS-sized set with a disjoint one transiently put
        // up to twice the cap of entries in the doc, and a follower
        // reading that intermediate state was refused by the
        // receipt-side cap in read_records. Delete-first keeps every
        // intermediate doc state at or below
        // max(old set, new set), so a conforming publisher never
        // produces an over-cap doc.
        let obsolete: Vec<String> = existing
            .keys()
            .filter(|key| !records.contains_key(*key))
            .cloned()
            .collect();
        for key in &obsolete {
            self.doc.del(self.author, doc_key(key)).await?;
            existing.remove(key);
        }
        for (key, value) in records {
            let bytes = serde_json::to_vec(value)?;
            if existing.remove(key) != Some(Hash::new(&bytes)) {
                self.doc.set_bytes(self.author, doc_key(key), bytes).await?;
            }
        }
        Ok(())
    }

    /// Keep the doc in step with `world`'s records until the world stops.
    /// Changes are coalesced: a burst of updates causes one reconcile of the
    /// latest set. Failures are logged and retried on the next change.
    pub fn spawn_publisher(&self, world: &WorldHandle) -> JoinHandle<()> {
        let this = self.clone();
        let mut records = world.watch_records();
        tokio::spawn(async move {
            loop {
                let current = Arc::clone(&records.borrow_and_update().1);
                if let Err(error) = this.reconcile(&current).await {
                    tracing::warn!("world records publish failed: {error:#}");
                }
                if records.changed().await.is_err() {
                    break;
                }
            }
        })
    }
}

/// Read every record from a (local or replicated) records doc.
///
/// Receipt-side cap enforcement (#6483): a replicated doc is not
/// trusted just because a conforming publisher would have passed
/// `crate::world::parse_records`. The same `MAX_RECORD*` caps are
/// re-checked here, matching `parse_records` and
/// `AdminHistoryBudget::add_record`: at most `MAX_RECORDS` records,
/// keys non-empty, at most `MAX_RECORD_KEY_BYTES` bytes and free of
/// control characters, and values at most `MAX_RECORD_VALUE_BYTES`
/// serialized. Key and count checks run before the entry's blob is
/// fetched, so an over-cap doc fails early rather than after
/// materializing every blob; a value's size can only be measured once
/// that one blob is in hand (the blob store serves whole blobs), and
/// is checked before any later entry is fetched. Any violation is an
/// error naming the offending record key. Callers surface it: the
/// `mirror --follow` loop in `commands::world` propagates it with
/// `?`, so a refusal ends the follow with an error instead of
/// silently retry-spinning.
///
/// # Errors
///
/// Docs or blob failures, a value that is not JSON, or a record that
/// exceeds one of the `MAX_RECORD*` caps.
pub async fn read_records(doc: &Doc, blobs: &Store) -> Result<Records> {
    let mut records = Records::new();
    let mut seen = 0usize;
    let entries = doc.get_many(Query::all().build()).await?;
    tokio::pin!(entries);
    while let Some(entry) = entries.try_next().await? {
        let Some(key) = record_key(entry.key()) else {
            continue;
        };
        ensure!(
            !key.is_empty() && key.len() <= MAX_RECORD_KEY_BYTES,
            "record key {key:?} must be 1..={MAX_RECORD_KEY_BYTES} bytes"
        );
        ensure!(
            !key.chars().any(char::is_control),
            "record key {key:?} contains a control character"
        );
        seen = seen.saturating_add(1);
        ensure!(
            seen <= MAX_RECORDS,
            "records doc contains more than {MAX_RECORDS} records; the limit is {MAX_RECORDS}"
        );
        let bytes = blobs
            .blobs()
            .get_bytes(entry.content_hash())
            .await
            .with_context(|| format!("content of record {key:?} is not available yet"))?;
        // A duplicate key is a parse error (#6520, #6634): the cap below
        // must see the value as written, never a last-wins collapse of it —
        // a duplicate could hide an over-cap value behind a small second
        // entry. The publish path (parse_records) refuses the same shape.
        let text = std::str::from_utf8(&bytes).with_context(|| format!("record {key:?}"))?;
        let value = id_core::json_unique::parse_json_without_duplicate_keys(text)
            .with_context(|| format!("record {key:?}"))?;
        let size = serde_json::to_vec(&value).map_or(usize::MAX, |v| v.len());
        ensure!(
            size <= MAX_RECORD_VALUE_BYTES,
            "record {key:?} is {size} bytes; the limit is {MAX_RECORD_VALUE_BYTES}"
        );
        records.insert(key.to_owned(), value);
    }
    Ok(records)
}

/// Every program publish-state fact carried in `records` (#13742):
/// the values under
/// [`crate::program_publish_state::RECORD_KEY_PREFIX`], parsed and
/// validated. This is the receipt-side companion of
/// [`crate::program_publish_state::record_fact`]: a replicated records
/// set yields its facts under the same checks the writer applied, so
/// a peer reads exactly the states the owning world recorded — and a
/// malformed or forged fact is an error here, not a guessed state.
///
/// # Errors
///
/// A value under the publish prefix is not a well-formed, valid fact.
pub fn program_publish_facts(records: &Records) -> Result<Vec<ProgramPublishFact>> {
    let mut facts = Vec::new();
    for (key, value) in records {
        if key.starts_with(crate::program_publish_state::RECORD_KEY_PREFIX) {
            let fact = crate::program_publish_state::parse_fact(value)
                .with_context(|| format!("publish-state record {key:?}"))?;
            facts.push(fact);
        }
    }
    Ok(facts)
}

/// Replicate a records doc from its read ticket into `docs` and return its
/// contents once the first sync and its content downloads have finished.
///
/// The replica stays live afterwards: further host changes keep arriving
/// for as long as `docs` runs.
///
/// # Errors
///
/// A malformed ticket, a sync that does not finish within `timeout`, or a
/// read failure.
pub async fn replicate(
    docs: &Docs,
    blobs: &Store,
    ticket: &str,
    timeout: Duration,
) -> Result<(Doc, Records)> {
    let ticket: DocTicket = ticket.parse().context("parse records ticket")?;
    let (doc, mut events) = docs.import_and_subscribe(ticket).await?;
    tokio::time::timeout(timeout, async {
        while let Some(event) = events.next().await {
            if event? == LiveEvent::PendingContentReady {
                return Ok(());
            }
        }
        bail!("records sync ended before content was ready")
    })
    .await
    .context("records sync timed out")??;
    // Readiness means the initial sync round is over, not that every announced
    // value has been fetched (a peer may still be connecting). Wait until each
    // announced entry's blob is local; an empty document settles quickly.
    let deadline = std::time::Instant::now()
        .checked_add(timeout)
        .context("records replication timeout overflows Instant")?;
    let settle_empty = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        let entries = doc.get_many(Query::all().build()).await?;
        tokio::pin!(entries);
        let mut announced = 0usize;
        let mut missing = false;
        while let Some(entry) = entries.try_next().await? {
            announced = announced.saturating_add(1);
            if !blobs.blobs().has(entry.content_hash()).await? {
                missing = true;
            }
        }
        if announced > 0 && !missing {
            break;
        }
        if announced == 0 && std::time::Instant::now() >= settle_empty {
            break;
        }
        if std::time::Instant::now() >= deadline {
            bail!("records content did not arrive within the timeout");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // A blob can still be mid-download even when `has` says it is present;
    // retry the read until the deadline rather than surfacing a transient
    // encoding error as a failed sync.
    let records = loop {
        match read_records(&doc, blobs).await {
            Ok(records) => break records,
            Err(error) => {
                if std::time::Instant::now() >= deadline {
                    return Err(error);
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    };
    Ok((doc, records))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::time::Duration;

    use anyhow::Result;
    use iroh::{
        Endpoint,
        endpoint::{RelayMode, presets},
        protocol::Router,
    };
    use iroh_blobs::{BlobsProtocol, store::mem::MemStore};
    use iroh_gossip::net::Gossip;
    use proptest::prelude::*;

    use super::*;
    use crate::world::{
        WorldCore, WorldEvent, WorldEventKind, WorldHandle, WorldLimits, WorldScopes,
    };

    /// Publishes `{"count": n}` and increments on every input.
    struct Counter(u64);

    impl crate::world::WorldProgram for Counter {
        fn update(&mut self, event: &WorldEvent) -> Result<()> {
            if let WorldEventKind::Input(_) = &event.kind {
                self.0 += 1;
            }
            Ok(())
        }

        fn records(&mut self) -> Result<Option<String>> {
            Ok(Some(format!("{{\"count\":{}}}", self.0)))
        }
    }

    struct Node {
        router: Router,
        endpoint: Endpoint,
        docs: Docs,
        blobs: Store,
    }

    impl Node {
        async fn spawn() -> Self {
            let endpoint = Endpoint::builder(presets::Minimal)
                .relay_mode(RelayMode::Disabled)
                .bind()
                .await
                .unwrap();
            let blobs: Store = MemStore::new().into();
            let gossip = Gossip::builder().spawn(endpoint.clone());
            let docs = Docs::memory()
                .spawn(endpoint.clone(), blobs.clone(), gossip.clone())
                .await
                .unwrap();
            let router = Router::builder(endpoint.clone())
                .accept(iroh_docs::net::ALPN, docs.clone())
                .accept(iroh_blobs::ALPN, BlobsProtocol::new(&blobs, None))
                .accept(iroh_gossip::net::GOSSIP_ALPN, gossip)
                .spawn();
            Self {
                router,
                endpoint,
                docs,
                blobs,
            }
        }

        async fn shutdown(self) {
            let _ = self.router.shutdown().await;
            self.endpoint.close().await;
        }
    }

    async fn wait_for(node: &Node, doc: &Doc, expected: u64) -> Result<Records> {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            // Content may still be arriving; a transient read failure is not
            // a test failure until the deadline passes.
            let records = match read_records(doc, &node.blobs).await {
                Ok(records) => records,
                Err(error) => {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "timed out reading records: {error:#}"
                    );
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            };
            if records.get("count").and_then(serde_json::Value::as_u64) == Some(expected) {
                return Ok(records);
            }
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for count={expected}, have {records:?}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    #[tokio::test]
    async fn records_replicate_peer_to_peer_and_keep_syncing() {
        if crate::test_transport::skip_if_no_udp_loopback(
            "world_records::tests::records_replicate_peer_to_peer_and_keep_syncing",
        ) {
            return;
        }
        // Host: a world whose program publishes records.
        let host = Node::spawn().await;
        let world = WorldHandle::spawn_with_program(
            WorldCore::new("lobby", WorldLimits::default()).unwrap(),
            Box::new(Counter(0)),
        );
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        let ticket = store.read_ticket().await.unwrap();
        let publisher = store.spawn_publisher(&world);
        // Sanity: the writer's own doc converges to the program records.
        let writer_records = wait_for(&host, &store.doc, 0).await.unwrap();
        assert_eq!(writer_records["count"], 0);

        // Replica: a second node with only the ticket (as a peer would have).
        let replica = Node::spawn().await;
        let (doc, records) = replicate(
            &replica.docs,
            &replica.blobs,
            &ticket,
            Duration::from_secs(20),
        )
        .await
        .unwrap();
        assert_eq!(records["count"], 0);

        // A live update reaches the replica without another explicit sync.
        let (_, ann) = world.issue("ann", WorldScopes::GUEST).await.unwrap();
        world.input(ann.clone(), b"inc".to_vec()).await.unwrap();
        wait_for(&host, &store.doc, 1).await.unwrap();
        wait_for(&replica, &doc, 1).await.unwrap();

        // And it keeps up with further changes.
        world.input(ann, b"inc".to_vec()).await.unwrap();
        wait_for(&replica, &doc, 2).await.unwrap();

        publisher.abort();
        world.shutdown().await.unwrap();
        host.shutdown().await;
        replica.shutdown().await;
    }

    #[tokio::test]
    async fn open_recovers_from_an_empty_namespace_file() {
        let host = Node::spawn().await;
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("records.namespace");
        std::fs::write(&path, "").unwrap();
        let store = RecordsStore::open(&host.docs, Some(&path)).await.unwrap();
        // The torn file was rewritten with the new doc's namespace.
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.trim(), store.namespace().to_string());
        host.shutdown().await;
    }

    #[tokio::test]
    async fn open_recovers_from_a_garbage_namespace_file() {
        let host = Node::spawn().await;
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("records.namespace");
        std::fs::write(&path, "abc123partial").unwrap();
        let store = RecordsStore::open(&host.docs, Some(&path)).await.unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.trim(), store.namespace().to_string());
        host.shutdown().await;
    }

    #[tokio::test]
    async fn open_reuses_the_doc_a_valid_namespace_names() {
        let host = Node::spawn().await;
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("records.namespace");
        let first = RecordsStore::open(&host.docs, Some(&path)).await.unwrap();
        let second = RecordsStore::open(&host.docs, Some(&path)).await.unwrap();
        assert_eq!(first.namespace(), second.namespace());
        host.shutdown().await;
    }

    #[tokio::test]
    async fn open_recreates_when_the_named_doc_is_gone() {
        // A well-formed namespace for a doc this store does not hold:
        // warn-and-recreate, and the file ends up naming the new doc.
        let host = Node::spawn().await;
        let other = Node::spawn().await;
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("records.namespace");
        let foreign = RecordsStore::open(&other.docs, None).await.unwrap();
        std::fs::write(&path, foreign.namespace().to_string()).unwrap();
        let store = RecordsStore::open(&host.docs, Some(&path)).await.unwrap();
        assert_ne!(store.namespace(), foreign.namespace());
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.trim(), store.namespace().to_string());
        other.shutdown().await;
        host.shutdown().await;
    }

    #[tokio::test]
    async fn reconcile_writes_deletes_and_leaves_unchanged_records_alone() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        let mut records = Records::new();
        records.insert("a".to_owned(), 1.into());
        records.insert("b".to_owned(), "two".into());
        store.reconcile(&records).await.unwrap();
        let read = read_records(&store.doc, &host.blobs).await.unwrap();
        assert_eq!(read, records);

        // Changing nothing rewrites nothing.
        let before: Vec<_> = {
            let mut hashes = Vec::new();
            let entries = store.doc.get_many(Query::all().build()).await.unwrap();
            tokio::pin!(entries);
            while let Some(entry) = entries.try_next().await.unwrap() {
                hashes.push((entry.key().to_vec(), entry.content_hash()));
            }
            hashes
        };
        store.reconcile(&records).await.unwrap();
        let after: Vec<_> = {
            let mut hashes = Vec::new();
            let entries = store.doc.get_many(Query::all().build()).await.unwrap();
            tokio::pin!(entries);
            while let Some(entry) = entries.try_next().await.unwrap() {
                hashes.push((entry.key().to_vec(), entry.content_hash()));
            }
            hashes
        };
        assert_eq!(before, after);

        // A removed record is deleted, not left behind.
        records.remove("a");
        records.insert("b".to_owned(), "three".into());
        store.reconcile(&records).await.unwrap();
        let read = read_records(&store.doc, &host.blobs).await.unwrap();
        assert_eq!(read, records);

        host.shutdown().await;
    }

    #[tokio::test]
    async fn reconcile_replacing_a_full_set_stays_readable() {
        // Regression for the Codex finding on PR #6495: replacing one
        // MAX_RECORDS-sized set with a disjoint one must end in a doc
        // that read_records accepts (delete-first ordering keeps every
        // intermediate state within the cap as well).
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        let mut first = Records::new();
        for i in 0..MAX_RECORDS {
            first.insert(format!("a{i}"), 1.into());
        }
        store.reconcile(&first).await.unwrap();
        let mut second = Records::new();
        for i in 0..MAX_RECORDS {
            second.insert(format!("b{i}"), 2.into());
        }
        store.reconcile(&second).await.unwrap();
        let read = read_records(&store.doc, &host.blobs).await.unwrap();
        assert_eq!(read, second);
        host.shutdown().await;
    }

    async fn write_raw(store: &RecordsStore, key: &str, bytes: Vec<u8>) {
        store
            .doc
            .set_bytes(store.author, doc_key(key), bytes)
            .await
            .unwrap();
    }

    async fn read_err(store: &RecordsStore, blobs: &Store) -> String {
        read_records(&store.doc, blobs)
            .await
            .unwrap_err()
            .to_string()
    }

    #[tokio::test]
    async fn read_records_accepts_a_conforming_doc() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        write_raw(&store, "a", b"1".to_vec()).await;
        write_raw(
            &store,
            &"k".repeat(MAX_RECORD_KEY_BYTES),
            b"\"two\"".to_vec(),
        )
        .await;
        let read = read_records(&store.doc, &host.blobs).await.unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read["a"], 1);
        host.shutdown().await;
    }

    #[tokio::test]
    async fn read_records_refuses_an_oversized_value() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        let big = serde_json::Value::String("x".repeat(MAX_RECORD_VALUE_BYTES + 1));
        write_raw(&store, "big", serde_json::to_vec(&big).unwrap()).await;
        let err = read_err(&store, &host.blobs).await;
        assert!(err.contains("big") && err.contains("8192"), "{err}");
        host.shutdown().await;
    }

    #[tokio::test]
    async fn read_records_refuses_a_duplicate_key_hiding_an_oversized_value() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        // As written this value is over the cap; collapsed last-wins it is
        // {"k":"small"} and would pass — the #6634 receipt bypass.
        let raw = format!(
            "{{\"k\":\"{}\",\"k\":\"small\"}}",
            "x".repeat(MAX_RECORD_VALUE_BYTES + 100)
        );
        assert!(raw.len() > MAX_RECORD_VALUE_BYTES);
        write_raw(&store, "dup", raw.into_bytes()).await;
        let err = read_err(&store, &host.blobs).await;
        assert!(err.contains("dup"), "{err}");
        host.shutdown().await;
    }

    #[tokio::test]
    async fn read_records_refuses_a_small_nested_duplicate_key() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        // Well under every cap, raw and collapsed: only the duplicate-key
        // refusal can reject this value.
        write_raw(&store, "nested", br#"{"a":{"b":1,"b":2}}"#.to_vec()).await;
        let err = read_err(&store, &host.blobs).await;
        assert!(err.contains("nested"), "{err}");
        host.shutdown().await;
    }

    #[tokio::test]
    async fn read_records_refuses_an_over_long_key() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        write_raw(&store, &"k".repeat(MAX_RECORD_KEY_BYTES + 1), b"1".to_vec()).await;
        let err = read_err(&store, &host.blobs).await;
        assert!(err.contains("256"), "{err}");
        host.shutdown().await;
    }

    #[tokio::test]
    async fn read_records_refuses_a_control_character_key() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        write_raw(&store, "bad\u{1}key", b"1".to_vec()).await;
        let err = read_err(&store, &host.blobs).await;
        assert!(err.contains("control character"), "{err}");
        host.shutdown().await;
    }

    #[tokio::test]
    async fn read_records_refuses_an_empty_key() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        write_raw(&store, "", b"1".to_vec()).await;
        let err = read_err(&store, &host.blobs).await;
        assert!(err.contains("1..=256"), "{err}");
        host.shutdown().await;
    }

    #[tokio::test]
    async fn read_records_refuses_too_many_records() {
        let host = Node::spawn().await;
        let store = RecordsStore::open(&host.docs, None).await.unwrap();
        for i in 0..=MAX_RECORDS {
            write_raw(&store, &format!("k{i}"), b"1".to_vec()).await;
        }
        let err = read_err(&store, &host.blobs).await;
        assert!(err.contains("4096"), "{err}");
        host.shutdown().await;
    }

    proptest! {
        #[test]
        fn prop_doc_key_and_record_key_round_trip(key in r"\PC{0,256}") {
            let encoded = doc_key(&key);
            prop_assert_eq!(encoded.len(), key.len() + 1);
            prop_assert_eq!(encoded.last().copied(), Some(0_u8));
            prop_assert_eq!(record_key(&encoded), Some(key.as_str()));
        }

        #[test]
        fn prop_record_key_rejects_missing_terminator_and_invalid_utf8(
            prefix in proptest::collection::vec(1_u8..=255_u8, 0..128),
            bad_byte in 0x80_u8..=0xbf_u8,
        ) {
            prop_assert_eq!(record_key(&prefix), None);
            let mut invalid_utf8 = vec![0xff_u8, bad_byte, 0_u8];
            prop_assert_eq!(record_key(&invalid_utf8), None);
            invalid_utf8.clear();
            prop_assert_eq!(record_key(&invalid_utf8), None);
        }

        #[test]
        fn prop_program_publish_facts_ignores_non_prefixed_keys_and_rejects_malformed_prefixed(
            plain_keys in proptest::collection::vec("[a-z0-9_-]{1,24}", 0..8),
            suffix in "[a-z0-9_-]{1,16}",
            bad_num in any::<i64>(),
        ) {
            let mut records = Records::new();
            for key in &plain_keys {
                if !key.starts_with(crate::program_publish_state::RECORD_KEY_PREFIX) {
                    records.insert(key.clone(), serde_json::json!(bad_num));
                }
            }
            prop_assert!(program_publish_facts(&records).unwrap().is_empty());

            let bad_key = format!(
                "{}{}",
                crate::program_publish_state::RECORD_KEY_PREFIX,
                suffix
            );
            records.insert(bad_key, serde_json::json!(bad_num));
            prop_assert!(program_publish_facts(&records).is_err());
        }
    }
}
