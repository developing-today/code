//! Live follow: `subscribeRepos` / Jetstream ingestion (slice 5 of
//! #13787 — the live-follow remainder the earlier slices named).
//!
//! A full CAR ingest (slice 1) is a snapshot. Live follow keeps a
//! per-account mirror current between snapshots by consuming the
//! network's commit stream in either of its two wire shapes:
//!
//! - the relay firehose, `com.atproto.sync.subscribeRepos`: binary
//!   frames, each a DAG-CBOR header (`{op: 1, t: "#commit"}`) followed
//!   by a DAG-CBOR body carrying the repo DID, the new commit's `rev`,
//!   a relay `seq`, a CAR slice (`blocks`) with the changed record and
//!   MST blocks, and the `ops` (create/update/delete per
//!   collection/rkey, with the new record CID);
//! - Jetstream: the same commit stream re-served as JSON, one object
//!   per record operation (`kind: "commit"`, the commit's `rev`,
//!   operation, collection, rkey, the record as JSON, and its CID
//!   string), stamped with a `time_us` that identifies the event and
//!   is the Jetstream resume cursor. The operations of one commit are
//!   separate events sharing its `rev`.
//!
//! Both shapes are parsed here into one normalized form ([`LiveEvent`]
//! / [`RepoOp`]) and applied through one path ([`LiveFollow`]) into
//! the existing [`RecordStore`] ingestion boundary (slice 2) — a
//! filtered, per-account follow, the shape the issue's decomposition
//! calls realistic (the full-network firehose is AppView-scale and
//! explicitly out of scope).
//!
//! **Trust posture, stated plainly.** A live op's record bytes are
//! verified before they are stored: the bytes must hash to the CID
//! the op names, so content is bound to its CID exactly as in slices
//! 1 and 4. [`LiveFollow::apply_event`] does *not* verify the commit
//! signature or check the op against the MST — that is a *light* path
//! in the same sense as the PDS light reads ([`crate::pds`]): timely,
//! CID-checked, and periodically anchored by a verified snapshot.
//! For firehose frames, [`LiveFollow::apply_verified_frame`] (in
//! [`crate::live_verify`]) adds the stronger check: given the
//! account's signing key, the commit's signature must verify and each
//! op must agree with the signed MST, proved by the nodes the frame's
//! CAR slice carries. Neither path proves that a relay delivered
//! every op of a commit, so a mirror that needs that claim re-runs a
//! full ingest, whose `rev` monotonicity check will refuse to roll
//! back past anything the follow accepted.
//!
//! **Transport stays injected.** This crate does no network I/O, so
//! there is no websocket client here: [`subscribe_repos_url`] and
//! [`jetstream_url`] build the subscription URL (cursor and wanted
//! DIDs included), and the caller drives whatever websocket transport
//! it has, feeding each message to [`parse_firehose_frame`] /
//! [`parse_jetstream_event`] and the resulting event to
//! [`LiveFollow::apply_event`]. The CLI's `follow` command does the
//! same over a frames file the caller captured.
//!
//! **Progress survives the process.** A follow's ordering boundary —
//! the last `rev` applied and the format's resume cursor — is
//! persisted per DID as [`LiveFollowProgress`], separately from the
//! verified snapshot manifest (live-derived state is never relabelled
//! as verified provenance). Each invocation checkpoints the progress
//! after an event's store mutations have succeeded — never ahead of
//! applied data — and the next invocation resumes from it via
//! [`LiveFollow::resume`], so processing a captured stream in chunks
//! or restarting a follower cannot re-accept an older delivery and
//! roll the mirror back. A full CAR ingest that overtakes the
//! persisted progress makes it stale: resuming discards progress
//! behind the snapshot's `rev` and seeds from the snapshot alone.

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::apply::{RecordStore, StoredRecord};
use crate::car::CarArchive;
use crate::cbor::Value;
use crate::cid::Cid;
use crate::error::{Error, Result};
use crate::pds::url_encode;

/// What one repo operation does to a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveOpAction {
    /// The record was created upstream.
    Create,
    /// The record's contents changed upstream.
    Update,
    /// The record was deleted upstream.
    Delete,
}

impl LiveOpAction {
    fn parse(text: &str) -> Result<Self> {
        match text {
            "create" => Ok(Self::Create),
            "update" => Ok(Self::Update),
            "delete" => Ok(Self::Delete),
            other => Err(Error::Live(format!("unknown repo op action {other:?}"))),
        }
    }
}

/// One normalized repo operation from a commit event: a single
/// record's change, with the record's verified bytes when the op
/// carries a record.
#[derive(Debug, Clone, PartialEq)]
pub struct RepoOp {
    /// Create, update, or delete.
    pub action: LiveOpAction,
    /// The record's collection.
    pub collection: String,
    /// The record's rkey within the collection.
    pub rkey: String,
    /// The record's new CID (absent for deletes).
    pub cid: Option<Cid>,
    /// The record's exact DAG-CBOR bytes (absent for deletes). For
    /// firehose ops these are the bytes of the block the event's CAR
    /// slice filed under [`RepoOp::cid`]; for Jetstream ops they are
    /// the canonical re-encoding of the event's JSON record. Either
    /// way, [`LiveFollow::apply_event`] re-checks that they hash to
    /// `cid` before storing them.
    pub record_bytes: Option<Vec<u8>>,
}

/// The kind of a live-stream event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveEventKind {
    /// A repo commit: carries [`RepoOp`]s.
    Commit,
    /// An identity update (handle/DID document changed) — informational
    /// for a record mirror.
    Identity,
    /// An account status update (active/deactivated/…) — informational.
    Account,
    /// A relay `#info` frame (e.g. an out-of-date cursor warning).
    Info,
    /// Any other event type, carried opaquely.
    Other,
}

/// One normalized live-stream event, from either wire shape.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveEvent {
    /// The event kind.
    pub kind: LiveEventKind,
    /// The DID the event concerns, when it names one.
    pub did: Option<String>,
    /// The relay sequence number (firehose `seq`), when present. This
    /// is the cursor a subscription resumes from.
    pub seq: Option<i64>,
    /// The commit revision (commit events), when present.
    pub rev: Option<String>,
    /// The Jetstream event timestamp (`time_us`), when present.
    /// Jetstream emits one event per record operation, so the events
    /// of one commit share its `rev`; `time_us` is what tells them
    /// apart, and it is the cursor a Jetstream subscription resumes
    /// from. Firehose frames carry `seq` instead and leave this `None`.
    pub time_us: Option<i64>,
    /// The commit CID (firehose commit events), when present.
    pub commit: Option<Cid>,
    /// The event's ops (commit events only; empty otherwise).
    pub ops: Vec<RepoOp>,
    /// True when the relay marked the commit `tooBig`: its op list is
    /// incomplete and the event must not be applied — the caller
    /// should fall back to a full CAR ingest for the repo.
    pub too_big: bool,
}

/// Parse one Jetstream message (a single JSON object) into a
/// normalized event. Jetstream record JSON follows the atproto JSON
/// conventions — `{"$link": "<cid>"}` for CID links and
/// `{"$bytes": "<base64>"}` for byte strings — and is converted back
/// to DAG-CBOR values so the record's CID can be checked against its
/// canonical encoding.
///
/// # Errors
/// Returns [`Error::Json`] on malformed JSON, [`Error::Live`] on a
/// structurally invalid event, and [`Error::InvalidCid`] on a bad CID
/// string.
pub fn parse_jetstream_event(message: &[u8]) -> Result<LiveEvent> {
    let json: Json = serde_json::from_slice(message)?;
    parse_jetstream_json(&json)
}

fn parse_jetstream_json(json: &Json) -> Result<LiveEvent> {
    let did = json.get("did").and_then(Json::as_str).map(str::to_string);
    let time_us = json.get("time_us").and_then(Json::as_i64);
    match json.get("kind").and_then(Json::as_str) {
        Some("commit") => {
            let commit = json
                .get("commit")
                .ok_or_else(|| Error::Live("jetstream commit event has no `commit`".into()))?;
            let action = LiveOpAction::parse(
                commit
                    .get("operation")
                    .and_then(Json::as_str)
                    .ok_or_else(|| Error::Live("jetstream commit has no `operation`".into()))?,
            )?;
            // Every operation of a commit carries the commit's rev; the
            // follow orders and dedupes Jetstream events by it and
            // `time_us`, so a commit without one cannot be applied.
            let rev = commit
                .get("rev")
                .and_then(Json::as_str)
                .ok_or_else(|| Error::Live("jetstream commit has no `rev`".into()))?
                .to_string();
            let collection = commit
                .get("collection")
                .and_then(Json::as_str)
                .ok_or_else(|| Error::Live("jetstream commit has no `collection`".into()))?
                .to_string();
            let rkey = commit
                .get("rkey")
                .and_then(Json::as_str)
                .ok_or_else(|| Error::Live("jetstream commit has no `rkey`".into()))?
                .to_string();
            let cid = commit
                .get("cid")
                .and_then(Json::as_str)
                .map(Cid::parse)
                .transpose()?;
            let record_bytes = match commit.get("record") {
                Some(record_json) => {
                    let value = jetstream_record_to_value(record_json)?;
                    Some(value.encode_canonical()?)
                }
                None => None,
            };
            Ok(LiveEvent {
                kind: LiveEventKind::Commit,
                did,
                seq: None,
                rev: Some(rev),
                time_us,
                commit: None,
                ops: vec![RepoOp {
                    action,
                    collection,
                    rkey,
                    cid,
                    record_bytes,
                }],
                too_big: false,
            })
        }
        Some("identity") => Ok(LiveEvent {
            time_us,
            ..non_commit(LiveEventKind::Identity, did)
        }),
        Some("account") => Ok(LiveEvent {
            time_us,
            ..non_commit(LiveEventKind::Account, did)
        }),
        _ => Ok(LiveEvent {
            time_us,
            ..non_commit(LiveEventKind::Other, did)
        }),
    }
}

fn non_commit(kind: LiveEventKind, did: Option<String>) -> LiveEvent {
    LiveEvent {
        kind,
        did,
        seq: None,
        rev: None,
        time_us: None,
        commit: None,
        ops: Vec::new(),
        too_big: false,
    }
}

/// Convert a Jetstream JSON record to a DAG-CBOR [`Value`], reversing
/// the atproto JSON conventions (`$link` / `$bytes` singleton objects
/// become links / byte strings) at any depth.
fn jetstream_record_to_value(json: &Json) -> Result<Value> {
    if let Json::Object(map) = json {
        if map.len() == 1 {
            if let Some(link) = map.get("$link").and_then(Json::as_str) {
                return Ok(Value::Link(Cid::parse(link)?));
            }
            if let Some(bytes) = map.get("$bytes").and_then(Json::as_str) {
                let decoded = data_encoding::BASE64
                    .decode(bytes.as_bytes())
                    .map_err(|e| {
                        Error::Live(format!("jetstream record has invalid $bytes base64: {e}"))
                    })?;
                return Ok(Value::Bytes(decoded));
            }
        }
        let mut entries = Vec::with_capacity(map.len());
        for (key, item) in map {
            entries.push((key.clone(), jetstream_record_to_value(item)?));
        }
        return Ok(Value::Map(entries));
    }
    match json {
        Json::Array(items) => Ok(Value::Array(
            items
                .iter()
                .map(jetstream_record_to_value)
                .collect::<Result<Vec<_>>>()?,
        )),
        _ => Value::from_json(json),
    }
}

/// Parse one `subscribeRepos` firehose frame (header + body, the two
/// DAG-CBOR values a websocket message carries) into a normalized
/// event. For `#commit` frames the record bytes are recovered from
/// the frame's CAR slice, whose block hashes the CAR reader verifies.
///
/// # Errors
/// Returns a CBOR error on malformed frames and [`Error::Live`] on a
/// structurally invalid event.
pub fn parse_firehose_frame(frame: &[u8]) -> Result<LiveEvent> {
    let (header, consumed) = Value::decode(frame)?;
    let (body, _) = Value::decode(&frame[consumed..])?;
    let header_type = header.get("t").and_then(|v| v.as_text().ok());
    match header_type {
        Some("#commit") => parse_firehose_commit(&body),
        Some("#identity") => Ok(non_commit(
            LiveEventKind::Identity,
            text_field(&body, "did")?,
        )),
        Some("#account" | "#handle") => Ok(non_commit(
            LiveEventKind::Account,
            text_field(&body, "did")?,
        )),
        Some("#info") => Ok(non_commit(LiveEventKind::Info, None)),
        _ => Ok(non_commit(LiveEventKind::Other, None)),
    }
}

fn text_field(body: &Value, name: &str) -> Result<Option<String>> {
    match body.get(name) {
        Some(value) => Ok(Some(
            value
                .as_text()
                .map_err(|e| Error::Live(format!("firehose body has bad `{name}`: {e}")))?
                .to_string(),
        )),
        None => Ok(None),
    }
}

fn parse_firehose_commit(body: &Value) -> Result<LiveEvent> {
    let did = text_field(body, "repo")?;
    let rev = text_field(body, "rev")?;
    let seq = match body.get("seq") {
        Some(value) => Some(
            value
                .as_int()
                .map_err(|e| Error::Live(format!("commit event has bad `seq`: {e}")))?,
        ),
        None => None,
    };
    let commit = match body.get("commit") {
        Some(value) => Some(
            value
                .as_link()
                .map_err(|e| Error::Live(format!("commit event has bad `commit`: {e}")))?,
        ),
        None => None,
    };
    let too_big = matches!(body.get("tooBig"), Some(Value::Bool(true)));
    // The blocks CAR slice is read (and its block hashes verified)
    // even for tooBig frames, but its ops are only recovered when the
    // frame is complete enough to apply.
    let blocks = match body.get("blocks") {
        Some(value) => Some(
            value
                .as_bytes()
                .map_err(|e| Error::Live(format!("commit event has bad `blocks`: {e}")))?
                .to_vec(),
        ),
        None => None,
    };
    let car = match &blocks {
        Some(bytes) if !bytes.is_empty() => Some(CarArchive::read(bytes)?),
        _ => None,
    };
    let block_map = car.as_ref().map(|archive| archive.block_map());
    let mut ops = Vec::new();
    if let Some(ops_value) = body.get("ops") {
        let ops_array = match ops_value {
            Value::Array(items) => items,
            other => {
                return Err(Error::Live(format!(
                    "commit event `ops` is not an array: {other:?}"
                )));
            }
        };
        for op in ops_array {
            let action = LiveOpAction::parse(
                op.get("action")
                    .ok_or_else(|| Error::Live("commit op has no `action`".into()))?
                    .as_text()
                    .map_err(|e| Error::Live(format!("commit op has bad `action`: {e}")))?,
            )?;
            let path = op
                .get("path")
                .ok_or_else(|| Error::Live("commit op has no `path`".into()))?
                .as_text()
                .map_err(|e| Error::Live(format!("commit op has bad `path`: {e}")))?;
            let (collection, rkey) = path.split_once('/').ok_or_else(|| {
                Error::Live(format!("commit op path {path:?} is not collection/rkey"))
            })?;
            let cid = match op.get("cid") {
                None | Some(Value::Null) => None,
                Some(value) => Some(
                    value
                        .as_link()
                        .map_err(|e| Error::Live(format!("commit op has bad `cid`: {e}")))?,
                ),
            };
            let record_bytes = match (cid, &block_map) {
                (Some(cid), Some(block_map)) => block_map.get(&cid).map(|bytes| bytes.to_vec()),
                _ => None,
            };
            ops.push(RepoOp {
                action,
                collection: collection.to_string(),
                rkey: rkey.to_string(),
                cid,
                record_bytes,
            });
        }
    }
    Ok(LiveEvent {
        kind: LiveEventKind::Commit,
        did,
        seq,
        rev,
        time_us: None,
        commit,
        ops,
        too_big,
    })
}

/// Build the relay `com.atproto.sync.subscribeRepos` subscription URL
/// for a per-account follow: the relay base (e.g.
/// `https://bsky.network`), an optional resume `cursor` (a relay
/// `seq`), and the followed DIDs as `wantedDids` filters.
#[must_use]
pub fn subscribe_repos_url(relay: &str, cursor: Option<i64>, wanted_dids: &[&str]) -> String {
    let mut url = format!(
        "{}/xrpc/com.atproto.sync.subscribeRepos",
        relay.trim_end_matches('/')
    );
    let mut params: Vec<String> = Vec::new();
    if let Some(cursor) = cursor {
        params.push(format!("cursor={cursor}"));
    }
    for did in wanted_dids {
        params.push(format!("wantedDids={}", url_encode(did)));
    }
    if !params.is_empty() {
        url.push('?');
        url.push_str(&params.join("&"));
    }
    url
}

/// Build a Jetstream subscription URL for a per-account follow: the
/// Jetstream endpoint (e.g. `wss://jetstream2.us-east.bsky.network/subscribe`),
/// the followed DIDs as `wantedDids`, and an optional resume cursor
/// (a Jetstream `time_us` timestamp).
#[must_use]
pub fn jetstream_url(endpoint: &str, cursor: Option<i64>, wanted_dids: &[&str]) -> String {
    let mut params: Vec<String> = Vec::new();
    for did in wanted_dids {
        params.push(format!("wantedDids={}", url_encode(did)));
    }
    if let Some(cursor) = cursor {
        params.push(format!("cursor={cursor}"));
    }
    if params.is_empty() {
        endpoint.to_string()
    } else {
        format!("{endpoint}?{}", params.join("&"))
    }
}

/// What one [`LiveFollow::apply_event`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveReport {
    /// Records written (creates and updates).
    pub put: usize,
    /// Records removed (deletes).
    pub deleted: usize,
    /// True when the event was not applied because it does not concern
    /// the followed DID or is not a commit event.
    pub filtered: bool,
    /// True when the event was a repeat delivery of a Jetstream event
    /// the follow has already applied (its `time_us` is not past the
    /// follow's Jetstream cursor) and was skipped without touching the
    /// store.
    pub duplicate: bool,
}

/// One DID's persisted live-follow progress: the ordering boundary
/// a follow reached — the last commit `rev` applied and the resume
/// cursors — kept separately from the verified snapshot manifest, so
/// live-derived state is never relabelled as verified provenance.
///
/// The store checkpoints this after an event's mutations have been
/// applied, never ahead of them: on a later invocation
/// [`LiveFollow::resume`] restores the boundary, and an event the
/// checkpoint already covers is recognised as a duplicate or a
/// regression rather than applied again. A failed event or store
/// write leaves the checkpoint at the previous event, and
/// re-delivering the failed event replays its full op list (puts are
/// replaces, deletes are idempotent — the same retry contract as
/// [`LiveFollow::apply_event`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveFollowProgress {
    /// The DID the progress belongs to.
    pub did: String,
    /// The last commit `rev` applied, if any.
    pub last_rev: Option<String>,
    /// The last relay `seq` applied, if any (the firehose resume cursor).
    pub last_seq: Option<i64>,
    /// The `time_us` of the last commit event applied, if any (the
    /// Jetstream resume cursor).
    pub last_time_us: Option<i64>,
}

/// A per-account live follow: the state one filtered subscription
/// carries between events — the followed DID, the last commit `rev`
/// applied, and the resume cursor: the last relay `seq` (firehose) or
/// Jetstream `time_us` applied.
///
/// Events are applied in stream order. A firehose frame carries a
/// whole commit, so `rev` and `seq` must strictly increase across the
/// commit events applied for the followed DID. A Jetstream event
/// carries one operation of a commit, so its identity is `time_us`,
/// not `rev`: the next operation of the commit the follow last applied
/// shares that commit's `rev` and applies, an event whose `time_us` is
/// not past the follow's cursor is a repeat delivery and is skipped
/// (reported `duplicate`), and an older `rev` is still rejected. A
/// follow seeded from a snapshot's `rev` alone has no Jetstream cursor,
/// so an event at the snapshot's own `rev` is still a regression. A
/// regression is rejected before the store is touched, so a replayed
/// or rewound stream cannot silently roll the mirror back. State
/// advances only after an event's ops are all applied; a store
/// failure partway leaves the state at the previous event, and
/// re-applying the failed event replays its full op list (puts are
/// replaces, deletes are idempotent — the same retry contract as
/// [`crate::apply::apply_ingest`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveFollow {
    /// The DID being followed.
    pub did: String,
    /// The last commit `rev` applied, if any.
    pub last_rev: Option<String>,
    /// The last relay `seq` applied, if any (the firehose resume cursor).
    pub last_seq: Option<i64>,
    /// The `time_us` of the last commit event applied, `None` when that
    /// event carried none (the Jetstream resume cursor). It is set
    /// together with `last_rev`, so when it is `Some` the follow is
    /// inside the Jetstream commit `last_rev` names.
    pub last_time_us: Option<i64>,
}

impl LiveFollow {
    /// Start a follow for `did`, optionally resuming from a previous
    /// follow's `last_rev` / `last_seq`.
    #[must_use]
    pub fn new(did: &str, last_rev: Option<String>, last_seq: Option<i64>) -> Self {
        Self {
            did: did.to_string(),
            last_rev,
            last_seq,
            last_time_us: None,
        }
    }

    /// The cursor to resume the subscription from, if a commit event
    /// has been applied: the relay `seq` for a firehose follow, the
    /// `time_us` for a Jetstream one.
    #[must_use]
    pub fn resume_cursor(&self) -> Option<i64> {
        self.last_seq.or(self.last_time_us)
    }

    /// This follow's state as persistable [`LiveFollowProgress`], for
    /// checkpointing after an event's store mutations have succeeded.
    #[must_use]
    pub fn progress(&self) -> LiveFollowProgress {
        LiveFollowProgress {
            did: self.did.clone(),
            last_rev: self.last_rev.clone(),
            last_seq: self.last_seq,
            last_time_us: self.last_time_us,
        }
    }

    /// Resume a follow for `did` from the last verified snapshot's
    /// `rev` and the progress earlier invocations persisted.
    ///
    /// Progress at or ahead of the snapshot restores its `rev` and
    /// both cursors: the boundary a previous invocation reached keeps
    /// governing, so a re-delivered older event is recognised as a
    /// duplicate or a regression instead of being applied again.
    /// Progress behind the snapshot is stale — a full CAR ingest has
    /// overtaken it — and is discarded: the follow seeds from the
    /// snapshot's `rev` alone, exactly as a follow with no persisted
    /// progress does. Progress recorded for another DID is likewise
    /// discarded.
    #[must_use]
    pub fn resume(
        did: &str,
        snapshot_rev: Option<String>,
        progress: Option<LiveFollowProgress>,
    ) -> Self {
        let mut follow = Self::new(did, snapshot_rev.clone(), None);
        if let Some(progress) = progress {
            let stale = progress.did != did
                || match (&progress.last_rev, &snapshot_rev) {
                    (Some(progress_rev), Some(snapshot_rev)) => progress_rev < snapshot_rev,
                    (None, Some(_)) => true,
                    _ => false,
                };
            if !stale {
                if progress.last_rev.is_some() {
                    follow.last_rev = progress.last_rev;
                }
                follow.last_seq = progress.last_seq;
                follow.last_time_us = progress.last_time_us;
            }
        }
        follow
    }

    /// Apply one normalized event into `store`.
    ///
    /// Non-commit events and events for other DIDs are filtered (a
    /// no-op report with `filtered: true`) — a relay subscription is
    /// network-wide unless the relay honours `wantedDids`, so the
    /// filter is enforced here, not trusted to the subscription.
    /// Creates/updates store the op's record verbatim, but only after
    /// its bytes hash to the op's CID; deletes remove the local copy,
    /// honouring the deletion policy of the earlier slices.
    ///
    /// # Errors
    /// Returns [`Error::Live`] for a `tooBig` commit (fall back to a
    /// full ingest), a create/update op missing its record bytes or
    /// CID, or record bytes that do not hash to the op's CID;
    /// [`Error::RevRegression`] on a `rev` that does not follow the
    /// last one applied (see [`LiveFollow`] for the Jetstream rule);
    /// and the store's error on a backend failure.
    pub fn apply_event(
        &mut self,
        store: &mut dyn RecordStore,
        event: &LiveEvent,
    ) -> Result<LiveReport> {
        if event.kind != LiveEventKind::Commit || event.did.as_deref() != Some(self.did.as_str()) {
            return Ok(LiveReport {
                put: 0,
                deleted: 0,
                filtered: true,
                duplicate: false,
            });
        }
        if event.too_big {
            return Err(Error::Live(format!(
                "commit {} for {} is marked tooBig; its op list is incomplete — fall back to a full CAR ingest",
                event.rev.as_deref().unwrap_or("<unknown rev>"),
                self.did
            )));
        }
        if let (Some(last), Some(new)) = (self.last_time_us, event.time_us) {
            if new <= last {
                return Ok(LiveReport {
                    put: 0,
                    deleted: 0,
                    filtered: false,
                    duplicate: true,
                });
            }
        }
        if let (Some(last), Some(new)) = (&self.last_rev, &event.rev) {
            // A later Jetstream event of the commit the follow last
            // applied from Jetstream shares its rev; anything else at an
            // equal or older rev is a regression.
            let same_commit = event.time_us.is_some() && self.last_time_us.is_some();
            if new.as_str() < last.as_str() || (new == last && !same_commit) {
                return Err(Error::RevRegression {
                    prev: last.clone(),
                    new: new.clone(),
                });
            }
        }
        if let (Some(last), Some(new)) = (self.last_seq, event.seq) {
            if new <= last {
                return Err(Error::Live(format!(
                    "seq regression: previous seq {last}, new seq {new}"
                )));
            }
        }
        let mut report = LiveReport {
            put: 0,
            deleted: 0,
            filtered: false,
            duplicate: false,
        };
        for op in &event.ops {
            match op.action {
                LiveOpAction::Delete => {
                    store.delete_record(&self.did, &op.collection, &op.rkey)?;
                    report.deleted += 1;
                }
                LiveOpAction::Create | LiveOpAction::Update => {
                    let cid = op.cid.ok_or_else(|| {
                        Error::Live(format!(
                            "live op for {}/{} has no CID",
                            op.collection, op.rkey
                        ))
                    })?;
                    let bytes = op.record_bytes.as_ref().ok_or_else(|| {
                        Error::Live(format!(
                            "live op for {}/{} carries no record block for {cid}",
                            op.collection, op.rkey
                        ))
                    })?;
                    let actual = Cid::for_bytes(bytes);
                    if actual != cid {
                        return Err(Error::Live(format!(
                            "live op record for {}/{} hashes to {actual}, not the op CID {cid}; not stored",
                            op.collection, op.rkey
                        )));
                    }
                    let value = Value::decode_exact(bytes).map_err(|e| {
                        Error::Live(format!(
                            "live op record for {}/{} does not decode: {e}",
                            op.collection, op.rkey
                        ))
                    })?;
                    store.put_record(
                        &self.did,
                        &StoredRecord {
                            collection: op.collection.clone(),
                            rkey: op.rkey.clone(),
                            cid,
                            bytes: bytes.clone(),
                            value,
                        },
                    )?;
                    report.put += 1;
                }
            }
        }
        if event.rev.is_some() {
            self.last_rev = event.rev.clone();
            self.last_time_us = event.time_us;
        }
        if event.seq.is_some() {
            self.last_seq = event.seq;
        }
        Ok(report)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::apply::{MemoryRecordStore, value_to_json};

    const DID: &str = "did:plc:livesubject";
    const REV1: &str = "3jzfcijpj2z2a";
    const REV2: &str = "3jzfcijpj2z2b";

    fn record_value(text: &str) -> Value {
        // Keys in canonical DAG-CBOR order (encoded-key sort: "text"
        // before "$type"), so the value decoded back from the stored
        // canonical bytes compares equal.
        Value::Map(vec![
            ("text".to_string(), Value::Text(text.to_string())),
            (
                "$type".to_string(),
                Value::Text("app.bsky.feed.post".to_string()),
            ),
        ])
    }

    /// A Jetstream commit message with a fresh, increasing `time_us`,
    /// as Jetstream's sequencer stamps every event it emits.
    fn jetstream_commit(
        did: &str,
        rev: &str,
        operation: &str,
        rkey: &str,
        record: Option<&Value>,
    ) -> Vec<u8> {
        static NEXT_TIME_US: std::sync::atomic::AtomicI64 =
            std::sync::atomic::AtomicI64::new(1_700_000_000_000_000);
        let time_us = NEXT_TIME_US.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        jetstream_commit_at(did, rev, operation, rkey, record, time_us)
    }

    fn jetstream_commit_at(
        did: &str,
        rev: &str,
        operation: &str,
        rkey: &str,
        record: Option<&Value>,
        time_us: i64,
    ) -> Vec<u8> {
        let mut commit = serde_json::json!({
            "rev": rev,
            "operation": operation,
            "collection": "app.bsky.feed.post",
            "rkey": rkey,
        });
        if let Some(record) = record {
            let bytes = record.encode_canonical().unwrap();
            commit["record"] = value_to_json(record);
            commit["cid"] = serde_json::Value::String(Cid::for_bytes(&bytes).to_string());
        }
        serde_json::to_vec(&serde_json::json!({
            "did": did,
            "time_us": time_us,
            "kind": "commit",
            "commit": commit,
        }))
        .unwrap()
    }

    /// Oracle: a Jetstream create event parses and applies — the
    /// store holds the record verbatim, its bytes hashing to the CID
    /// the event named — and the follow state records the rev.
    #[test]
    fn jetstream_create_applies_a_verified_record() {
        let record = record_value("hello live");
        let message = jetstream_commit(DID, REV1, "create", "rec1", Some(&record));
        let event = parse_jetstream_event(&message).unwrap();
        assert_eq!(event.kind, LiveEventKind::Commit);
        assert_eq!(event.rev.as_deref(), Some(REV1));

        let mut follow = LiveFollow::new(DID, None, None);
        let mut store = MemoryRecordStore::new();
        let report = follow.apply_event(&mut store, &event).unwrap();
        assert_eq!(
            report,
            LiveReport {
                put: 1,
                deleted: 0,
                filtered: false,
                duplicate: false,
            }
        );
        assert_eq!(follow.last_rev.as_deref(), Some(REV1));
        let stored = store.list_records(DID).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].value, record);
        assert_eq!(Cid::for_bytes(&stored[0].bytes), stored[0].cid);
    }

    /// Oracle: a Jetstream record carrying a `$link` converts back to
    /// a CID link, so its canonical encoding — and therefore its CID
    /// check — round-trips.
    #[test]
    fn jetstream_record_with_a_link_roundtrips_its_cid() {
        let target = Cid::for_bytes(b"parent post");
        // Canonical key order: "text", "$type", "reply".
        let record = Value::Map(vec![
            ("text".to_string(), Value::Text("a reply".to_string())),
            (
                "$type".to_string(),
                Value::Text("app.bsky.feed.post".to_string()),
            ),
            (
                "reply".to_string(),
                Value::Map(vec![("parent".to_string(), Value::Link(target))]),
            ),
        ]);
        let message = jetstream_commit(DID, REV1, "create", "rec9", Some(&record));
        let event = parse_jetstream_event(&message).unwrap();
        let mut follow = LiveFollow::new(DID, None, None);
        let mut store = MemoryRecordStore::new();
        follow.apply_event(&mut store, &event).unwrap();
        assert_eq!(store.list_records(DID).unwrap()[0].value, record);
    }

    /// Oracle: an update replaces, a delete removes, events for other
    /// DIDs and non-commit events are filtered, and a rev regression
    /// is rejected leaving the store untouched.
    #[test]
    fn jetstream_update_delete_filtering_and_rev_regression() {
        let mut follow = LiveFollow::new(DID, None, None);
        let mut store = MemoryRecordStore::new();
        follow
            .apply_event(
                &mut store,
                &parse_jetstream_event(&jetstream_commit(
                    DID,
                    REV1,
                    "create",
                    "rec1",
                    Some(&record_value("v1")),
                ))
                .unwrap(),
            )
            .unwrap();

        // Other DID: filtered, nothing stored under it.
        let foreign = parse_jetstream_event(&jetstream_commit(
            "did:plc:someoneelse",
            REV1,
            "create",
            "rec1",
            Some(&record_value("foreign")),
        ))
        .unwrap();
        assert!(follow.apply_event(&mut store, &foreign).unwrap().filtered);
        assert!(
            store
                .list_records("did:plc:someoneelse")
                .unwrap()
                .is_empty()
        );

        // Identity event: filtered.
        let identity = parse_jetstream_event(
            br#"{"did":"did:plc:livesubject","kind":"identity","identity":{"did":"did:plc:livesubject","handle":"alice.example.com"}}"#,
        )
        .unwrap();
        assert_eq!(identity.kind, LiveEventKind::Identity);
        assert!(follow.apply_event(&mut store, &identity).unwrap().filtered);

        // Update then delete at the following rev.
        follow
            .apply_event(
                &mut store,
                &parse_jetstream_event(&jetstream_commit(
                    DID,
                    REV2,
                    "update",
                    "rec1",
                    Some(&record_value("v2")),
                ))
                .unwrap(),
            )
            .unwrap();
        assert_eq!(
            store.list_records(DID).unwrap()[0]
                .value
                .get("text")
                .unwrap()
                .as_text()
                .unwrap(),
            "v2"
        );
        let delete =
            parse_jetstream_event(&jetstream_commit(DID, REV1, "delete", "rec1", None)).unwrap();
        // A rev older than the last applied is a regression, and the
        // store is untouched.
        assert!(matches!(
            follow.apply_event(&mut store, &delete),
            Err(Error::RevRegression { .. })
        ));
        assert_eq!(store.list_records(DID).unwrap().len(), 1);
        let delete2 = parse_jetstream_event(&jetstream_commit(
            DID,
            "3jzfcijpj2z2c",
            "delete",
            "rec1",
            None,
        ))
        .unwrap();
        let report = follow.apply_event(&mut store, &delete2).unwrap();
        assert_eq!(report.deleted, 1);
        assert!(store.list_records(DID).unwrap().is_empty());
    }

    fn current(store: &MemoryRecordStore) -> std::collections::BTreeMap<String, Value> {
        store
            .list_records(DID)
            .unwrap()
            .into_iter()
            .map(|record| (record.rkey, record.value))
            .collect()
    }

    /// Oracle (#20379, the issue's recipe): a follow resumed at REV1
    /// over records A and B applies both deletes of the REV2 commit,
    /// which Jetstream delivers as two events sharing that rev.
    #[test]
    fn jetstream_deletes_sharing_a_commit_rev_both_apply() {
        let mut store = MemoryRecordStore::new();
        for rkey in ["A", "B"] {
            let bytes = record_value(rkey).encode_canonical().unwrap();
            store
                .put_record(
                    DID,
                    &StoredRecord {
                        collection: "app.bsky.feed.post".to_string(),
                        rkey: rkey.to_string(),
                        cid: Cid::for_bytes(&bytes),
                        bytes,
                        value: record_value(rkey),
                    },
                )
                .unwrap();
        }
        let mut follow = LiveFollow::new(DID, Some(REV1.to_string()), None);
        for message in [
            br#"{"did":"did:plc:livesubject","time_us":1700000000000000,"kind":"commit","commit":{"rev":"3jzfcijpj2z2b","operation":"delete","collection":"app.bsky.feed.post","rkey":"A"}}"#.as_slice(),
            br#"{"did":"did:plc:livesubject","time_us":1700000000000001,"kind":"commit","commit":{"rev":"3jzfcijpj2z2b","operation":"delete","collection":"app.bsky.feed.post","rkey":"B"}}"#.as_slice(),
        ] {
            let event = parse_jetstream_event(message).unwrap();
            assert_eq!(follow.apply_event(&mut store, &event).unwrap().deleted, 1);
        }
        assert!(current(&store).is_empty());
        assert_eq!(follow.last_rev.as_deref(), Some(REV2));
        assert_eq!(follow.resume_cursor(), Some(1_700_000_000_000_001));
    }

    /// Oracle (#20379): the creates, update and delete of one commit
    /// share its rev and all apply; the store equals the earlier state
    /// plus every accepted operation.
    #[test]
    fn jetstream_operations_sharing_a_commit_rev_all_apply() {
        let mut follow = LiveFollow::new(DID, None, None);
        let mut store = MemoryRecordStore::new();
        // Commit REV1 creates A and B: two events, one rev.
        for rkey in ["A", "B"] {
            let event = parse_jetstream_event(&jetstream_commit(
                DID,
                REV1,
                "create",
                rkey,
                Some(&record_value(rkey)),
            ))
            .unwrap();
            assert_eq!(follow.apply_event(&mut store, &event).unwrap().put, 1);
        }
        // Commit REV2 updates A, deletes B and creates C.
        let mut last_time_us = None;
        for message in [
            jetstream_commit(DID, REV2, "update", "A", Some(&record_value("A2"))),
            jetstream_commit(DID, REV2, "delete", "B", None),
            jetstream_commit(DID, REV2, "create", "C", Some(&record_value("C"))),
        ] {
            let event = parse_jetstream_event(&message).unwrap();
            let report = follow.apply_event(&mut store, &event).unwrap();
            assert!(!report.filtered && !report.duplicate);
            last_time_us = event.time_us;
        }
        assert_eq!(
            current(&store),
            std::collections::BTreeMap::from([
                ("A".to_string(), record_value("A2")),
                ("C".to_string(), record_value("C")),
            ])
        );
        assert_eq!(follow.last_rev.as_deref(), Some(REV2));
        assert_eq!(follow.resume_cursor(), last_time_us);
    }

    /// Oracle (#20379): a reconnect that redelivers events the follow
    /// already applied skips them by `time_us` without touching the
    /// store, the commit's next operation still applies, and an older
    /// rev is rejected even when its `time_us` is newer.
    #[test]
    fn jetstream_redelivery_is_skipped_and_older_revs_still_regress() {
        let mut follow = LiveFollow::new(DID, None, None);
        let mut store = MemoryRecordStore::new();
        let create_a = parse_jetstream_event(&jetstream_commit_at(
            DID,
            REV2,
            "create",
            "A",
            Some(&record_value("A")),
            10,
        ))
        .unwrap();
        let delete_a =
            parse_jetstream_event(&jetstream_commit_at(DID, REV2, "delete", "A", None, 11))
                .unwrap();
        let recreate_a = parse_jetstream_event(&jetstream_commit_at(
            DID,
            REV2,
            "create",
            "A",
            Some(&record_value("A again")),
            12,
        ))
        .unwrap();
        for event in [&create_a, &delete_a, &recreate_a] {
            follow.apply_event(&mut store, event).unwrap();
        }
        let applied = current(&store);
        assert_eq!(applied.len(), 1);

        // Replayed from an earlier cursor: each is a duplicate, and the
        // replayed delete does not roll the mirror back.
        for event in [&create_a, &delete_a, &recreate_a] {
            assert_eq!(
                follow.apply_event(&mut store, event).unwrap(),
                LiveReport {
                    put: 0,
                    deleted: 0,
                    filtered: false,
                    duplicate: true,
                }
            );
        }
        assert_eq!(current(&store), applied);

        // The commit's next operation applies after the replay.
        let create_b = parse_jetstream_event(&jetstream_commit_at(
            DID,
            REV2,
            "create",
            "B",
            Some(&record_value("B")),
            13,
        ))
        .unwrap();
        assert_eq!(follow.apply_event(&mut store, &create_b).unwrap().put, 1);
        assert_eq!(current(&store).len(), 2);

        // An older commit's operation is rejected despite its newer
        // time_us, and the store is untouched.
        let older = parse_jetstream_event(&jetstream_commit_at(DID, REV1, "delete", "B", None, 14))
            .unwrap();
        assert!(matches!(
            follow.apply_event(&mut store, &older),
            Err(Error::RevRegression { .. })
        ));
        assert_eq!(current(&store).len(), 2);
        assert_eq!(follow.resume_cursor(), Some(13));
    }

    /// Oracle: a Jetstream commit without the commit's `rev` is
    /// refused at parse time, so it can neither apply unordered nor
    /// slip past the follow's cursor.
    #[test]
    fn jetstream_commit_without_rev_is_refused() {
        let mut message: Json =
            serde_json::from_slice(&jetstream_commit(DID, REV1, "delete", "A", None)).unwrap();
        message["commit"].as_object_mut().unwrap().remove("rev");
        assert!(matches!(
            parse_jetstream_event(&serde_json::to_vec(&message).unwrap()),
            Err(Error::Live(_))
        ));
    }

    /// Oracle (#20379): a follow seeded from a snapshot's rev has no
    /// Jetstream cursor, so an event at the snapshot's own rev is still
    /// a regression rather than a reopened commit.
    #[test]
    fn jetstream_event_at_the_snapshot_rev_is_still_a_regression() {
        let mut follow = LiveFollow::new(DID, Some(REV1.to_string()), None);
        let mut store = MemoryRecordStore::new();
        let event = parse_jetstream_event(&jetstream_commit(
            DID,
            REV1,
            "create",
            "A",
            Some(&record_value("A")),
        ))
        .unwrap();
        assert!(matches!(
            follow.apply_event(&mut store, &event),
            Err(Error::RevRegression { .. })
        ));
        assert!(current(&store).is_empty());
        assert_eq!(follow.last_time_us, None);
    }

    /// Oracle: a Jetstream event whose record does not hash to the
    /// CID it names is rejected and never stored.
    #[test]
    fn jetstream_forged_cid_is_rejected() {
        let mut message: Json = serde_json::from_slice(&jetstream_commit(
            DID,
            REV1,
            "create",
            "rec1",
            Some(&record_value("real")),
        ))
        .unwrap();
        message["commit"]["cid"] = Json::String(Cid::for_bytes(b"some other record").to_string());
        let event = parse_jetstream_event(&serde_json::to_vec(&message).unwrap()).unwrap();
        let mut follow = LiveFollow::new(DID, None, None);
        let mut store = MemoryRecordStore::new();
        assert!(matches!(
            follow.apply_event(&mut store, &event),
            Err(Error::Live(_))
        ));
        assert!(store.list_records(DID).unwrap().is_empty());
        assert_eq!(follow.last_rev, None);
    }

    fn firehose_commit_frame(
        rev: &str,
        seq: i64,
        action: &str,
        rkey: &str,
        record: Option<&Value>,
    ) -> Vec<u8> {
        firehose_commit_frame_too_big(rev, seq, action, rkey, record, false)
    }

    fn firehose_commit_frame_too_big(
        rev: &str,
        seq: i64,
        action: &str,
        rkey: &str,
        record: Option<&Value>,
        too_big: bool,
    ) -> Vec<u8> {
        let mut blocks: Vec<(Cid, Vec<u8>)> = Vec::new();
        let (cid_value, car_bytes) = match record {
            Some(record) => {
                let bytes = record.encode_canonical().unwrap();
                let cid = Cid::for_bytes(&bytes);
                blocks.push((cid, bytes));
                (
                    Value::Link(cid),
                    CarArchive::write(&[cid], &blocks).unwrap(),
                )
            }
            None => (Value::Null, Vec::new()),
        };
        let body = Value::Map(vec![
            ("seq".to_string(), Value::Int(seq)),
            ("rebase".to_string(), Value::Bool(false)),
            ("tooBig".to_string(), Value::Bool(too_big)),
            ("repo".to_string(), Value::Text(DID.to_string())),
            (
                "commit".to_string(),
                Value::Link(Cid::for_bytes(b"the commit block")),
            ),
            ("rev".to_string(), Value::Text(rev.to_string())),
            ("since".to_string(), Value::Null),
            ("blocks".to_string(), Value::Bytes(car_bytes)),
            (
                "ops".to_string(),
                Value::Array(vec![Value::Map(vec![
                    ("action".to_string(), Value::Text(action.to_string())),
                    (
                        "path".to_string(),
                        Value::Text(format!("app.bsky.feed.post/{rkey}")),
                    ),
                    ("cid".to_string(), cid_value),
                ])]),
            ),
            (
                "time".to_string(),
                Value::Text("2026-11-30T00:00:00.000Z".to_string()),
            ),
        ]);
        let header = Value::Map(vec![
            ("op".to_string(), Value::Int(1)),
            ("t".to_string(), Value::Text("#commit".to_string())),
        ]);
        let mut frame = header.encode_canonical().unwrap();
        frame.extend_from_slice(&body.encode_canonical().unwrap());
        frame
    }

    /// Oracle: a multi-block CAR frame resolves each operation's bytes by
    /// CID through the frame's block index; an absent CID has no record bytes.
    #[test]
    fn firehose_commit_frame_resolves_multiple_ops_from_indexed_blocks() {
        let first = record_value("first indexed record");
        let second = record_value("second indexed record");
        let unrelated = record_value("not referenced by an operation");
        let first_bytes = first.encode_canonical().unwrap();
        let second_bytes = second.encode_canonical().unwrap();
        let unrelated_bytes = unrelated.encode_canonical().unwrap();
        let first_cid = Cid::for_bytes(&first_bytes);
        let second_cid = Cid::for_bytes(&second_bytes);
        let unrelated_cid = Cid::for_bytes(&unrelated_bytes);
        let missing_cid = Cid::for_bytes(b"missing record block");
        let car_bytes = CarArchive::write(
            &[first_cid],
            &[
                (first_cid, first_bytes.clone()),
                (second_cid, second_bytes.clone()),
                (unrelated_cid, unrelated_bytes),
            ],
        )
        .unwrap();
        let op = |action: &str, rkey: &str, cid: Cid| {
            Value::Map(vec![
                ("action".to_string(), Value::Text(action.to_string())),
                (
                    "path".to_string(),
                    Value::Text(format!("app.bsky.feed.post/{rkey}")),
                ),
                ("cid".to_string(), Value::Link(cid)),
            ])
        };
        let body = Value::Map(vec![
            ("seq".to_string(), Value::Int(44)),
            ("rebase".to_string(), Value::Bool(false)),
            ("tooBig".to_string(), Value::Bool(false)),
            ("repo".to_string(), Value::Text(DID.to_string())),
            (
                "commit".to_string(),
                Value::Link(Cid::for_bytes(b"the commit block")),
            ),
            ("rev".to_string(), Value::Text(REV1.to_string())),
            ("since".to_string(), Value::Null),
            ("blocks".to_string(), Value::Bytes(car_bytes)),
            (
                "ops".to_string(),
                Value::Array(vec![
                    op("create", "first", first_cid),
                    op("create", "second", second_cid),
                    op("create", "missing", missing_cid),
                ]),
            ),
            (
                "time".to_string(),
                Value::Text("2026-11-30T00:00:00.000Z".to_string()),
            ),
        ]);
        let header = Value::Map(vec![
            ("op".to_string(), Value::Int(1)),
            ("t".to_string(), Value::Text("#commit".to_string())),
        ]);
        let mut frame = header.encode_canonical().unwrap();
        frame.extend_from_slice(&body.encode_canonical().unwrap());

        let event = parse_firehose_frame(&frame).unwrap();
        assert_eq!(event.ops.len(), 3);
        assert_eq!(event.ops[0].cid, Some(first_cid));
        assert_eq!(
            event.ops[0].record_bytes.as_deref(),
            Some(first_bytes.as_slice())
        );
        assert_eq!(event.ops[1].cid, Some(second_cid));
        assert_eq!(
            event.ops[1].record_bytes.as_deref(),
            Some(second_bytes.as_slice())
        );
        assert_eq!(event.ops[2].cid, Some(missing_cid));
        assert_eq!(event.ops[2].record_bytes, None);
    }

    /// Oracle: a firehose `#commit` frame parses — ops recovered with
    /// their record bytes from the CAR slice — and applies into the
    /// store; the follow's resume cursor is the frame's seq, and a
    /// replayed seq is rejected.
    #[test]
    fn firehose_commit_frame_applies_and_tracks_cursor() {
        let record = record_value("from the firehose");
        let frame = firehose_commit_frame(REV1, 42, "create", "rec1", Some(&record));
        let event = parse_firehose_frame(&frame).unwrap();
        assert_eq!(event.kind, LiveEventKind::Commit);
        assert_eq!(event.seq, Some(42));
        assert_eq!(event.ops.len(), 1);
        assert_eq!(event.ops[0].collection, "app.bsky.feed.post");
        assert_eq!(event.ops[0].rkey, "rec1");

        let mut follow = LiveFollow::new(DID, None, None);
        let mut store = MemoryRecordStore::new();
        let report = follow.apply_event(&mut store, &event).unwrap();
        assert_eq!(report.put, 1);
        assert_eq!(follow.resume_cursor(), Some(42));
        assert_eq!(store.list_records(DID).unwrap()[0].value, record);

        // A second frame at a following rev deletes the record.
        let delete_frame = firehose_commit_frame(REV2, 43, "delete", "rec1", None);
        let delete_event = parse_firehose_frame(&delete_frame).unwrap();
        let report = follow.apply_event(&mut store, &delete_event).unwrap();
        assert_eq!(report.deleted, 1);
        assert!(store.list_records(DID).unwrap().is_empty());

        // Replaying the delete frame regresses both rev and seq;
        // the rev check (documented first in apply_event) fires.
        assert!(matches!(
            follow.apply_event(&mut store, &delete_event),
            Err(Error::RevRegression { .. })
        ));
    }

    /// Oracle: a `#commit` frame marked tooBig is refused (its op
    /// list is incomplete), and an `#identity` frame parses as a
    /// filtered non-commit event.
    #[test]
    fn firehose_too_big_is_refused_and_identity_is_filtered() {
        let frame = firehose_commit_frame_too_big(
            REV1,
            7,
            "create",
            "rec1",
            Some(&record_value("x")),
            true,
        );
        let event = parse_firehose_frame(&frame).unwrap();
        assert!(event.too_big);
        let mut follow = LiveFollow::new(DID, None, None);
        let mut store = MemoryRecordStore::new();
        assert!(matches!(
            follow.apply_event(&mut store, &event),
            Err(Error::Live(_))
        ));
        assert!(store.list_records(DID).unwrap().is_empty());

        let header = Value::Map(vec![
            ("op".to_string(), Value::Int(1)),
            ("t".to_string(), Value::Text("#identity".to_string())),
        ]);
        let body = Value::Map(vec![
            ("did".to_string(), Value::Text(DID.to_string())),
            ("seq".to_string(), Value::Int(8)),
        ]);
        let mut identity_frame = header.encode_canonical().unwrap();
        identity_frame.extend_from_slice(&body.encode_canonical().unwrap());
        let identity = parse_firehose_frame(&identity_frame).unwrap();
        assert_eq!(identity.kind, LiveEventKind::Identity);
        assert!(follow.apply_event(&mut store, &identity).unwrap().filtered);
    }

    /// Oracle: the subscription URL builders carry the cursor and the
    /// wanted-DID filters, percent-encoded, for both wire shapes.
    #[test]
    fn subscription_urls_carry_cursor_and_wanted_dids() {
        assert_eq!(
            subscribe_repos_url("https://bsky.network/", Some(42), &[DID]),
            "https://bsky.network/xrpc/com.atproto.sync.subscribeRepos?cursor=42&wantedDids=did%3Aplc%3Alivesubject"
        );
        assert_eq!(
            subscribe_repos_url("https://bsky.network", None, &[]),
            "https://bsky.network/xrpc/com.atproto.sync.subscribeRepos"
        );
        assert_eq!(
            jetstream_url(
                "wss://jetstream2.us-east.bsky.network/subscribe",
                Some(1_700_000_000_000_000),
                &[DID]
            ),
            "wss://jetstream2.us-east.bsky.network/subscribe?wantedDids=did%3Aplc%3Alivesubject&cursor=1700000000000000"
        );
    }

    /// Oracle (#22077, the issue's recipe at the follow boundary):
    /// invocation one applies a delete of A at REV2 and a recreate of
    /// A at REV3; a follow resumed from the first invocation's
    /// persisted progress — as a restarted CLI invocation seeds it —
    /// skips the re-delivered REV2 delete as a duplicate and rejects
    /// the same delete re-stamped with a fresh `time_us` as a rev
    /// regression, so the recreated record survives both replays.
    #[test]
    fn resumed_follow_rejects_stale_replay_across_invocations() {
        const REV3: &str = "3jzfcijpj2z2c";
        let mut store = MemoryRecordStore::new();
        let bytes = record_value("original").encode_canonical().unwrap();
        store
            .put_record(
                DID,
                &StoredRecord {
                    collection: "app.bsky.feed.post".to_string(),
                    rkey: "A".to_string(),
                    cid: Cid::for_bytes(&bytes),
                    bytes,
                    value: record_value("original"),
                },
            )
            .unwrap();

        // Invocation one, seeded from the snapshot's rev alone.
        let mut first = LiveFollow::new(DID, Some(REV1.to_string()), None);
        let delete_a =
            parse_jetstream_event(&jetstream_commit_at(DID, REV2, "delete", "A", None, 2_000))
                .unwrap();
        assert_eq!(first.apply_event(&mut store, &delete_a).unwrap().deleted, 1);
        let recreate_a = parse_jetstream_event(&jetstream_commit_at(
            DID,
            REV3,
            "create",
            "A",
            Some(&record_value("recreated")),
            2_001,
        ))
        .unwrap();
        assert_eq!(first.apply_event(&mut store, &recreate_a).unwrap().put, 1);
        // The progress round-trips through its persisted JSON form.
        let progress: LiveFollowProgress =
            serde_json::from_str(&serde_json::to_string(&first.progress()).unwrap()).unwrap();
        assert_eq!(progress.last_rev.as_deref(), Some(REV3));
        assert_eq!(progress.last_time_us, Some(2_001));

        // Invocation two: the snapshot still stands at REV1 (live
        // progress is not provenance), but the resumed boundary is
        // REV3 / time_us 2001.
        let mut second = LiveFollow::resume(DID, Some(REV1.to_string()), Some(progress));
        assert_eq!(second.last_rev.as_deref(), Some(REV3));
        assert_eq!(second.resume_cursor(), Some(2_001));
        assert_eq!(
            second.apply_event(&mut store, &delete_a).unwrap(),
            LiveReport {
                put: 0,
                deleted: 0,
                filtered: false,
                duplicate: true,
            }
        );
        let restamped =
            parse_jetstream_event(&jetstream_commit_at(DID, REV2, "delete", "A", None, 3_000))
                .unwrap();
        assert!(matches!(
            second.apply_event(&mut store, &restamped),
            Err(Error::RevRegression { .. })
        ));
        let stored = store.list_records(DID).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].value, record_value("recreated"));
    }

    /// Oracle (#22077): a resumed firehose follow keeps its `seq`
    /// boundary — replaying the checkpointed frame is rejected and
    /// the next frame applies — and progress a newer snapshot has
    /// overtaken is discarded on resume, cursors included.
    #[test]
    fn resumed_firehose_follow_keeps_seq_boundary_and_stale_progress_is_discarded() {
        let mut store = MemoryRecordStore::new();
        let mut first = LiveFollow::new(DID, None, None);
        let create = parse_firehose_frame(&firehose_commit_frame(
            REV1,
            42,
            "create",
            "rec1",
            Some(&record_value("from the firehose")),
        ))
        .unwrap();
        assert_eq!(first.apply_event(&mut store, &create).unwrap().put, 1);

        let mut second = LiveFollow::resume(DID, None, Some(first.progress()));
        assert_eq!(second.resume_cursor(), Some(42));
        assert!(second.apply_event(&mut store, &create).is_err());
        let delete =
            parse_firehose_frame(&firehose_commit_frame(REV2, 43, "delete", "rec1", None)).unwrap();
        assert_eq!(second.apply_event(&mut store, &delete).unwrap().deleted, 1);
        assert_eq!(second.resume_cursor(), Some(43));

        // A snapshot at REV2 overtakes progress checkpointed at REV1:
        // resume seeds from the snapshot alone, with no Jetstream
        // cursor, so an event at REV1 is a regression, not a reopen.
        let stale = LiveFollowProgress {
            did: DID.to_string(),
            last_rev: Some(REV1.to_string()),
            last_seq: None,
            last_time_us: Some(2_000),
        };
        let mut third = LiveFollow::resume(DID, Some(REV2.to_string()), Some(stale));
        assert_eq!(third.last_rev.as_deref(), Some(REV2));
        assert_eq!(third.last_time_us, None);
        assert_eq!(third.resume_cursor(), None);
        let old = parse_jetstream_event(&jetstream_commit_at(
            DID,
            REV1,
            "create",
            "A",
            Some(&record_value("A")),
            2_001,
        ))
        .unwrap();
        assert!(matches!(
            third.apply_event(&mut store, &old),
            Err(Error::RevRegression { .. })
        ));
    }
}
