//! The author's dashboard projection (#16615).
//!
//! Slice 1 of the creator tooling & insight v4 breakdown (design
//! `doc/2026-11-28T23-46-00Z_design_id6311_creator_ecosystem_v4_outline.md`,
//! sections 1, 2 and 6 item 1; parent #6311, Phase 14 plan #6312). It
//! answers "how are my worlds doing" for one author: per-world
//! publication state, join and program-run aggregate counts, and the
//! moderation queue's counts, computed on the author's own node.
//!
//! # A projection, never a second source of truth
//!
//! The dashboard is rebuilt from facts the node already holds, in the
//! [`crate::creator_index`] discipline:
//!
//! - each world's journal, read once with the header checked, lines
//!   bounded, a torn tail labelled rather than guessed past, and any
//!   malformed line refusing the world whole;
//! - each world's records, whose #13742 draft / published facts give
//!   the per-world publication state of the author's own program
//!   versions (another author's versions in the same world stay out);
//! - the operator's [`ReviewQueue`], folded to counts only.
//!
//! Nothing is fetched from any server and no new data is collected, so
//! a peer with no hosted instance builds the same dashboard as a hosted
//! node (design section 3, principles #1240).
//!
//! # The no-surveillance line
//!
//! The dashboard holds aggregate counts and nothing else. A journal
//! entry about a person — a capability issued or revoked — moves a
//! counter; the participant's id, display name and capability digest
//! are never copied into the projection, and no per-visitor record is
//! produced or stored. Queue items likewise contribute only counts:
//! no reporter, target detail or report text enters the dashboard.
//!
//! # What the counts mean
//!
//! - *Joins issued / revoked*: `issued` / `revoked` journal entries —
//!   the journal's own record of a capability (a join grant) being
//!   given out or taken back.
//! - *Program runs*: committed or system `program_installed` events —
//!   each one starts the named module running in the world. The
//!   journal-only `builder_installed` audit entry written alongside an
//!   install is not counted, so one install is never counted twice.
//! - *Publication state*: the author's program versions in the world,
//!   counted by their v2 draft / published fact.
//! - *Queue counts*: reports in the operator's review queue whose
//!   target names the world (a hosted world, or a program it hosts),
//!   counted open / closed per world; reports about listed programs
//!   and appeals carry no world, so they appear only in the
//!   operator-level [`QueueCounts`].

use std::collections::BTreeMap;
use std::io::{BufRead, Read};

use serde::{Deserialize, Serialize};

use crate::creator_index::MAX_JOURNAL_LINE_BYTES;
use crate::program_bundle::parse_hex;
use crate::program_publish_state::ProgramPublishState;
use crate::safety_report::ReportTarget;
use crate::safety_review_queue::ReviewQueue;
use crate::world::{JournalEntry, MAX_JOURNAL_VERSION, Records, WorldEventKind};

/// Major version of the dashboard's JSON shape. A stored dashboard of
/// any other version is rebuilt, never read.
pub const DASHBOARD_SCHEMA_VERSION: u32 = 1;

/// Why a world could not be projected. The world is refused whole
/// rather than projected in part as if complete.
#[derive(Debug, thiserror::Error)]
pub enum DashboardError {
    /// The author key is not 32 bytes of lower-case hex.
    #[error("the dashboard author must be 32 bytes of lower-case hex")]
    Author,
    /// The same world was added twice.
    #[error("world {0:?} is already in the dashboard")]
    DuplicateWorld(String),
    /// The journal's first entry is not its `created` header.
    #[error("world {world_id:?}: the journal does not start with its header")]
    MissingHeader {
        /// The world.
        world_id: String,
    },
    /// The journal belongs to another world.
    #[error("world {world_id:?}: the journal belongs to world {found:?}")]
    WrongWorld {
        /// The world asked for.
        world_id: String,
        /// The world the journal names.
        found: String,
    },
    /// The journal's format version is not one this build reads.
    #[error("world {world_id:?}: journal version {version} is not supported")]
    UnsupportedJournalVersion {
        /// The world.
        world_id: String,
        /// The version found.
        version: u32,
    },
    /// A journal line is not a journal entry.
    #[error("world {world_id:?}: journal line {line} is malformed")]
    Malformed {
        /// The world.
        world_id: String,
        /// The 1-based line.
        line: u64,
    },
    /// A journal line is longer than [`MAX_JOURNAL_LINE_BYTES`].
    #[error(
        "world {world_id:?}: journal line {line} is longer than {MAX_JOURNAL_LINE_BYTES} bytes"
    )]
    OversizedLine {
        /// The world.
        world_id: String,
        /// The 1-based line.
        line: u64,
    },
    /// A publish-state record in the world is malformed or invalid.
    #[error("world {world_id:?}: {reason}")]
    Records {
        /// The world.
        world_id: String,
        /// What is wrong.
        reason: String,
    },
    /// Reading the journal failed.
    #[error("reading a journal: {0}")]
    Io(#[from] std::io::Error),
}

/// One world's dashboard row: counts only, never a per-visitor record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldDashboard {
    /// The world's id.
    pub world_id: String,
    /// Journal bytes read when the dashboard was built.
    pub journal_bytes: u64,
    /// Journal entries read.
    pub journal_entries: u64,
    /// The journal's format version.
    pub journal_version: u32,
    /// The journal ended in an unterminated line, which was not read.
    pub torn_tail: bool,
    /// Capabilities issued (`issued` entries): join grants given out.
    pub joins_issued: u64,
    /// Capabilities revoked (`revoked` entries).
    pub joins_revoked: u64,
    /// Program installs that started a module running
    /// (`program_installed` events).
    pub program_runs: u64,
    /// The module hash of the most recent install, if any.
    pub active_module: Option<String>,
    /// The author's program versions in this world held as drafts.
    pub draft_programs: u64,
    /// The author's program versions in this world published.
    pub published_programs: u64,
    /// Open review-queue reports naming this world.
    pub queue_open: u64,
    /// Closed review-queue reports naming this world.
    pub queue_closed: u64,
    /// The latest join or revoke time the journal records, Unix
    /// milliseconds; `None` when it records none.
    pub last_activity_ms: Option<u64>,
}

/// The operator-level moderation queue counts. Counts only: no report,
/// reporter or appeal content enters the dashboard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueCounts {
    /// Reports still open, across every target.
    pub open_reports: u64,
    /// Reports closed by a moderator decision, across every target.
    pub closed_reports: u64,
    /// Appeals still open.
    pub open_appeals: u64,
    /// Appeals closed by a moderator decision.
    pub closed_appeals: u64,
}

/// The dashboard's totals across the author's worlds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DashboardTotals {
    /// Worlds projected.
    pub worlds: u64,
    /// Capabilities issued across the worlds.
    pub joins_issued: u64,
    /// Capabilities revoked across the worlds.
    pub joins_revoked: u64,
    /// Program runs across the worlds.
    pub program_runs: u64,
    /// The author's draft program versions across the worlds.
    pub draft_programs: u64,
    /// The author's published program versions across the worlds.
    pub published_programs: u64,
}

/// The author's dashboard: one row per world, the queue counts, and
/// the totals. Rebuilt from the journals, records and queue alone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorDashboard {
    /// [`DASHBOARD_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// The author's Ed25519 public key, lower-case hex.
    pub author: String,
    /// When the dashboard was built, Unix milliseconds.
    pub built_at_ms: u64,
    /// The worlds, ordered by id.
    pub worlds: Vec<WorldDashboard>,
    /// The operator-level queue counts.
    pub queue: QueueCounts,
    /// The totals across the worlds.
    pub totals: DashboardTotals,
}

/// Builds an [`AuthorDashboard`] one world at a time.
#[derive(Clone, Debug)]
pub struct DashboardBuilder {
    author: String,
    built_at_ms: u64,
    worlds: BTreeMap<String, WorldDashboard>,
}

impl DashboardBuilder {
    /// Start a dashboard for `author` (lower-case hex public key),
    /// built at `built_at_ms`.
    ///
    /// # Errors
    ///
    /// The author key is not 32 bytes of lower-case hex.
    pub fn new(author: &str, built_at_ms: u64) -> Result<Self, DashboardError> {
        if parse_hex::<32>(author).is_none() {
            return Err(DashboardError::Author);
        }
        Ok(Self {
            author: author.to_owned(),
            built_at_ms,
            worlds: BTreeMap::new(),
        })
    }

    /// Add one world from its journal and records.
    ///
    /// # Errors
    ///
    /// Any [`DashboardError`]: the world is refused whole, and the
    /// builder is unchanged.
    pub fn add_world<R: BufRead>(
        &mut self,
        world_id: &str,
        journal: R,
        records: &Records,
    ) -> Result<(), DashboardError> {
        if self.worlds.contains_key(world_id) {
            return Err(DashboardError::DuplicateWorld(world_id.to_owned()));
        }
        let mut world = read_journal(world_id, journal)?;
        let facts = crate::world_records::program_publish_facts(records).map_err(|e| {
            DashboardError::Records {
                world_id: world_id.to_owned(),
                reason: format!("{e:#}"),
            }
        })?;
        for fact in facts {
            if fact.program.author != self.author {
                continue;
            }
            match fact.state {
                ProgramPublishState::Draft => {
                    world.draft_programs = world.draft_programs.saturating_add(1);
                }
                ProgramPublishState::Published => {
                    world.published_programs = world.published_programs.saturating_add(1);
                }
            }
        }
        self.worlds.insert(world_id.to_owned(), world);
        Ok(())
    }

    /// The finished dashboard, with the operator's review queue folded
    /// to counts. `queue` is the queue as rebuilt from the operator's
    /// own logs; a node with no queue passes `None` and gets zeroes.
    #[must_use]
    pub fn finish(self, queue: Option<&ReviewQueue>) -> AuthorDashboard {
        let mut worlds: Vec<WorldDashboard> = self.worlds.into_values().collect();
        let mut counts = QueueCounts::default();
        if let Some(queue) = queue {
            counts.open_reports = queue.open().len() as u64;
            counts.closed_reports = queue.closed().len() as u64;
            counts.open_appeals = queue.open_appeals().len() as u64;
            counts.closed_appeals = queue.closed_appeals().len() as u64;
            for item in queue.open() {
                if let Some(world_id) = target_world(&item.report.target) {
                    if let Some(world) = worlds.iter_mut().find(|w| w.world_id == world_id) {
                        world.queue_open = world.queue_open.saturating_add(1);
                    }
                }
            }
            for item in queue.closed() {
                if let Some(world_id) = target_world(&item.report.target) {
                    if let Some(world) = worlds.iter_mut().find(|w| w.world_id == world_id) {
                        world.queue_closed = world.queue_closed.saturating_add(1);
                    }
                }
            }
        }
        let mut totals = DashboardTotals {
            worlds: worlds.len() as u64,
            ..DashboardTotals::default()
        };
        for world in &worlds {
            totals.joins_issued = totals.joins_issued.saturating_add(world.joins_issued);
            totals.joins_revoked = totals.joins_revoked.saturating_add(world.joins_revoked);
            totals.program_runs = totals.program_runs.saturating_add(world.program_runs);
            totals.draft_programs = totals.draft_programs.saturating_add(world.draft_programs);
            totals.published_programs = totals
                .published_programs
                .saturating_add(world.published_programs);
        }
        AuthorDashboard {
            schema_version: DASHBOARD_SCHEMA_VERSION,
            author: self.author,
            built_at_ms: self.built_at_ms,
            worlds,
            queue: counts,
            totals,
        }
    }
}

/// The world a report target names, when it names one. A listed
/// program is gallery-scoped, not world-scoped, so it attributes to
/// no world and counts only in the operator totals.
fn target_world(target: &ReportTarget) -> Option<&str> {
    match target {
        ReportTarget::HostedWorld { world_id } => Some(world_id),
        ReportTarget::HostedProgram { world_id, .. } => Some(world_id),
        ReportTarget::ListedProgram { .. } => None,
    }
}

/// Read one journal into its dashboard row: counts only — participant
/// identities and capability digests are folded away, never stored.
fn read_journal<R: BufRead>(
    world_id: &str,
    mut journal: R,
) -> Result<WorldDashboard, DashboardError> {
    let mut world = WorldDashboard {
        world_id: world_id.to_owned(),
        journal_bytes: 0,
        journal_entries: 0,
        journal_version: 0,
        torn_tail: false,
        joins_issued: 0,
        joins_revoked: 0,
        program_runs: 0,
        active_module: None,
        draft_programs: 0,
        published_programs: 0,
        queue_open: 0,
        queue_closed: 0,
        last_activity_ms: None,
    };
    let mut header = false;
    let mut buf = Vec::new();
    let mut line = 0_u64;
    let cap = u64::try_from(MAX_JOURNAL_LINE_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    loop {
        line = line.saturating_add(1);
        buf.clear();
        let read = journal.by_ref().take(cap).read_until(b'\n', &mut buf)?;
        if read == 0 {
            break;
        }
        let terminated = buf.last() == Some(&b'\n');
        if buf.len() > MAX_JOURNAL_LINE_BYTES || (!terminated && read as u64 == cap) {
            return Err(DashboardError::OversizedLine {
                world_id: world_id.to_owned(),
                line,
            });
        }
        if !terminated {
            world.torn_tail = true;
            break;
        }
        world.journal_bytes = world.journal_bytes.saturating_add(read as u64);
        let text = buf.strip_suffix(b"\n").unwrap_or(&buf);
        if text.is_empty() {
            continue;
        }
        let entry: JournalEntry =
            serde_json::from_slice(text).map_err(|_parse_error| DashboardError::Malformed {
                world_id: world_id.to_owned(),
                line,
            })?;
        world.journal_entries = world.journal_entries.saturating_add(1);
        if !header {
            let JournalEntry::Created {
                world_id: found,
                version,
            } = entry
            else {
                return Err(DashboardError::MissingHeader {
                    world_id: world_id.to_owned(),
                });
            };
            if found != world_id {
                return Err(DashboardError::WrongWorld {
                    world_id: world_id.to_owned(),
                    found,
                });
            }
            if !(1..=MAX_JOURNAL_VERSION).contains(&version) {
                return Err(DashboardError::UnsupportedJournalVersion {
                    world_id: world_id.to_owned(),
                    version,
                });
            }
            world.journal_version = version;
            header = true;
            continue;
        }
        match entry {
            JournalEntry::Issued { issued_at, .. } => {
                world.joins_issued = world.joins_issued.saturating_add(1);
                if let Some(at) = issued_at {
                    world.last_activity_ms = Some(world.last_activity_ms.map_or(at, |t| t.max(at)));
                }
            }
            JournalEntry::Revoked { revoked_at, .. } => {
                world.joins_revoked = world.joins_revoked.saturating_add(1);
                if let Some(at) = revoked_at {
                    world.last_activity_ms = Some(world.last_activity_ms.map_or(at, |t| t.max(at)));
                }
            }
            JournalEntry::Committed { event } | JournalEntry::System { event } => {
                if let WorldEventKind::ProgramInstalled { module_hash, .. } = event.kind {
                    world.program_runs = world.program_runs.saturating_add(1);
                    world.active_module = Some(module_hash);
                }
            }
            _ => {}
        }
    }
    if !header {
        return Err(DashboardError::MissingHeader {
            world_id: world_id.to_owned(),
        });
    }
    Ok(world)
}

impl AuthorDashboard {
    /// The dashboard as JSON, for a caller that keeps it between runs.
    ///
    /// # Errors
    ///
    /// The dashboard cannot be encoded.
    pub fn to_json(&self) -> serde_json::Result<String> {
        serde_json::to_string(self)
    }

    /// A stored dashboard, if it is this schema version and well
    /// formed.
    #[must_use]
    pub fn from_json(json: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let version = value.get("schema_version")?.as_u64()?;
        if version != u64::from(DASHBOARD_SCHEMA_VERSION) {
            return None;
        }
        serde_json::from_value(value).ok()
    }

    /// The dashboard row for `world_id`.
    #[must_use]
    pub fn world(&self, world_id: &str) -> Option<&WorldDashboard> {
        self.worlds.iter().find(|w| w.world_id == world_id)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::*;
    use crate::program_bundle::{ProgramBundle, ProgramSpec, export};
    use crate::program_publish_state::{ProgramPublishFact, record_fact};
    use crate::safety_report::{HostedScope, ReportLog, ReportReason, SignedReport};
    use crate::safety_review_queue::{ClosureLog, QueuePolicy};
    use crate::world_session::encode_hex;

    const NOW: u64 = 1_795_000_000_000;

    fn me() -> SigningKey {
        SigningKey::from_bytes(&[7_u8; 32])
    }

    fn someone_else() -> SigningKey {
        SigningKey::from_bytes(&[9_u8; 32])
    }

    fn my_key() -> String {
        encode_hex(&me().verifying_key().to_bytes())
    }

    fn bundle(
        by: &SigningKey,
        name: &str,
        version: u64,
        payload: &[u8],
        description: Option<&str>,
        categories: &[&str],
    ) -> ProgramBundle {
        export(
            payload.to_vec(),
            ProgramSpec {
                name,
                version,
                licence: None,
                description,
                categories,
                http_fetch_sources: &[],
                level: None,
            },
            by,
        )
        .unwrap()
    }

    fn published(records: &mut Records, bundle: &ProgramBundle) {
        record_fact(
            records,
            &ProgramPublishFact::published(bundle.identity(), bundle.record()).unwrap(),
        )
        .unwrap();
    }

    fn draft(records: &mut Records, bundle: &ProgramBundle) {
        record_fact(records, &ProgramPublishFact::draft(bundle.identity())).unwrap();
    }

    fn header(world_id: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({"entry": "created", "world_id": world_id, "version": MAX_JOURNAL_VERSION})
        )
    }

    fn joined(id: u64, name: &str, at: u64) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "entry": "issued",
                "participant": {"id": id, "display_name": name},
                "digest": "ab".repeat(32),
                "scopes": 1,
                "issued_at": at
            })
        )
    }

    fn revoked(id: u64, at: u64) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "entry": "revoked",
                "participant_id": id,
                "revoked_at": at
            })
        )
    }

    fn install(sequence: u64, module_hash: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "entry": "committed",
                "event": {
                    "sequence": sequence,
                    "participant_id": 0,
                    "kind": {"kind": "program_installed", "data": {"module_hash": module_hash}}
                }
            })
        )
    }

    fn chat(sequence: u64, text: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "entry": "committed",
                "event": {
                    "sequence": sequence,
                    "participant_id": 1,
                    "kind": {"kind": "chat", "data": text}
                }
            })
        )
    }

    /// The hand-computed fixture journal (the named oracle for the
    /// count tests): a header, three joins, one revoke, two installs
    /// and one chat line. By hand: joins_issued 3, joins_revoked 1,
    /// program_runs 2, entries 8, last activity 400.
    fn fixture_journal(world_id: &str) -> String {
        let mut journal = header(world_id);
        journal.push_str(&joined(1, "visitor-one", 100));
        journal.push_str(&joined(2, "visitor-two", 200));
        journal.push_str(&install(1, "aa".repeat(32).as_str()));
        journal.push_str(&chat(2, "hello world"));
        journal.push_str(&joined(3, "visitor-three", 300));
        journal.push_str(&revoked(2, 400));
        journal.push_str(&install(3, "bb".repeat(32).as_str()));
        journal
    }

    fn fixture_records() -> Records {
        let mut records = Records::new();
        draft(
            &mut records,
            &bundle(&me(), "mine-draft", 1, b"draft", None, &[]),
        );
        published(
            &mut records,
            &bundle(&me(), "mine-live", 1, b"live", Some("live"), &["tools"]),
        );
        published(
            &mut records,
            &bundle(
                &someone_else(),
                "theirs-live",
                1,
                b"theirs",
                Some("theirs"),
                &[],
            ),
        );
        records
    }

    fn build(queue: Option<&ReviewQueue>) -> AuthorDashboard {
        let mut builder = DashboardBuilder::new(&my_key(), NOW).unwrap();
        builder
            .add_world(
                "quiz-hall",
                fixture_journal("quiz-hall").as_bytes(),
                &fixture_records(),
            )
            .unwrap();
        builder.finish(queue)
    }

    #[test]
    fn counts_match_the_hand_computed_fixture() {
        // Oracle: the fixture journal counted by hand in its doc
        // comment — 3 issued, 1 revoked, 2 installs, 1 chat (not a
        // run); the fixture records hold one draft and one published
        // version of mine, and one published version of another
        // author's, which is not mine to count.
        let dashboard = build(None);
        let world = dashboard.world("quiz-hall").unwrap();
        assert_eq!(world.joins_issued, 3);
        assert_eq!(world.joins_revoked, 1);
        assert_eq!(world.program_runs, 2);
        assert_eq!(world.journal_entries, 8);
        assert_eq!(world.last_activity_ms, Some(400));
        assert_eq!(
            world.active_module.as_deref(),
            Some("bb".repeat(32).as_str())
        );
        assert_eq!(world.draft_programs, 1);
        assert_eq!(world.published_programs, 1);
        assert_eq!(world.queue_open, 0);
        assert_eq!(world.queue_closed, 0);
        assert_eq!(dashboard.totals.worlds, 1);
        assert_eq!(dashboard.totals.joins_issued, 3);
        assert_eq!(dashboard.totals.joins_revoked, 1);
        assert_eq!(dashboard.totals.program_runs, 2);
        assert_eq!(dashboard.totals.draft_programs, 1);
        assert_eq!(dashboard.totals.published_programs, 1);
        assert_eq!(dashboard.queue, QueueCounts::default());
    }

    #[test]
    fn rebuild_from_the_same_facts_is_identical() {
        // Acceptance: the projection rebuilds from the journal alone —
        // the same facts folded twice give the same dashboard, byte
        // for byte once encoded.
        let first = build(None);
        let second = build(None);
        assert_eq!(first, second);
        assert_eq!(first.to_json().unwrap(), second.to_json().unwrap());
        let stored = AuthorDashboard::from_json(&first.to_json().unwrap()).unwrap();
        assert_eq!(stored, first);
    }

    #[test]
    fn no_per_visitor_record_is_produced_or_stored() {
        // Acceptance: no per-visitor records. The fixture's visitors
        // have distinctive names and a shared capability digest; none
        // of that material may appear anywhere in the dashboard.
        let dashboard = build(None);
        let json = dashboard.to_json().unwrap();
        for secret in ["visitor-one", "visitor-two", "visitor-three"] {
            assert!(!json.contains(secret), "visitor name leaked: {secret}");
        }
        assert!(
            !json.contains(&"ab".repeat(32)),
            "capability digest leaked into the dashboard"
        );
    }

    #[test]
    fn queue_folds_to_counts_with_world_attribution() {
        // Two open reports on quiz-hall, one on a world the dashboard
        // does not hold: totals count all three; the world's row
        // counts only its own two.
        let mut scope = HostedScope::new();
        scope.host("quiz-hall", &Records::new()).unwrap();
        scope.host("chat-den", &Records::new()).unwrap();
        let mut log = ReportLog::new();
        for (reporter, world) in [(1_u8, "quiz-hall"), (2, "quiz-hall"), (3, "chat-den")] {
            let signed = SignedReport::sign(
                ReportTarget::HostedWorld {
                    world_id: world.to_owned(),
                },
                ReportReason::Spam,
                "",
                NOW - 10,
                &SigningKey::from_bytes(&[reporter; 32]),
            )
            .unwrap();
            log.file(signed, &scope, NOW, None).unwrap();
        }
        let queue =
            ReviewQueue::rebuild(&log, &ClosureLog::new(), &QueuePolicy::default()).unwrap();
        let dashboard = build(Some(&queue));
        assert_eq!(dashboard.queue.open_reports, 3);
        assert_eq!(dashboard.queue.closed_reports, 0);
        assert_eq!(dashboard.queue.open_appeals, 0);
        let world = dashboard.world("quiz-hall").unwrap();
        assert_eq!(world.queue_open, 2);
        assert_eq!(world.queue_closed, 0);
    }

    #[test]
    fn a_world_is_refused_whole_when_its_journal_is_not_its_own() {
        let mut builder = DashboardBuilder::new(&my_key(), NOW).unwrap();
        let journal = fixture_journal("chat-den");
        let err = builder
            .add_world("quiz-hall", journal.as_bytes(), &Records::new())
            .unwrap_err();
        assert!(matches!(err, DashboardError::WrongWorld { .. }));
    }

    #[test]
    fn a_malformed_journal_line_refuses_the_world() {
        let mut builder = DashboardBuilder::new(&my_key(), NOW).unwrap();
        let mut journal = header("quiz-hall");
        journal.push_str("this is not a journal entry\n");
        let err = builder
            .add_world("quiz-hall", journal.as_bytes(), &Records::new())
            .unwrap_err();
        assert!(matches!(err, DashboardError::Malformed { line: 2, .. }));
    }

    #[test]
    fn a_torn_tail_is_labelled_not_counted() {
        let mut builder = DashboardBuilder::new(&my_key(), NOW).unwrap();
        let mut journal = header("quiz-hall");
        journal.push_str(&joined(1, "visitor-one", 100));
        // Unterminated final line: a join that was never durably
        // written is labelled torn, not counted.
        journal.push_str(&joined(2, "visitor-two", 200).trim_end().to_owned());
        builder
            .add_world("quiz-hall", journal.as_bytes(), &Records::new())
            .unwrap();
        let dashboard = builder.finish(None);
        let world = dashboard.world("quiz-hall").unwrap();
        assert!(world.torn_tail);
        assert_eq!(world.joins_issued, 1);
    }

    #[test]
    fn a_stored_dashboard_of_another_schema_is_not_read() {
        let dashboard = build(None);
        let mut value: serde_json::Value =
            serde_json::from_str(&dashboard.to_json().unwrap()).unwrap();
        value["schema_version"] = serde_json::json!(999);
        assert!(AuthorDashboard::from_json(&value.to_string()).is_none());
    }

    mod proptests {
        use proptest::prelude::*;

        use super::*;

        fn arb_world_dashboard() -> impl Strategy<Value = WorldDashboard> {
            // Split into two sub-tuples: a flat 14-tuple exceeds proptest's
            // tuple Strategy arity (12).
            (
                (
                    "[a-z0-9-]{1,24}",
                    any::<u64>(),
                    any::<u64>(),
                    1_u32..=MAX_JOURNAL_VERSION,
                    any::<bool>(),
                    any::<u64>(),
                    any::<u64>(),
                ),
                (
                    any::<u64>(),
                    proptest::option::of("[0-9a-f]{64}"),
                    any::<u64>(),
                    any::<u64>(),
                    any::<u64>(),
                    any::<u64>(),
                    proptest::option::of(any::<u64>()),
                ),
            )
                .prop_map(
                    |(
                        (
                            world_id,
                            journal_bytes,
                            journal_entries,
                            journal_version,
                            torn_tail,
                            joins_issued,
                            joins_revoked,
                        ),
                        (
                            program_runs,
                            active_module,
                            draft_programs,
                            published_programs,
                            queue_open,
                            queue_closed,
                            last_activity_ms,
                        ),
                    )| WorldDashboard {
                        world_id,
                        journal_bytes,
                        journal_entries,
                        journal_version,
                        torn_tail,
                        joins_issued,
                        joins_revoked,
                        program_runs,
                        active_module,
                        draft_programs,
                        published_programs,
                        queue_open,
                        queue_closed,
                        last_activity_ms,
                    },
                )
        }

        fn arb_queue_counts() -> impl Strategy<Value = QueueCounts> {
            (any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
                |(open_reports, closed_reports, open_appeals, closed_appeals)| QueueCounts {
                    open_reports,
                    closed_reports,
                    open_appeals,
                    closed_appeals,
                },
            )
        }

        fn arb_totals() -> impl Strategy<Value = DashboardTotals> {
            (
                any::<u64>(),
                any::<u64>(),
                any::<u64>(),
                any::<u64>(),
                any::<u64>(),
                any::<u64>(),
            )
                .prop_map(
                    |(
                        worlds,
                        joins_issued,
                        joins_revoked,
                        program_runs,
                        draft_programs,
                        published_programs,
                    )| DashboardTotals {
                        worlds,
                        joins_issued,
                        joins_revoked,
                        program_runs,
                        draft_programs,
                        published_programs,
                    },
                )
        }

        proptest! {
            #[test]
            fn author_dashboard_json_round_trips(
                author in "[0-9a-f]{64}",
                built_at_ms in any::<u64>(),
                worlds in proptest::collection::vec(arb_world_dashboard(), 0..6),
                queue in arb_queue_counts(),
                totals in arb_totals(),
            ) {
                let dashboard = AuthorDashboard {
                    schema_version: DASHBOARD_SCHEMA_VERSION,
                    author,
                    built_at_ms,
                    worlds,
                    queue,
                    totals,
                };
                let encoded = dashboard.to_json().unwrap();
                let decoded = AuthorDashboard::from_json(&encoded);
                prop_assert_eq!(decoded, Some(dashboard));
            }

            #[test]
            fn author_dashboard_rejects_non_current_schema_versions(
                version in any::<u32>().prop_filter("non-current schema", |&v| v != DASHBOARD_SCHEMA_VERSION),
                built_at_ms in any::<u64>(),
            ) {
                let dashboard = AuthorDashboard {
                    schema_version: version,
                    author: my_key(),
                    built_at_ms,
                    worlds: Vec::new(),
                    queue: QueueCounts::default(),
                    totals: DashboardTotals::default(),
                };
                let encoded = dashboard.to_json().unwrap();
                prop_assert_eq!(AuthorDashboard::from_json(&encoded), None);
            }

            #[test]
            fn author_dashboard_rejects_unknown_fields(extra_key in "[a-z_]{1,12}") {
                prop_assume!(![
                    "schema_version",
                    "author",
                    "built_at_ms",
                    "worlds",
                    "queue",
                    "totals"
                ].contains(&extra_key.as_str()));
                let dashboard = build(None);
                let mut value: serde_json::Value =
                    serde_json::from_str(&dashboard.to_json().unwrap()).unwrap();
                value
                    .as_object_mut()
                    .unwrap()
                    .insert(extra_key, serde_json::json!(true));
                prop_assert_eq!(AuthorDashboard::from_json(&value.to_string()), None);
            }

            #[test]
            fn dashboard_builder_rejects_invalid_author_hex(
                bad_author in ".*",
                built_at_ms in any::<u64>(),
            ) {
                let is_valid = bad_author.len() == 64
                    && bad_author
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
                prop_assume!(!is_valid);
                let err = DashboardBuilder::new(&bad_author, built_at_ms).unwrap_err();
                prop_assert!(matches!(err, DashboardError::Author));
            }

            #[test]
            fn multi_world_totals_match_sum_and_last_activity_is_max(
                world_specs in proptest::collection::btree_map(
                    "[a-z][a-z0-9-]{0,10}",
                    (
                        proptest::collection::vec(1_u64..1_000_000_000, 0..6),
                        any::<bool>(),
                    ),
                    1..5,
                ),
            ) {
                let mut builder = DashboardBuilder::new(&my_key(), NOW).unwrap();
                let mut expected_joins = 0_u64;
                for (world_id, (timestamps, append_torn)) in &world_specs {
                    let mut journal = header(world_id);
                    for (idx, &ts) in timestamps.iter().enumerate() {
                        let seq = u64::try_from(idx).unwrap_or(u64::MAX).saturating_add(1);
                        journal.push_str(&joined(seq, "visitor", ts));
                    }
                    if *append_torn {
                        let torn_seq = u64::try_from(timestamps.len())
                            .unwrap_or(u64::MAX)
                            .saturating_add(1);
                        journal.push_str(joined(torn_seq, "torn", 999_999_999_999).trim_end());
                    }
                    builder
                        .add_world(world_id, journal.as_bytes(), &Records::new())
                        .unwrap();
                    expected_joins = expected_joins
                        .saturating_add(u64::try_from(timestamps.len()).unwrap_or(u64::MAX));
                }
                let dashboard = builder.finish(None);
                prop_assert_eq!(
                    dashboard.totals.worlds,
                    u64::try_from(world_specs.len()).unwrap_or(u64::MAX)
                );
                prop_assert_eq!(dashboard.totals.joins_issued, expected_joins);
                for (world_id, (timestamps, append_torn)) in &world_specs {
                    let row = dashboard.world(world_id).unwrap();
                    prop_assert_eq!(row.torn_tail, *append_torn);
                    prop_assert_eq!(
                        row.joins_issued,
                        u64::try_from(timestamps.len()).unwrap_or(u64::MAX)
                    );
                    prop_assert_eq!(row.last_activity_ms, timestamps.iter().copied().max());
                }
            }
        }
    }
}
