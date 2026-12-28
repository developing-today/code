//! Paged graph.get for a native world. The host owns a private snapshot
//! of the authorized index. Guests receive only one checked ID page.
//! Wire order matches player/graph-stream.mjs and graph-pages.mjs.

use std::collections::BTreeSet;

use anyhow::{Context, Result, ensure};
use id_core::portable_graph::{cid, digest};
use serde::{Deserialize, Serialize};

use super::graph_reads::{Limits, token, want};
use crate::world::{WorldEvent, WorldEventKind, WorldProgram};
use crate::world_caps::MAX_EVENT_BYTES;

const FRAME: usize = 44 << 10;

/// A host-ordered, immutable local projection. External input must be
/// classified and filtered by the trusted index before pinning it.
pub struct Snapshot {
    query: String,
    items: Vec<String>,
    reference: String,
    size: usize,
}

impl Snapshot {
    /// Pin links, named targets or ranked search results in their original order.
    ///
    /// # Errors
    /// Refuses invalid queries, duplicate IDs and over-budget projections.
    pub fn pin(query: &str, items: Vec<String>, max_rows: usize) -> Result<Self> {
        ensure!(
            !query.bytes().any(|b| b < 32 || b == 127) && query.len() <= 512,
            "invalid query"
        );
        let (kind, term) = query.split_once(':').context("missing query kind")?;
        match kind {
            "links" => {
                digest(term)?;
            }
            "names" | "search"
                if !term
                    .trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
                    .is_empty() => {}
            _ => anyhow::bail!("unsupported page query"),
        }
        ensure!(items.len() <= max_rows, "projection too large");
        let mut seen = BTreeSet::new();
        for id in &items {
            digest(id)?;
            ensure!(seen.insert(id), "duplicate result");
        }
        let encoded = serde_json::to_vec(&("id.graph.results/v1", query, &items))?;
        Ok(Self {
            query: query.to_owned(),
            items,
            reference: cid(&encoded),
            size: encoded.len(),
        })
    }

    /// Content ID the guest must name and the host must independently grant.
    #[must_use]
    pub fn reference(&self) -> &str {
        &self.reference
    }
}

/// Scope and ceilings from the host. One mutable session serializes reads.
pub struct Grant<'a> {
    /// Private local projection, also retained for replay.
    pub snapshot: &'a Snapshot,
    /// Exact ID authorized by the admitted graph.get grant.
    pub object: &'a str,
    /// Publisher from the verified admission.
    pub publisher: &'a str,
    /// Admitted application.
    pub app: &'a str,
    /// Admitted build SHA-256.
    pub build_sha256: &'a str,
    /// Host token for this viewer and authorization context.
    pub policy: &'a str,
    /// Current public classification, membership, grant, deadline and
    /// endpoint eligibility for the given ID and admission.
    pub visible: &'a dyn Fn(&str) -> bool,
    /// Viewer-specific maximum number of results per request.
    pub max_page: usize,
    /// Host byte and effect ceilings.
    pub limits: Limits,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Cursor {
    context: String,
    position: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    #[serde(rename = "ref")]
    object: String,
    query: String,
    limit: usize,
    cursor: Option<Cursor>,
}

#[derive(Serialize, PartialEq)]
struct Position {
    query: String,
    limit: usize,
    snapshot: String,
    policy: String,
    position: Option<String>,
}

#[derive(Serialize, PartialEq)]
struct Binding {
    schema: &'static str,
    #[serde(flatten)]
    scope: Position,
}

#[derive(Serialize)]
struct Page<'a> {
    items: &'a [String],
    next: Option<String>,
}

#[derive(Serialize)]
struct Answer<'a> {
    items: &'a [String],
    cursor: Option<Cursor>,
}

struct Entry {
    id: String,
    binding: Binding,
    bytes: Vec<u8>,
    hash: String,
}

/// Host-private exact answer record. The receipt is kept independently.
#[derive(Default)]
pub struct Journal {
    entries: Vec<Entry>,
    /// Aggregate bytes of successfully delivered host events.
    pub input: usize,
    /// Total private page payload retained.
    pub output: usize,
    /// Page payload bytes charged, zero during replay.
    pub bandwidth: usize,
}

impl Journal {
    /// Compute the ordered worker journal reference, identical to the web host.
    ///
    /// # Errors
    /// Returns an error if an entry cannot be serialized.
    pub fn reference(&self) -> Result<String> {
        let rows: Vec<_> = self
            .entries
            .iter()
            .map(|e| (&e.id, &e.hash, &e.binding, 0))
            .collect();
        Ok(cid(&serde_json::to_vec(&(
            "id.graph.worker-journal/v1",
            rows,
        ))?))
    }
}

/// One private journal per run. A refused delivery terminates the session.
pub struct Session<'a> {
    grant: &'a Grant<'a>,
    policy: String,
    replay: Option<&'a Journal>,
    journal: Journal,
    failed: bool,
}

impl<'a> Session<'a> {
    /// Bind this session to one independently verified app and projection.
    ///
    /// # Errors
    /// Refuses malformed or inactive grants, bad receipts and invalid limits.
    pub fn open(grant: &'a Grant<'a>, replay: Option<(&'a Journal, &str)>) -> Result<Self> {
        ensure!(
            token(grant.policy)
                && token(grant.publisher)
                && token(grant.app)
                && grant.build_sha256.len() == 64
                && grant
                    .build_sha256
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
                && (grant.visible)(grant.object)
                && grant.snapshot.reference() == grant.object,
            "graph page grant denied"
        );
        let limits = grant.limits;
        ensure!(
            (1..=250).contains(&grant.max_page)
                && (1..=256).contains(&limits.effects)
                && limits.output <= 4 << 20
                && limits.input <= 1 << 20
                && limits.bandwidth <= 4 << 20
                && (FRAME..=16 << 20).contains(&limits.in_flight)
                && grant.snapshot.size as u64 <= limits.object,
            "invalid page limits"
        );
        if let Some((journal, reference)) = replay {
            ensure!(journal.reference()? == reference, "wrong receipt");
        }
        let policy = cid(&serde_json::to_vec(&[
            grant.publisher,
            grant.app,
            grant.build_sha256,
            grant.policy,
        ])?);
        Ok(Self {
            grant,
            policy: digest(&policy)?.to_owned(),
            replay: replay.map(|(journal, _)| journal),
            journal: Journal::default(),
            failed: false,
        })
    }

    /// Deliver the next outstanding page through the WorldProgram effect path.
    ///
    /// # Errors
    /// Refuses stale cursors, changed requests, mismatched receipts, withdrawn
    /// authority and budget exhaustion. A failed session must be discarded.
    pub fn answer(&mut self, program: &mut dyn WorldProgram) -> Result<()> {
        ensure!(!self.failed, "session stopped");
        self.failed = true;
        let grant = self.grant;
        let limits = grant.limits;
        let snapshot = grant.snapshot;
        let request = want(program)?;
        ensure!(
            (grant.visible)(grant.object) && request.args.get("cursor").is_some(),
            "page grant denied"
        );
        let args: Args = serde_json::from_value(request.args.clone())?;
        ensure!(
            args.object == grant.object
                && args.query == snapshot.query
                && (1..=grant.max_page).contains(&args.limit),
            "invalid page request"
        );
        let index = self.journal.entries.len();
        ensure!(index < limits.effects, "page effect limit");
        let scope = Position {
            query: args.query,
            limit: args.limit,
            snapshot: args.object,
            policy: self.policy.clone(),
            position: args.cursor.as_ref().map(|c| c.position.clone()),
        };
        let start = if let Some(cursor) = args.cursor {
            ensure!(
                cursor.position.len() <= 10 && cid(&serde_json::to_vec(&scope)?) == cursor.context,
                "cursor mismatch"
            );
            let offset: usize = cursor.position.parse()?;
            ensure!(
                offset != 0
                    && offset < snapshot.items.len()
                    && offset % args.limit == 0
                    && offset.to_string() == cursor.position,
                "invalid page offset"
            );
            offset
        } else {
            0
        };
        let end = start.saturating_add(args.limit).min(snapshot.items.len());
        let items = &snapshot.items[start..end];
        let next = (end < snapshot.items.len()).then(|| end.to_string());
        let eligible = || {
            (grant.visible)(grant.object)
                && items.iter().all(|id| (grant.visible)(id))
                && (grant.visible)(grant.object)
        };
        ensure!(eligible(), "page no longer visible");
        let binding = Binding {
            schema: "id.graph.page/v1",
            scope,
        };
        let page = Page { items, next };
        let bytes = serde_json::to_vec(&page)?;
        let hash = cid(&bytes);
        ensure!(
            bytes.len() <= FRAME && bytes.len() <= limits.output - self.journal.output,
            "page output limit"
        );
        if let Some(replay) = self.replay {
            let entry = replay.entries.get(index).context("missing page")?;
            ensure!(
                entry.id == request.id
                    && entry.binding == binding
                    && entry.hash == hash
                    && entry.bytes == bytes,
                "recorded page changed"
            );
        } else {
            ensure!(
                FRAME <= limits.bandwidth - self.journal.bandwidth,
                "page bandwidth limit"
            );
            self.journal.bandwidth += bytes.len();
        }
        let cursor = match page.next {
            Some(position) => {
                let next = Position {
                    query: binding.scope.query.clone(),
                    limit: args.limit,
                    snapshot: grant.object.to_owned(),
                    policy: self.policy.clone(),
                    position: Some(position.clone()),
                };
                Some(Cursor {
                    context: cid(&serde_json::to_vec(&next)?),
                    position,
                })
            }
            None => None,
        };
        let event = format!(
            r#"{{"cap":"result","id":{},"ok":true,"value":{}}}"#,
            serde_json::to_string(&request.id)?,
            serde_json::to_string(&Answer { items, cursor })?
        );
        ensure!(
            event.len() <= MAX_EVENT_BYTES && event.len() <= limits.input - self.journal.input,
            "page input limit"
        );
        ensure!(want(program)? == request && eligible(), "page withdrawn");
        self.journal.input += event.len();
        program.update(&WorldEvent {
            sequence: 0,
            participant_id: 0,
            kind: WorldEventKind::System { event },
        })?;
        ensure!(eligible(), "page withdrawn during update");
        self.journal.output += bytes.len();
        self.journal.entries.push(Entry {
            id: request.id,
            binding,
            bytes,
            hash,
        });
        self.failed = false;
        Ok(())
    }

    /// Release the complete private journal.
    ///
    /// # Errors
    /// Refuses an interrupted run or an unconsumed replay suffix.
    pub fn finish(self) -> Result<Journal> {
        ensure!(
            !self.failed
                && self
                    .replay
                    .is_none_or(|r| r.entries.len() == self.journal.entries.len()),
            "incomplete page sequence"
        );
        Ok(self.journal)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use serde_json::{Value, json};

    use super::*;

    struct Reader {
        object: String,
        query: String,
        limit: usize,
        cursor: Value,
        events: Vec<String>,
        revoke: Option<Arc<AtomicBool>>,
    }

    impl Reader {
        fn new(snapshot: &Snapshot, limit: usize) -> Self {
            Self {
                object: snapshot.reference().to_owned(),
                query: snapshot.query.clone(),
                limit,
                cursor: Value::Null,
                events: Vec::new(),
                revoke: None,
            }
        }
    }

    impl WorldProgram for Reader {
        fn wants(&mut self) -> Result<Option<String>> {
            Ok(Some(json!({"requests":[{
                "id": format!("p{}", self.events.len()), "cap": "graph.get",
                "args": { "ref": self.object, "query": self.query, "limit": self.limit, "cursor": self.cursor }
            }]}).to_string()))
        }
        fn update(&mut self, event: &WorldEvent) -> Result<()> {
            assert_eq!(event.participant_id, 0);
            let WorldEventKind::System { event } = &event.kind else {
                anyhow::bail!("wrong event")
            };
            let value: Value = serde_json::from_str(event)?;
            self.cursor = value["value"]["cursor"].clone();
            self.events.push(event.clone());
            if let Some(enabled) = &self.revoke {
                enabled.store(false, Ordering::SeqCst);
            }
            Ok(())
        }
    }

    fn fixture(query: &str, count: u8) -> Result<Snapshot> {
        Snapshot::pin(
            query,
            (0..count).map(|i| cid(&[i])).collect(),
            count as usize,
        )
    }

    fn grant(snapshot: &Snapshot) -> Grant<'_> {
        Grant {
            snapshot,
            object: snapshot.reference(),
            publisher: "host",
            app: "viewer",
            build_sha256: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            policy: "viewer-policy",
            visible: &|_| true,
            max_page: 20,
            limits: Limits {
                object: 1 << 20,
                in_flight: 1 << 20,
                bandwidth: 1 << 20,
                input: 1 << 20,
                output: 1 << 20,
                effects: 256,
            },
        }
    }

    fn run(
        grant: &Grant<'_>,
        limit: usize,
        replay: Option<(&Journal, &str)>,
    ) -> Result<(Vec<String>, Journal)> {
        let mut guest = Reader::new(grant.snapshot, limit);
        let mut session = Session::open(grant, replay)?;
        loop {
            session.answer(&mut guest)?;
            if guest.cursor.is_null() {
                break;
            }
        }
        Ok((guest.events, session.finish()?))
    }

    // Oracle: the host's pinned sequence, for every generated limit and tail length.
    #[test]
    fn test_pages_partition_and_replay_a_projection() -> Result<()> {
        for n in 0..64 {
            let snapshot = fixture("search:café", n)?;
            let grant = grant(&snapshot);
            let limit = 1 + usize::from(n) % 10;
            let (events, journal) = run(&grant, limit, None)?;
            let mut ids = Vec::new();
            for row in &events {
                let value: Value = serde_json::from_str(row)?;
                let items = value["value"]["items"].as_array().context("items")?;
                assert!(items.len() <= limit);
                ids.extend(items.iter().cloned());
            }
            assert_eq!(ids, snapshot.items);
            let receipt = journal.reference()?;
            let (offline, replay) = run(&grant, limit, Some((&journal, &receipt)))?;
            assert_eq!(offline, events);
            assert_eq!(replay.reference()?, receipt);
            assert_eq!(replay.bandwidth, 0);
        }
        Ok(())
    }

    // Oracle: a denied result never reaches the guest, including on replay.
    #[test]
    fn test_page_grants_limits_and_cursors() -> Result<()> {
        let snapshot = fixture("names:owner/", 5)?;
        let mut grant = grant(&snapshot);
        let (_, mut journal) = run(&grant, 2, None)?;
        let receipt = journal.reference()?;
        let mut first = Reader::new(&snapshot, 2);
        let mut session = Session::open(&grant, None)?;
        session.answer(&mut first)?;
        let mut changed = Reader::new(&snapshot, 2);
        changed.cursor = first.cursor;
        changed.cursor["position"] = json!("4");
        assert!(session.answer(&mut changed).is_err());
        assert!(changed.events.is_empty());
        assert!(session.finish().is_err());
        let hidden = &snapshot.items[0];
        let visible = |id: &str| id != hidden;
        grant.visible = &visible;
        assert!(run(&grant, 2, Some((&journal, &receipt))).is_err());
        assert!(run(&grant, 2, None).is_err());
        grant.visible = &|_| true;
        grant.policy = "different";
        assert!(run(&grant, 2, Some((&journal, &receipt))).is_err());
        grant.policy = "viewer-policy";
        journal.entries[0].bytes[0] ^= 1;
        assert!(run(&grant, 2, Some((&journal, &receipt))).is_err());
        grant.max_page = 1;
        assert!(run(&grant, 2, None).is_err());
        grant.max_page = 2;
        let full = grant.limits;
        for limits in [
            Limits { input: 1, ..full },
            Limits { output: 1, ..full },
            Limits {
                bandwidth: FRAME - 1,
                ..full
            },
            Limits { effects: 1, ..full },
            Limits {
                in_flight: FRAME - 1,
                ..full
            },
            Limits { object: 1, ..full },
        ] {
            grant.limits = limits;
            assert!(run(&grant, 2, None).is_err());
        }
        let enabled = Arc::new(AtomicBool::new(true));
        let check = |_: &str| enabled.load(Ordering::SeqCst);
        grant.limits = full;
        grant.visible = &check;
        let mut guest = Reader::new(&snapshot, 2);
        guest.revoke = Some(enabled.clone());
        let mut pending = Session::open(&grant, None)?;
        assert!(pending.answer(&mut guest).is_err());
        assert!(pending.finish().is_err());
        Ok(())
    }

    // Oracle: independent web implementation, including every wire byte.
    #[test]
    #[ignore = "requires Node and id-explorer sources"]
    fn test_pages_match_web_session_receipt_and_events() -> Result<()> {
        let script = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../id-explorer/test/native-graph-pages.mjs");
        let output = Command::new("node").arg(script).output()?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let web: Value = serde_json::from_slice(&output.stdout)?;
        for (i, query) in [
            format!("links:{}", cid(&[0])),
            "names:owner/".to_owned(),
            "search:café".to_owned(),
        ]
        .iter()
        .enumerate()
        {
            let snapshot = fixture(query, 5)?;
            let (events, journal) = run(&grant(&snapshot), 2, None)?;
            assert_eq!(web[i]["snapshot"], snapshot.reference());
            assert_eq!(web[i]["events"], json!(events));
            assert_eq!(web[i]["receipt"], journal.reference()?);
        }
        Ok(())
    }

    // Oracle: the compiled guest must consume opaque cursors itself. It
    // resumes from a mid-cursor save and ends with all authorized IDs.
    #[cfg(all(feature = "sandbox-exec", target_os = "linux", target_arch = "x86_64"))]
    #[test]
    #[ignore = "requires the x64musl Roc page reader and Linux Landlock"]
    fn test_roc_native_pages() -> Result<()> {
        use crate::world_native::{NativeLimits, NativeProgram};

        let path = std::env::var_os("ID_GRAPH_PAGES_NATIVE").context("missing native fixture")?;
        let launch = |save: Option<&str>| {
            NativeProgram::new(Path::new(&path), 13, NativeLimits::default(), save)
        };
        for query in [
            format!("links:{}", cid(&[0])),
            "names:owner/".to_owned(),
            "search:café".to_owned(),
        ] {
            let snapshot = fixture(&query, 5)?;
            let grant = grant(&snapshot);
            let (_, expected) = run(&grant, 2, None)?;
            let receipt = expected.reference()?;
            for replay in [false, true] {
                let mut reader = launch(None)?;
                reader.update(&WorldEvent {
                    sequence: 0,
                    participant_id: 1,
                    kind: WorldEventKind::Input(serde_json::to_vec(&json!({
                        "ref": snapshot.reference(), "query": query
                    }))?),
                })?;
                let mut session =
                    Session::open(&grant, replay.then_some((&expected, receipt.as_str())))?;
                session.answer(&mut reader)?;
                let mid = reader.snapshot()?.context("missing mid-page save")?;
                drop(reader);
                let mut reader = launch(Some(&mid))?;
                session.answer(&mut reader)?;
                session.answer(&mut reader)?;
                let final_save = reader.snapshot()?.context("missing completed save")?;
                let state: Value = serde_json::from_str(&final_save)?;
                assert_eq!(state["items"], json!(snapshot.items));
                assert_eq!(state["done"], true);
                assert_eq!(reader.records()?.as_deref(), Some("{}"));
                let journal = session.finish()?;
                assert_eq!(journal.reference()?, receipt);
                if replay {
                    assert_eq!(journal.bandwidth, 0);
                }
            }
        }
        Ok(())
    }
}
