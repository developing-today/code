//! One admitted scalar or range per native read. The native guest has no
//! socket or file access. Only its host holds the pinned file and source.

use std::io;

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use id_core::portable_graph::{PREFIX, cid, digest, file, validate};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::world::{WorldEvent, WorldEventKind, WorldProgram};
use crate::world_caps::{MAX_EVENT_BYTES, Request, parse_wants};

pub mod scalar;

const FRAME: usize = 44 * 1024;
const MIN: usize = 16 << 10;
const MAX: usize = 256 << 10;
const GROUP: usize = 128;
const WINDOW: usize = 2 * MAX + 2 * FRAME;
const MANIFEST: &str = "id.chunk-manifest/v1";
const CHUNKS: &str = "id.chunk-group/v1";

/// Trusted per-run ceilings, in bytes except for `effects`.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Maximum pinned file size, including a partial read.
    pub object: u64,
    /// Space for one covering chunk, its slice, frames and large metadata.
    pub in_flight: usize,
    /// Maximum aggregate entity bytes, including retries.
    pub bandwidth: usize,
    /// Maximum retained payload bytes.
    pub output: usize,
    /// Maximum aggregate UTF-8 event bytes entering the guest.
    pub input: usize,
    /// Maximum guest result events.
    pub effects: usize,
}

/// A single authorized public object, pinned by the trusted caller.
pub struct Grant<'a> {
    /// Granted content or descriptor ID. Ranges require the descriptor.
    pub object: &'a str,
    /// Pinned public file descriptor. Ranges require a chunked file.
    pub file: &'a Value,
    /// Publisher from the verified admission.
    pub publisher: &'a str,
    /// App from the verified admission.
    pub app: &'a str,
    /// Exact admitted build, as lower-case SHA-256 hex.
    pub build_sha256: &'a str,
    /// Viewer policy token provided by the host.
    pub policy: &'a str,
    /// Recheck local classification, grant, cancellation and deadline.
    pub active: &'a dyn Fn() -> bool,
    /// Report cumulative pull attempts and charged body bytes when reserving
    /// and settling each pull, even if the probe eventually fails.
    pub observe: &'a dyn Fn(usize, usize),
    /// Run ceilings.
    pub limits: Limits,
}

/// One stateless uncompressed request to the trusted adapter.
#[derive(Debug)]
pub struct Pull<'a> {
    /// Exact pinned descriptor, never a storage key.
    pub object: &'a str,
    /// Manifest, group or chunk.
    pub kind: &'static str,
    /// Absolute ordinal in that domain.
    pub index: usize,
    /// Offset within the unit.
    pub offset: usize,
    /// Maximum response length.
    pub count: usize,
}

/// Identity-encoded fragment. The transport must bound the body before
/// allocating it. Only `io::ErrorKind::Interrupted` permits a retry.
#[derive(Debug)]
pub struct Fragment {
    /// Echoed unit ordinal.
    pub index: usize,
    /// Echoed unit offset.
    pub offset: usize,
    /// Total length of this unit.
    pub length: usize,
    /// Descriptor ID for metadata or payload hash for a chunk.
    pub hash: String,
    /// Raw fragment body.
    pub bytes: Vec<u8>,
}

// Field order is the JSON.stringify wire order in graph/chunks.mjs.
#[derive(Deserialize, Serialize)]
struct Chunker {
    algorithm: String,
    min: usize,
    avg: usize,
    max: usize,
}

#[derive(Deserialize, Serialize)]
struct Manifest {
    schema: String,
    chunker: Chunker,
    hash: String,
    size: u64,
    count: usize,
    groups: Vec<(String, usize, usize)>,
}

#[derive(Deserialize, Serialize)]
struct Group {
    schema: String,
    chunks: Vec<(String, usize)>,
}

#[derive(Debug, PartialEq, Serialize)]
struct Binding {
    schema: &'static str,
    object: String,
    content: String,
    start: u64,
    end: u64,
    policy: String,
}

struct Entry {
    offset: u64,
    hash: String,
    bytes: Vec<u8>,
}

/// Private host-owned evidence. Never construct a journal from guest data.
pub struct Journal {
    binding: Binding,
    id: String,
    entries: Vec<Entry>,
    /// Body bytes charged, including interrupted fragment reservations.
    pub bandwidth: usize,
    /// Fragment pull attempts, including retries.
    pub pulls: usize,
    /// Number of chunks verified before guest delivery.
    pub verified_chunks: usize,
    /// Host event bytes delivered to the guest.
    pub input: usize,
}

impl Journal {
    /// Compute the same ordered receipt as the isolated web worker.
    ///
    /// # Errors
    /// Returns an error if the retained binding cannot be serialized.
    pub fn reference(&self) -> Result<String> {
        let rows: Vec<_> = self
            .entries
            .iter()
            .map(|e| (&self.id, &e.hash, &self.binding, e.offset))
            .collect();
        Ok(cid(&serde_json::to_vec(&(
            "id.graph.worker-journal/v1",
            rows,
        ))?))
    }
}

pub(super) fn token(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub(super) fn want(program: &mut dyn WorldProgram) -> Result<Request> {
    let raw = program.wants()?.context("missing graph request")?;
    let mut wants = parse_wants(&raw)?;
    ensure!(
        wants.requests.len() == 1 && wants.subscribe.is_empty(),
        "single read required"
    );
    // parse_wants bounds the document and rejects duplicate keys. It
    // deliberately tolerates extensions, while this probe accepts none.
    let envelope: Value = serde_json::from_str(&raw)?;
    ensure!(
        envelope["requests"][0]
            .as_object()
            .is_some_and(|fields| fields.len() == 3
                && fields
                    .keys()
                    .all(|name| matches!(name.as_str(), "cap" | "id" | "args"))),
        "unsupported graph request fields"
    );
    let request = wants.requests.pop().context("missing graph request")?;
    ensure!(
        request.cap == "graph.get" && token(&request.id),
        "unsupported request"
    );
    Ok(request)
}

struct Run<'a, 'g> {
    program: &'a mut dyn WorldProgram,
    grant: &'a Grant<'g>,
    request: Request,
    journal: Journal,
    offset: u64,
}

impl<'a, 'g> Run<'a, 'g> {
    fn open(program: &'a mut dyn WorldProgram, grant: &'a Grant<'g>) -> Result<Self> {
        let request = want(program)?;
        let args = &request.args;
        ensure!(
            args.as_object().is_some_and(|a| a.len() == 3)
                && args["ref"] == grant.object
                && token(grant.policy)
                && (grant.active)()
                && token(grant.publisher)
                && token(grant.app)
                && grant.build_sha256.len() == 64
                && grant
                    .build_sha256
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
            "graph grant denied"
        );
        let start = args["start"].as_u64().context("range start")?;
        let end = args["end"].as_u64().context("range end")?;
        let file = grant.file;
        let size = file["size"].as_u64().context("file size")?;
        let limits = grant.limits;
        ensure!(
            start <= end
                && end <= size
                && size <= limits.object
                && size <= (1_u64 << 40)
                && (WINDOW..=16 << 20).contains(&limits.in_flight)
                && end - start <= limits.output as u64
                && (1..=256).contains(&limits.effects)
                && limits.bandwidth <= 4 << 20
                && limits.output <= 4 << 20
                && limits.input <= 1 << 20,
            "graph read limit"
        );
        ensure!(
            validate(file)? == grant.object
                && file["kind"] == "file"
                && file["format"] == "bytes"
                && file["label"] == "id.chunked/v1"
                && file["sources"].as_array().is_some_and(|s| s.len() == 1),
            "graph descriptor"
        );
        let policy = cid(&serde_json::to_vec(&[
            grant.publisher,
            grant.app,
            grant.build_sha256,
            grant.policy,
        ])?);
        let binding = Binding {
            schema: "id.graph.range/v1",
            object: grant.object.to_owned(),
            content: file["hash"].as_str().context("content hash")?.to_owned(),
            start,
            end,
            policy: digest(&policy)?.to_owned(),
        };
        let journal = Journal {
            binding,
            id: request.id.clone(),
            entries: Vec::new(),
            bandwidth: 0,
            pulls: 0,
            verified_chunks: 0,
            input: 0,
        };
        Ok(Self {
            program,
            grant,
            request,
            journal,
            offset: start,
        })
    }

    fn deliver(&mut self, bytes: &[u8]) -> Result<()> {
        #[derive(Serialize)]
        struct Answer<'event> {
            object: &'event str,
            #[serde(rename = "ref")]
            content: &'event str,
            offset: u64,
            size: usize,
            done: bool,
            encoding: &'static str,
            data: String,
        }
        let binding = &self.journal.binding;
        let next = self.offset + bytes.len() as u64;
        ensure!(
            bytes.len() <= FRAME
                && next <= binding.end
                && (next > self.offset || binding.start == binding.end)
                && self.journal.entries.len() < self.grant.limits.effects,
            "graph event limit"
        );
        ensure!(
            want(self.program)? == self.request && (self.grant.active)(),
            "read withdrawn"
        );
        let value = Answer {
            object: &binding.object,
            content: &binding.content,
            offset: self.offset,
            size: bytes.len(),
            done: next == binding.end,
            encoding: "base64",
            data: STANDARD.encode(bytes),
        };
        // Preserve key order even when serde_json::Value uses sorted maps.
        let event = format!(
            r#"{{"cap":"result","id":{},"ok":true,"value":{}}}"#,
            serde_json::to_string(&self.request.id)?,
            serde_json::to_string(&value)?
        );
        ensure!(
            event.len() <= MAX_EVENT_BYTES
                && event.len() <= self.grant.limits.input - self.journal.input
                && (self.grant.active)(),
            "graph delivery refused"
        );
        self.journal.input += event.len();
        self.program.update(&WorldEvent {
            sequence: 0,
            participant_id: 0,
            kind: WorldEventKind::System { event },
        })?;
        ensure!((self.grant.active)(), "grant withdrawn during guest update");
        self.journal.entries.push(Entry {
            offset: self.offset,
            hash: cid(bytes),
            bytes: bytes.to_vec(),
        });
        self.offset = next;
        Ok(())
    }
}

/// A host-owned transport with an independently authorized bounded source.
pub type Source<'a> = dyn for<'q> FnMut(Pull<'q>) -> io::Result<Fragment> + 'a;

impl Run<'_, '_> {
    // A retry discards the entire accumulator for this unit. Every attempt
    // spends its reservation before the transport can see the request.
    fn unit(
        &mut self,
        source: &mut Source<'_>,
        kind: &'static str,
        index: usize,
        hash: &str,
        limit: usize,
    ) -> Result<Vec<u8>> {
        digest(hash)?;
        'attempt: for retry in 0..=1 {
            let mut data = Vec::new();
            let mut length = limit;
            loop {
                let offset = data.len();
                let count = (length - offset).min(FRAME);
                ensure!(count > 0 && (self.grant.active)(), "graph read stopped");
                let remaining = self.grant.limits.bandwidth - self.journal.bandwidth;
                ensure!(count <= remaining, "graph bandwidth limit");
                self.journal.bandwidth += count;
                self.journal.pulls += 1;
                (self.grant.observe)(self.journal.pulls, self.journal.bandwidth);
                ensure!((self.grant.active)(), "graph read stopped");
                let frame = match source(Pull {
                    object: self.grant.object,
                    kind,
                    index,
                    offset,
                    count,
                }) {
                    Ok(frame) => frame,
                    Err(e) if retry == 0 && e.kind() == io::ErrorKind::Interrupted => {
                        continue 'attempt;
                    }
                    Err(_) => bail!("graph source unavailable"),
                };
                ensure!(
                    (self.grant.active)()
                        && frame.index == index
                        && frame.offset == offset
                        && frame.hash == hash
                        && frame.length <= limit
                        && frame.length > offset
                        && (frame.length == length || (offset == 0 && kind != "chunk"))
                        && frame.bytes.len() == count.min(frame.length - offset),
                    "invalid graph fragment"
                );
                self.journal.bandwidth -= count - frame.bytes.len();
                (self.grant.observe)(self.journal.pulls, self.journal.bandwidth);
                length = frame.length;
                ensure!(length - offset <= remaining, "graph bandwidth limit");
                if kind != "chunk" {
                    ensure!(
                        length.saturating_sub(FRAME) <= self.grant.limits.in_flight - WINDOW,
                        "graph metadata window"
                    );
                }
                if offset == 0 {
                    data.reserve_exact(length);
                }
                data.extend_from_slice(&frame.bytes);
                if data.len() == length {
                    return Ok(data);
                }
            }
        }
        bail!("graph interruption")
    }
}

fn metadata<T: serde::de::DeserializeOwned + Serialize>(
    bytes: &[u8],
    id: &str,
    schema: &str,
) -> Result<T> {
    ensure!(
        validate(&file(&cid(bytes), bytes.len() as u64, schema, &[], "json")?)? == id,
        "graph metadata digest"
    );
    let node: T = serde_json::from_slice(bytes)?;
    ensure!(
        serde_json::to_vec(&node)?.as_slice() == bytes,
        "noncanonical graph metadata"
    );
    Ok(node)
}

// Same gear table and cut masks as graph/chunks.mjs. Reject an earlier
// canonical cut inside an otherwise correctly hashed chunk.
fn canonical_chunk(data: &[u8], last: bool) -> bool {
    let mut seed = 0x9e37_79b9_u32;
    let mut gear = [0_u32; 256];
    for entry in &mut gear {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        *entry = seed;
    }
    let mut fingerprint = 0_u32;
    for (i, &byte) in data.iter().enumerate().skip(MIN - 1) {
        let n = i + 1;
        fingerprint = (fingerprint << 1).wrapping_add(gear[usize::from(byte)]);
        let mask = if n < 64 << 10 { 0x1ffff } else { 0x7fff };
        if n == MAX || fingerprint & mask == 0 {
            return n == data.len();
        }
    }
    last
}

impl Manifest {
    fn check(&self, hash: &str, size: u64) -> Result<()> {
        let c = &self.chunker;
        ensure!(
            self.schema == MANIFEST
                && self.hash == hash
                && self.size == size
                && c.algorithm == "fastcdc-gear32-v1"
                && c.min == MIN
                && c.avg == 64 << 10
                && c.max == MAX
                && self.count as u64 <= size.div_ceil(MIN as u64)
                && self.groups.len() == self.count.div_ceil(GROUP),
            "invalid manifest"
        );
        let mut total = 0_u64;
        for (i, (id, length, count)) in self.groups.iter().enumerate() {
            digest(id)?;
            let last = i + 1 == self.groups.len();
            ensure!(*count == GROUP.min(self.count - i * GROUP), "group count");
            let minimum = count * MIN - if last { MIN - 1 } else { 0 };
            ensure!((minimum..=count * MAX).contains(length), "group size");
            total += *length as u64;
        }
        ensure!(total == size, "manifest size");
        Ok(())
    }
}

impl Group {
    fn check(&self, count: usize, length: usize, last: bool) -> Result<()> {
        ensure!(self.schema == CHUNKS && self.chunks.len() == count, "group");
        let mut total = 0;
        for (i, (hash, size)) in self.chunks.iter().enumerate() {
            digest(hash)?;
            let min = if last && i + 1 == count { 1 } else { MIN };
            ensure!((min..=MAX).contains(size), "chunk size");
            total += size;
        }
        ensure!(total == length, "chunk group total");
        Ok(())
    }
}

/// Drive a native program's outstanding exact range through the normal
/// participant-zero event path. One grant covers one open read. A caller
/// must discard a failed probe, including its partial guest state.
///
/// # Errors
/// Refuses invalid requests, interrupted retries, revoked grants, failed
/// integrity checks, exhausted limits or a program withdrawing its request.
pub fn read(
    program: &mut dyn WorldProgram,
    grant: &Grant<'_>,
    source: &mut Source<'_>,
) -> Result<Journal> {
    let mut run = Run::open(program, grant)?;
    let size = grant.file["size"].as_u64().context("object size")?;
    let (start, end) = (run.offset, run.journal.binding.end);
    let root_id = grant.file["sources"][0]
        .as_str()
        .and_then(|s| s.strip_prefix("id:chunks/v1/"))
        .context("missing manifest")?;
    let groups = size.div_ceil((MIN * GROUP) as u64);
    let limit = usize::try_from(512 + 128 * groups)?;
    let root: Manifest = metadata(
        &run.unit(source, "manifest", 0, root_id, limit)?,
        root_id,
        MANIFEST,
    )?;
    root.check(&run.journal.binding.content, size)?;
    if start == end {
        ensure!(size > 0 || root.hash == cid(&[]), "empty content");
        run.deliver(&[])?;
        return Ok(run.journal);
    }
    let mut whole = (start == 0 && end == size).then(blake3::Hasher::new);
    let mut cursor = 0_u64;
    for (i, (id, length, count)) in root.groups.iter().enumerate() {
        if cursor >= end {
            break;
        }
        if cursor + *length as u64 <= start {
            cursor += *length as u64;
            continue;
        }
        let group: Group = metadata(
            &run.unit(source, "group", i, id, 64 + 112 * count)?,
            id,
            CHUNKS,
        )?;
        group.check(*count, *length, i + 1 == root.groups.len())?;
        for (j, (hash, n)) in group.chunks.iter().enumerate() {
            if cursor >= end {
                break;
            }
            let next = cursor + *n as u64;
            if next > start {
                ensure!(
                    run.journal.entries.len() < grant.limits.effects
                        && want(run.program)? == run.request,
                    "read stopped"
                );
                let data = run.unit(source, "chunk", i * GROUP + j, hash, *n)?;
                ensure!(
                    cid(&data) == *hash && canonical_chunk(&data, next == size),
                    "invalid chunk"
                );
                if let Some(hasher) = &mut whole {
                    hasher.update(&data);
                    if next == size {
                        let actual = format!("{PREFIX}{}", hasher.finalize().to_hex());
                        ensure!(actual == root.hash, "whole content hash");
                    }
                }
                run.journal.verified_chunks += 1;
                let from = usize::try_from(start.saturating_sub(cursor))?;
                let to = usize::try_from(end.min(next) - cursor)?;
                for frame in data[from..to].chunks(FRAME) {
                    run.deliver(frame)?;
                }
            }
            cursor = next;
        }
    }
    ensure!(run.offset == end, "incomplete range");
    Ok(run.journal)
}

/// Deliver a retained range with no transport or cache lookup.
///
/// # Errors
/// Refuses stale, corrupt, missing or additional effects before delivery.
pub fn replay(
    program: &mut dyn WorldProgram,
    grant: &Grant<'_>,
    journal: &Journal,
    trusted_reference: &str,
) -> Result<()> {
    let mut run = Run::open(program, grant)?;
    ensure!(
        journal.reference()? == trusted_reference
            && run.journal.binding == journal.binding
            && run.request.id == journal.id
            && journal.entries.len() <= grant.limits.effects,
        "untrusted replay"
    );
    let mut offset = journal.binding.start;
    let empty = offset == journal.binding.end;
    ensure!(
        !journal.entries.is_empty() && (!empty || journal.entries.len() == 1),
        "missing replay"
    );
    for entry in &journal.entries {
        ensure!(
            entry.offset == offset
                && entry.bytes.len() <= FRAME
                && entry.bytes.is_empty() == empty
                && cid(&entry.bytes) == entry.hash,
            "invalid replay"
        );
        offset += entry.bytes.len() as u64;
        ensure!(offset <= journal.binding.end, "excess replay");
    }
    ensure!(offset == journal.binding.end, "incomplete replay");
    for entry in &journal.entries {
        run.deliver(&entry.bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use serde_json::json;

    use super::*;

    const SIZE: usize = 384 << 10;

    struct Fixture {
        object: String,
        file: Value,
        root: (String, Vec<u8>),
        group: (String, Vec<u8>),
        chunks: [(String, Vec<u8>); 2],
    }

    fn node(schema: &str, data: Vec<u8>) -> Result<(String, Vec<u8>)> {
        let descriptor = file(&cid(&data), data.len() as u64, schema, &[], "json")?;
        Ok((validate(&descriptor)?, data))
    }

    impl Fixture {
        fn new() -> Result<Self> {
            let mut original = vec![83; SIZE];
            original[MAX..].fill(105);
            let chunks = [original[..MAX].to_vec(), original[MAX..].to_vec()]
                .map(|bytes| (cid(&bytes), bytes));
            let group = node(
                CHUNKS,
                serde_json::to_vec(&Group {
                    schema: CHUNKS.to_owned(),
                    chunks: chunks
                        .iter()
                        .map(|(hash, bytes)| (hash.clone(), bytes.len()))
                        .collect(),
                })?,
            )?;
            let root = node(
                MANIFEST,
                serde_json::to_vec(&Manifest {
                    schema: MANIFEST.to_owned(),
                    chunker: Chunker {
                        algorithm: "fastcdc-gear32-v1".to_owned(),
                        min: MIN,
                        avg: 64 << 10,
                        max: MAX,
                    },
                    hash: cid(&original),
                    size: SIZE as u64,
                    count: 2,
                    groups: vec![(group.0.clone(), SIZE, 2)],
                })?,
            )?;
            let file = file(
                &cid(&original),
                SIZE as u64,
                "id.chunked/v1",
                &[format!("id:chunks/v1/{}", root.0)],
                "bytes",
            )?;
            Ok(Self {
                object: validate(&file)?,
                file,
                root,
                group,
                chunks,
            })
        }

        fn empty() -> Result<Self> {
            // Keep the underlying store populated. Only the empty root is
            // reachable and a read must never ask it for a group or chunk.
            let mut fixture = Self::new()?;
            let mut root: Manifest = serde_json::from_slice(&fixture.root.1)?;
            root.hash = cid(&[]);
            root.size = 0;
            root.count = 0;
            root.groups.clear();
            fixture.root = node(MANIFEST, serde_json::to_vec(&root)?)?;
            fixture.file = file(
                &root.hash,
                0,
                "id.chunked/v1",
                &[format!("id:chunks/v1/{}", fixture.root.0)],
                "bytes",
            )?;
            fixture.object = validate(&fixture.file)?;
            Ok(fixture)
        }

        fn grant(&self) -> Grant<'_> {
            Grant {
                object: &self.object,
                file: &self.file,
                publisher: "probe",
                app: "fixture",
                build_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                policy: "worker-grant-v1",
                active: &|| true,
                observe: &|_, _| {},
                limits: Limits {
                    object: SIZE as u64,
                    in_flight: WINDOW,
                    bandwidth: 1 << 20,
                    output: SIZE,
                    input: 1 << 20,
                    effects: 32,
                },
            }
        }

        fn pull(&self, q: Pull<'_>) -> io::Result<Fragment> {
            assert_eq!(q.object, self.object);
            assert!(q.count > 0 && q.count <= FRAME);
            let (hash, body) = match q.kind {
                "manifest" => &self.root,
                "group" => &self.group,
                "chunk" => &self.chunks[q.index],
                _ => return Err(io::ErrorKind::InvalidInput.into()),
            };
            Ok(Fragment {
                index: q.index,
                offset: q.offset,
                hash: hash.clone(),
                length: body.len(),
                bytes: body[q.offset..(q.offset + q.count).min(body.len())].to_vec(),
            })
        }

        fn guest(&self, start: usize, end: usize) -> Guest {
            Guest {
                wants: json!({"requests":[{
                    "cap":"graph.get", "id":"read0",
                    "args":{"ref":self.object,"start":start,"end":end}
                }]})
                .to_string(),
                events: Vec::new(),
                revoke_on_final: None,
            }
        }
    }

    struct Guest {
        wants: String,
        events: Vec<String>,
        revoke_on_final: Option<Arc<AtomicBool>>,
    }

    impl WorldProgram for Guest {
        fn wants(&mut self) -> Result<Option<String>> {
            Ok(Some(self.wants.clone()))
        }

        fn update(&mut self, event: &WorldEvent) -> Result<()> {
            assert_eq!(event.participant_id, 0);
            let WorldEventKind::System { event } = &event.kind else {
                bail!("unexpected event")
            };
            assert!(event.len() <= MAX_EVENT_BYTES);
            if let Some(active) = &self.revoke_on_final {
                if event.contains(r#""done":true"#) {
                    active.store(false, Ordering::SeqCst);
                }
            }
            self.events.push(event.clone());
            Ok(())
        }
    }

    #[test]
    fn test_interrupted_fragment_restarts_only_its_chunk_and_replays_offline() -> Result<()> {
        let fixture = Fixture::new()?;
        let mut guest = fixture.guest(0, SIZE);
        let mut starts = Vec::new();
        let mut lost = false;
        let grant = fixture.grant();
        let mut journal = read(&mut guest, &grant, &mut |q| {
            if q.kind == "chunk" && q.offset == 0 {
                starts.push(q.index);
            }
            if q.kind == "chunk" && q.index == 1 && q.offset != 0 && !lost {
                lost = true;
                return Err(io::ErrorKind::Interrupted.into());
            }
            fixture.pull(q)
        })?;
        assert_eq!(starts, [0, 1, 1]);
        assert_eq!(journal.verified_chunks, 2);
        assert_eq!(
            journal.bandwidth,
            SIZE + fixture.root.1.len() + fixture.group.1.len() + 2 * FRAME
        );
        let reference = journal.reference()?;
        let mut offline = fixture.guest(0, SIZE);
        replay(&mut offline, &grant, &journal, &reference)?;
        assert_eq!(guest.events, offline.events);
        let mut denied = fixture.guest(0, SIZE);
        let last = journal.entries.len() - 1;
        journal.entries[last].bytes[0] ^= 1;
        assert!(replay(&mut denied, &grant, &journal, &reference).is_err());
        journal.entries[last].hash = cid(&journal.entries[last].bytes);
        assert!(replay(&mut denied, &grant, &journal, &reference).is_err());
        assert!(denied.events.is_empty());
        Ok(())
    }

    #[test]
    fn test_partial_or_corrupt_covering_chunk_never_reaches_guest() -> Result<()> {
        let fixture = Fixture::new()?;
        for fault in [
            "offset",
            "digest",
            "interrupt",
            "metadata",
            "revoked",
            "budget",
        ] {
            let mut guest = fixture.guest(7, 26);
            let active = Cell::new(true);
            let check = || active.get();
            let charges = Cell::new((0, 0));
            let observe = |pulls, bytes| charges.set((pulls, bytes));
            let mut grant = fixture.grant();
            grant.active = &check;
            grant.observe = &observe;
            if fault == "budget" {
                grant.limits.bandwidth = MAX - 1;
            }
            let result = read(&mut guest, &grant, &mut |q| {
                let unit = q.kind;
                let mut frame = fixture.pull(q)?;
                if unit == "manifest" && fault == "metadata" {
                    frame.bytes[0] ^= 1;
                }
                if unit == "chunk" && frame.offset > 0 {
                    match fault {
                        "offset" => frame.offset -= 1,
                        "digest" => frame.bytes[0] ^= 1,
                        "interrupt" => return Err(io::ErrorKind::Interrupted.into()),
                        "revoked" => active.set(false),
                        _ => {}
                    }
                }
                Ok(frame)
            });
            assert!(result.is_err(), "{fault}");
            assert!(guest.events.is_empty());
            assert!(charges.get().0 > 0 && charges.get().1 > 0);
        }
        Ok(())
    }

    #[test]
    fn test_zero_length_read_checks_manifest_and_replays_one_terminal_event() -> Result<()> {
        let full = Fixture::new()?;
        let empty = Fixture::empty()?;
        for (fixture, offset) in [(&empty, 0), (&full, 0), (&full, 7), (&full, SIZE)] {
            let mut grant = fixture.grant();
            grant.limits.output = 0;
            grant.limits.effects = 1;
            let mut guest = fixture.guest(offset, offset);
            let journal = read(&mut guest, &grant, &mut |q| {
                assert_eq!(q.kind, "manifest");
                fixture.pull(q)
            })?;
            assert_eq!(journal.pulls, 1);
            assert_eq!(journal.verified_chunks, 0);
            assert_eq!(journal.bandwidth, fixture.root.1.len());
            assert_eq!(guest.events.len(), 1);
            assert_eq!(
                serde_json::from_str::<Value>(&guest.events[0])?,
                json!({"cap":"result","ok":true,"id":"read0","value":{
                    "object":fixture.object,"ref":fixture.file["hash"],"offset":offset,
                    "size":0,"encoding":"base64","data":"","done":true
                }})
            );
            let mut offline = fixture.guest(offset, offset);
            grant.limits.bandwidth = 0;
            let reference = journal.reference()?;
            replay(&mut offline, &grant, &journal, &reference)?;
            assert_eq!(offline.events, guest.events);
            grant.active = &|| false;
            let mut denied = fixture.guest(offset, offset);
            assert!(replay(&mut denied, &grant, &journal, &reference).is_err());
            assert!(denied.events.is_empty());
        }
        let mut denied = empty.guest(0, 0);
        let bad = read(&mut denied, &empty.grant(), &mut |q| {
            let mut frame = empty.pull(q)?;
            frame.bytes[0] ^= 1;
            Ok(frame)
        });
        assert!(bad.is_err());
        assert!(denied.events.is_empty());
        Ok(())
    }

    #[test]
    fn test_range_fetches_only_the_covering_chunk_and_honors_exact_authority() -> Result<()> {
        let fixture = Fixture::new()?;
        let mut guest = fixture.guest(7, 26);
        let mut grant = fixture.grant();
        let journal = read(&mut guest, &grant, &mut |q| fixture.pull(q))?;
        assert_eq!(journal.entries[0].bytes, [83; 19]);
        assert_eq!(journal.verified_chunks, 1);
        assert_eq!(
            journal.bandwidth,
            MAX + fixture.root.1.len() + fixture.group.1.len()
        );
        assert!(journal.bandwidth < SIZE);
        let mut denied = fixture.guest(7, 26);
        let reference = journal.reference()?;
        for field in ["viewer", "publisher", "app", "build"] {
            let mut changed = fixture.grant();
            match field {
                "viewer" => changed.policy = "different-viewer",
                "publisher" => changed.publisher = "other-publisher",
                "app" => changed.app = "other-app",
                _ => {
                    changed.build_sha256 =
                        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                }
            }
            assert!(
                replay(&mut denied, &changed, &journal, &reference).is_err(),
                "{field}"
            );
        }
        grant.object = &fixture.group.0;
        let mut calls = 0;
        assert!(
            read(&mut denied, &grant, &mut |q| {
                calls += 1;
                fixture.pull(q)
            })
            .is_err()
        );
        assert_eq!(calls, 0);
        assert!(denied.events.is_empty());
        let mut raw: Value = serde_json::from_str(&denied.wants)?;
        raw["requests"][0]["endpoint"] = json!("https://other.invalid");
        denied.wants = raw.to_string();
        assert!(read(&mut denied, &fixture.grant(), &mut |q| fixture.pull(q)).is_err());
        assert!(denied.events.is_empty());
        Ok(())
    }

    #[test]
    fn test_revocation_in_final_guest_update_prevents_commit_on_read_and_replay() -> Result<()> {
        let fixture = Fixture::new()?;
        let mut original = fixture.guest(7, 26);
        let journal = read(&mut original, &fixture.grant(), &mut |q| fixture.pull(q))?;
        let active = Arc::new(AtomicBool::new(true));
        let check = || active.load(Ordering::SeqCst);
        let mut grant = fixture.grant();
        grant.active = &check;
        let mut guest = fixture.guest(7, 26);
        guest.revoke_on_final = Some(Arc::clone(&active));
        assert!(read(&mut guest, &grant, &mut |q| fixture.pull(q)).is_err());
        assert!(!check());
        active.store(true, Ordering::SeqCst);
        assert!(replay(&mut guest, &grant, &journal, &journal.reference()?).is_err());
        assert!(!check());
        Ok(())
    }

    #[test]
    fn test_limits_and_withdrawn_grants_precede_guest_delivery() -> Result<()> {
        let fixture = Fixture::new()?;
        for fault in ["object", "window", "output", "input", "effects", "grant"] {
            let mut grant = fixture.grant();
            match fault {
                "object" => grant.limits.object -= 1,
                "window" => grant.limits.in_flight -= 1,
                "output" => grant.limits.output -= 1,
                "input" => grant.limits.input = FRAME,
                "effects" => grant.limits.effects = 0,
                _ => grant.active = &|| false,
            }
            let mut guest = fixture.guest(0, SIZE);
            let mut calls = 0;
            let result = read(&mut guest, &grant, &mut |q| {
                calls += 1;
                fixture.pull(q)
            });
            assert!(result.is_err(), "{fault}");
            assert!(guest.events.is_empty());
            if fault != "input" {
                assert_eq!(calls, 0);
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires Node and the id-explorer source tree"]
    fn test_web_and_native_host_events_and_journal_are_byte_identical() -> Result<()> {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../id-explorer/test/native-graph-read.mjs");
        let output = Command::new("node").arg(script).output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let web: Value = serde_json::from_slice(&output.stdout)?;
        let fixture = Fixture::new()?;
        assert_eq!(web["object"], fixture.object);
        let empty = Fixture::empty()?;
        for (fixture, label, start, end) in [
            (&fixture, "full", 0, SIZE),
            (&fixture, "range", 7, 26),
            (&fixture, "eof", SIZE, SIZE),
            (&fixture, "point", 7, 7),
            (&empty, "empty", 0, 0),
        ] {
            let mut guest = fixture.guest(start, end);
            let journal = read(&mut guest, &fixture.grant(), &mut |q| fixture.pull(q))?;
            let hashes: Vec<_> = guest
                .events
                .iter()
                .map(|event| cid(event.as_bytes()))
                .collect();
            assert_eq!(web[label]["frames"], json!(hashes));
            assert_eq!(web[label]["journal"], journal.reference()?);
            assert_eq!(web[label]["bandwidth"], json!(journal.bandwidth));
            eprintln!(
                "web/native {label} match: {} bytes, {} frames, {} verified chunks, {} transfer bytes",
                end - start,
                hashes.len(),
                journal.verified_chunks,
                journal.bandwidth
            );
        }
        Ok(())
    }

    #[cfg(all(feature = "sandbox-exec", target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires the compiled x64musl Roc fixture and Linux Landlock"]
    fn test_roc_native_worker_zero_length_and_offline_replay() -> Result<()> {
        use crate::world_native::{NativeLimits, NativeProgram};

        let path = std::env::var_os("ID_GRAPH_NATIVE_GUEST").context("missing native fixture")?;
        for (fixture, offset) in [(Fixture::empty()?, 0), (Fixture::new()?, SIZE)] {
            let oracle = fixture.guest(offset, offset);
            let start = || {
                NativeProgram::new(
                    Path::new(&path),
                    13,
                    NativeLimits::default(),
                    Some(&oracle.wants),
                )
            };
            let mut guest = start()?;
            let grant = fixture.grant();
            let journal = read(&mut guest, &grant, &mut |q| fixture.pull(q))?;
            let recorded = guest.records()?.context("missing final frame")?;
            let value = serde_json::from_str::<Value>(&recorded)?;
            assert_eq!(value["value"]["size"], 0);
            assert_eq!(value["value"]["done"], true);
            assert_eq!(value["value"]["offset"], offset);
            let mut offline = start()?;
            replay(&mut offline, &grant, &journal, &journal.reference()?)?;
            assert_eq!(offline.records()?, Some(recorded));
        }
        Ok(())
    }

    #[cfg(all(feature = "sandbox-exec", target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires the compiled x64musl Roc fixture and Linux Landlock"]
    fn test_roc_native_worker() -> Result<()> {
        use crate::world_native::{NativeLimits, NativeProgram};

        let fixture = Fixture::new()?;
        let mut oracle = fixture.guest(0, SIZE);
        let grant = fixture.grant();
        let expected = read(&mut oracle, &grant, &mut |q| fixture.pull(q))?;
        let path = std::env::var_os("ID_GRAPH_NATIVE_GUEST").context("missing native fixture")?;
        let mut native = NativeProgram::new(
            Path::new(&path),
            13,
            NativeLimits::default(),
            Some(&oracle.wants),
        )?;
        let actual = read(&mut native, &grant, &mut |q| fixture.pull(q))?;
        assert_eq!(actual.reference()?, expected.reference()?);
        assert_eq!(native.records()?.as_ref(), oracle.events.last());
        Ok(())
    }

    fn scalar_guest(id: &str) -> Guest {
        Guest {
            wants: json!({"requests":[{
                "cap":"graph.get","id":"read1","args":{"ref":id}
            }]})
            .to_string(),
            events: Vec::new(),
            revoke_on_final: None,
        }
    }

    #[test]
    fn test_scalar_content_and_descriptor_reads_are_scoped_and_replayable() -> Result<()> {
        let fixture = Fixture::new()?;
        let bytes = "café".as_bytes();
        let content = cid(bytes);
        let description = file(&content, bytes.len() as u64, "text", &[], "text")?;
        let object = validate(&description)?;
        for id in [&object, &content] {
            let mut grant = Grant {
                object: id,
                file: &description,
                ..fixture.grant()
            };
            let mut guest = scalar_guest(id);
            let log = scalar::read(&mut guest, &grant, |requested, limit| {
                assert_eq!(requested, id);
                assert_eq!(limit, bytes.len());
                Ok(Some(bytes.to_vec()))
            })?;
            assert_eq!(log.bandwidth, bytes.len());
            assert_eq!(
                serde_json::from_str::<Value>(&guest.events[0])?,
                json!({
                    "cap":"result","id":"read1","ok":true,
                    "value":{"ref":content,"size":5,"encoding":"utf8","data":"café"}
                })
            );
            let mut replay = scalar_guest(id);
            grant.limits.bandwidth = 0;
            log.replay(&mut replay, &grant)?;
            assert_eq!(replay.events, guest.events);
            grant.policy = "different";
            assert!(log.replay(&mut replay, &grant).is_err());
            grant.active = &|| false;
            assert!(scalar::read(&mut replay, &grant, |_, _| unreachable!()).is_err());
            assert_eq!(replay.events.len(), 1);
        }
        Ok(())
    }

    #[test]
    fn test_scalar_refusals_are_events_and_cannot_be_replayed_for_another_id() -> Result<()> {
        let fixture = Fixture::new()?;
        let content = cid(b"good");
        let description = file(&content, 4, "text", &[], "text")?;
        let mut grant = Grant {
            object: &content,
            file: &description,
            ..fixture.grant()
        };
        for (reason, data) in [
            ("not_found", None),
            ("bad_content", Some(b"evil".to_vec())),
            ("result_too_large", None),
        ] {
            if reason == "result_too_large" {
                grant.limits.output = 3;
            }
            let mut guest = scalar_guest(&content);
            let log = scalar::read(&mut guest, &grant, |_, _| {
                assert_ne!(reason, "result_too_large");
                Ok(data)
            })?;
            let result: Value = serde_json::from_str(&guest.events[0])?;
            assert_eq!(result["ok"], false);
            assert_eq!(result["value"]["error"], reason);
            let mut replay = scalar_guest(&content);
            log.replay(&mut replay, &grant)?;
            assert_eq!(replay.events, guest.events);
            assert!(
                log.replay(&mut scalar_guest(&fixture.object), &grant)
                    .is_err()
            );
        }
        Ok(())
    }

    #[cfg(all(feature = "sandbox-exec", target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires the native Core Graph binary, Wasm and Node"]
    fn test_scalar_core_graph_native_and_web() -> Result<()> {
        use crate::world_native::{NativeLimits, NativeProgram};
        let path = std::env::var_os("ID_GRAPH_CORE_NATIVE").context("missing Core Graph")?;
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../id-explorer/test/core-graph-read.mjs");
        let output = Command::new("node").arg(script).output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let web: Value = serde_json::from_slice(&output.stdout)?;
        let fixture = Fixture::new()?;
        let bytes = "café".as_bytes();
        let content = cid(bytes);
        let description = file(&content, bytes.len() as u64, "text", &[], "text")?;
        let object = validate(&description)?;
        for id in [&content, &object] {
            let grant = Grant {
                object: id,
                file: &description,
                ..fixture.grant()
            };
            let mut native =
                NativeProgram::new(Path::new(&path), 13, NativeLimits::default(), None)?;
            native.update(&WorldEvent {
                sequence: 1,
                participant_id: 1,
                kind: WorldEventKind::Input(format!("inspect {id}").into_bytes()),
            })?;
            let snapshot = native.snapshot()?.context("no snapshot")?;
            let mut oracle = scalar_guest(id);
            scalar::read(&mut oracle, &grant, |_, _| Ok(Some(bytes.to_vec())))?;
            assert_eq!(web[id.as_str()]["event"], oracle.events[0]);
            let journal = scalar::read(&mut native, &grant, |_, _| Ok(Some(bytes.to_vec())))?;
            let mut offline = NativeProgram::new(
                Path::new(&path),
                13,
                NativeLimits::default(),
                Some(&snapshot),
            )?;
            journal.replay(&mut offline, &grant)?;
            assert_eq!(native.snapshot()?, offline.snapshot()?);
            assert_eq!(native.records()?, offline.records()?);
            assert_eq!(
                web[id.as_str()]["snapshot"],
                native.snapshot()?.context("missing save")?
            );
            assert_eq!(
                web[id.as_str()]["records"],
                native.records()?.context("missing records")?
            );
        }
        Ok(())
    }
}
