//! Nudge spool and drain coalescing for hook-started sweeps (#18767):
//! slice E9 of the continuous-ingestion design
//! (`doc/2026-12-03T03-25-00Z_design_atlas_continuous_ingestion_9097/`,
//! §2 "One write path: hooks nudge, sweeps land").
//!
//! A source hook never writes Atlas data. It writes a [`Nudge`]
//! (`{class, host, stream, hint, at}`), a content-free hint that a
//! (class, host) pair has something new. The #6019 drain sweep reads
//! the pending nudges and starts one `run-once` per nudged pair; that run
//! reads from its own cursor as it always does, so a duplicate nudge costs
//! one empty run and a lost nudge costs only latency.
//!
//! - **Spool.** One small file per nudge under `<state-dir>/nudges/`,
//!   named by its time and content hash, so the same nudge written twice
//!   is one file. A cloud source that cannot write here sends the same
//!   JSON shape as a fleet queue item; the drain takes such nudges as
//!   `external` input and treats them identically.
//! - **Coalescing.** Every nudge pending for a pair when the drain reaches
//!   it is served by one run. A pair whose last nudge-started run began
//!   less than [`COALESCE_SECONDS`] ago is deferred to the next drain, so a
//!   burst never starts a run per nudge even when drains are frequent.
//! - **Mid-run arrivals.** The drain deletes only the nudge files it read
//!   before starting the run. A nudge written during the run, or while the
//!   pair's lock is held by another run (overlap-skip), stays for the next
//!   drain.
//! - **Hook outage.** [`hook_silent_legs`] reports a leg as `hook-silent`
//!   when its last nudge-started run is more than [`HOOK_SILENT_SLOTS`]
//!   slots old while schedule runs keep accepting items (its cursor
//!   advances). Nothing pauses; the schedule floor keeps the leg current.
//!
//! Nothing here creates or enables a schedule (gated on #7969), and
//! nothing here promotes (the #6057 gate owns that).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::classify::iso_now;
use crate::error::{Error, Result};
use crate::sweep::{RunOutcome, RunStatus, SourceClass, class_host_key, load_state};

/// Nudges for one pair within this many seconds of its last nudge-started
/// run wait for the next drain instead of starting another run.
pub const COALESCE_SECONDS: u64 = 60;
/// A leg whose last nudge-started run is older than this many of its
/// slots, while its schedule runs still accept items, is `hook-silent`.
pub const HOOK_SILENT_SLOTS: u64 = 3;
/// Caps that keep a nudge a hint: it names a changed object, never
/// carries the object.
pub const MAX_FIELD_BYTES: usize = 128;
pub const MAX_HINT_BYTES: usize = 256;

/// One hook's hint that a (class, host) pair has something new.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Nudge {
    pub class: SourceClass,
    pub host: String,
    /// The source stream within the class (a session store, a channel).
    pub stream: String,
    /// The changed object (a session id, a task id, a delivery GUID), for
    /// the run's log only; correctness always comes from the cursor.
    #[serde(default)]
    pub hint: String,
    /// ISO-8601 time the hook saw the change.
    pub at: String,
    pub at_unix: u64,
}

impl Nudge {
    /// A nudge stamped at `at_unix`.
    #[must_use]
    pub fn new(class: SourceClass, host: &str, stream: &str, hint: &str, at_unix: u64) -> Self {
        Self {
            class,
            host: host.to_string(),
            stream: stream.to_string(),
            hint: hint.to_string(),
            at: iso_now(at_unix),
            at_unix,
        }
    }

    /// Refuse anything that is not a short single-line hint.
    pub fn validate(&self) -> Result<()> {
        let field = |name: &str, value: &str, cap: usize, required: bool| -> Result<()> {
            if required && value.is_empty() {
                return Err(Error::fatal(format!("nudge: {name} is empty")));
            }
            if value.len() > cap {
                return Err(Error::fatal(format!(
                    "nudge: {name} is {} bytes, over the {cap}-byte cap (a nudge carries no content)",
                    value.len()
                )));
            }
            if value.chars().any(char::is_control) {
                return Err(Error::fatal(format!(
                    "nudge: {name} holds control characters"
                )));
            }
            Ok(())
        };
        field("host", &self.host, MAX_FIELD_BYTES, true)?;
        field("stream", &self.stream, MAX_FIELD_BYTES, true)?;
        field("hint", &self.hint, MAX_HINT_BYTES, false)?;
        field("at", &self.at, MAX_FIELD_BYTES, true)
    }

    #[must_use]
    pub fn key(&self) -> String {
        class_host_key(self.class, &self.host)
    }
}

fn spool_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("nudges")
}

fn nudge_state_path(state_dir: &Path) -> PathBuf {
    state_dir.join("nudge-state.json")
}

/// Write a nudge to the spool. Writing the same nudge twice leaves one
/// file. Returns the spool file's path.
pub fn write_nudge(state_dir: &Path, nudge: &Nudge) -> Result<PathBuf> {
    nudge.validate()?;
    let dir = spool_dir(state_dir);
    std::fs::create_dir_all(&dir)
        .map_err(|e| Error::backend(format!("create {}: {e}", dir.display())))?;
    let text = serde_json::to_string(nudge)
        .map_err(|e| Error::backend(format!("serialize nudge: {e}")))?;
    let digest = blake3::hash(text.as_bytes()).to_hex();
    let path = dir.join(format!("{:020}-{}.json", nudge.at_unix, &digest[..16]));
    let tmp = dir.join(format!(".{:020}-{}.tmp", nudge.at_unix, &digest[..16]));
    std::fs::write(&tmp, text)
        .map_err(|e| Error::backend(format!("write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| Error::backend(format!("rename to {}: {e}", path.display())))?;
    Ok(path)
}

/// One spooled nudge and the file it came from.
#[derive(Clone, Debug)]
pub struct Spooled {
    pub path: PathBuf,
    pub nudge: Nudge,
}

/// Pending nudges in spool order (oldest first), plus the spool files
/// that did not parse or validate. A malformed file is only a lost hint.
pub fn pending_nudges(state_dir: &Path) -> Result<(Vec<Spooled>, Vec<PathBuf>)> {
    let dir = spool_dir(state_dir);
    let mut paths = Vec::new();
    match std::fs::read_dir(&dir) {
        Ok(entries) => {
            for entry in entries {
                let entry =
                    entry.map_err(|e| Error::backend(format!("read {}: {e}", dir.display())))?;
                let path = entry.path();
                if path.extension().is_some_and(|ext| ext == "json") {
                    paths.push(path);
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(Error::backend(format!("read {}: {e}", dir.display()))),
    }
    paths.sort();
    let mut spooled = Vec::new();
    let mut malformed = Vec::new();
    for path in paths {
        let parsed = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Nudge>(&text).ok())
            .filter(|nudge| nudge.validate().is_ok());
        match parsed {
            Some(nudge) => spooled.push(Spooled { path, nudge }),
            None => malformed.push(path),
        }
    }
    Ok((spooled, malformed))
}

/// The last nudge-started run per (class, host).
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct NudgeState {
    pub last_nudge_run: BTreeMap<String, NudgeRun>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct NudgeRun {
    pub run_id: String,
    pub at_unix: u64,
}

pub fn load_nudge_state(state_dir: &Path) -> Result<NudgeState> {
    let path = nudge_state_path(state_dir);
    if !path.exists() {
        return Ok(NudgeState::default());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|e| Error::backend(format!("read {}: {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| Error::backend(format!("parse {}: {e}", path.display())))
}

fn save_nudge_state(state_dir: &Path, state: &NudgeState) -> Result<()> {
    let path = nudge_state_path(state_dir);
    let tmp = state_dir.join("nudge-state.json.tmp");
    let text = serde_json::to_string_pretty(state)
        .map_err(|e| Error::backend(format!("serialize nudge state: {e}")))?;
    std::fs::write(&tmp, text)
        .map_err(|e| Error::backend(format!("write {}: {e}", tmp.display())))?;
    std::fs::rename(&tmp, &path)
        .map_err(|e| Error::backend(format!("rename to {}: {e}", path.display())))
}

/// What the drain did for one nudged pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PairAction {
    /// A run started; `consumed` nudges were served by it.
    Ran { status: RunStatus, consumed: usize },
    /// The pair's last nudge-started run is under [`COALESCE_SECONDS`]
    /// old; its nudges wait for the next drain.
    Deferred,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DrainedPair {
    pub key: String,
    pub nudges: usize,
    pub action: PairAction,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DrainOutcome {
    pub pairs: Vec<DrainedPair>,
    /// Spool files that did not parse; they are removed as lost hints.
    pub malformed: usize,
}

impl DrainOutcome {
    /// How many runs this drain started.
    #[must_use]
    pub fn runs(&self) -> usize {
        self.pairs
            .iter()
            .filter(|p| matches!(p.action, PairAction::Ran { .. }))
            .count()
    }
}

/// Drain the spool: start one run per nudged (class, host) through
/// `start`, which receives the pair and the nudges it serves and runs the
/// leg's `run-once` from its own cursor. `external` carries nudges that
/// arrived another way (a fleet queue item for a cloud source); they are
/// coalesced with the spooled ones and are the caller's to acknowledge
/// once the returned outcome shows their pair ran.
///
/// Spool files are removed only after their pair's run completed and only
/// if they were read before it started. An overlap-skip or an error keeps
/// every nudge of the pair.
pub fn drain(
    state_dir: &Path,
    now_unix: u64,
    external: &[Nudge],
    mut start: impl FnMut(SourceClass, &str, &[Nudge]) -> Result<RunOutcome>,
) -> Result<DrainOutcome> {
    let (spooled, malformed) = pending_nudges(state_dir)?;
    let mut outcome = DrainOutcome {
        malformed: malformed.len(),
        ..DrainOutcome::default()
    };
    for path in &malformed {
        let _ = std::fs::remove_file(path);
    }

    // Group by pair, in first-seen order.
    let mut order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, (Vec<Nudge>, Vec<PathBuf>)> = BTreeMap::new();
    let items = spooled
        .into_iter()
        .map(|s| (s.nudge, Some(s.path)))
        .chain(external.iter().cloned().map(|n| (n, None)));
    for (nudge, path) in items {
        if nudge.validate().is_err() {
            outcome.malformed += 1;
            continue;
        }
        let key = nudge.key();
        let entry = groups.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            (Vec::new(), Vec::new())
        });
        entry.0.push(nudge);
        if let Some(path) = path {
            entry.1.push(path);
        }
    }

    let mut state = load_nudge_state(state_dir)?;
    for key in order {
        let (nudges, paths) = groups.remove(&key).expect("grouped");
        let recent = state
            .last_nudge_run
            .get(&key)
            .is_some_and(|run| now_unix.saturating_sub(run.at_unix) < COALESCE_SECONDS);
        if recent {
            outcome.pairs.push(DrainedPair {
                key,
                nudges: nudges.len(),
                action: PairAction::Deferred,
            });
            continue;
        }
        let first = &nudges[0];
        let run = start(first.class, &first.host, &nudges)?;
        if run.status != RunStatus::OverlapSkip {
            for path in &paths {
                let _ = std::fs::remove_file(path);
            }
            state.last_nudge_run.insert(
                key.clone(),
                NudgeRun {
                    run_id: run
                        .report
                        .as_ref()
                        .map(|r| r.run_id.clone())
                        .unwrap_or_default(),
                    at_unix: now_unix,
                },
            );
            save_nudge_state(state_dir, &state)?;
        }
        outcome.pairs.push(DrainedPair {
            key,
            nudges: nudges.len(),
            action: PairAction::Ran {
                status: run.status,
                consumed: if run.status == RunStatus::OverlapSkip {
                    0
                } else {
                    nudges.len()
                },
            },
        });
    }
    Ok(outcome)
}

/// A leg that has a hook, with its sweep slot length.
#[derive(Clone, Debug)]
pub struct HookedLeg {
    pub class: SourceClass,
    pub host: String,
    pub slot_seconds: u64,
}

/// The `class@host` keys of hooked legs that are `hook-silent`: no
/// nudge-started run for more than [`HOOK_SILENT_SLOTS`] slots, while runs
/// since then still accepted items (the cursor advances without the hook).
pub fn hook_silent_legs(
    state_dir: &Path,
    legs: &[HookedLeg],
    now_unix: u64,
) -> Result<Vec<String>> {
    let sweep = load_state(state_dir)?;
    let nudges = load_nudge_state(state_dir)?;
    let mut silent = Vec::new();
    for leg in legs {
        let key = class_host_key(leg.class, &leg.host);
        let last = nudges.last_nudge_run.get(&key);
        let last_at = last.map_or(0, |run| run.at_unix);
        let window = HOOK_SILENT_SLOTS.saturating_mul(leg.slot_seconds);
        if now_unix.saturating_sub(last_at) <= window {
            continue;
        }
        let since = iso_now(last_at);
        let advancing = sweep.last_reports.iter().any(|row| {
            row.source_class == leg.class.name()
                && row.host == leg.host
                && row.items_accepted > 0
                && row.started_at.as_str() >= since.as_str()
                && last.is_none_or(|run| run.run_id != row.run_id)
        });
        if advancing {
            silent.push(key);
        }
    }
    Ok(silent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sweep::{CandidateFacts, Measurements, RunRequest, run_once};
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    const GIB: u64 = 1024 * 1024 * 1024;
    const CLASS: SourceClass = SourceClass::SessionLogs;
    const HOST: &str = "amd";

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("atlas-sweep-nudge-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// One session object that becomes final at `at`.
    #[derive(Clone)]
    struct Object {
        id: String,
        at: u64,
    }

    /// A leg run at `now` over every object final by then; the landed set
    /// makes it idempotent, as a cursor-bounded read would be.
    fn leg_run(state_dir: &Path, objects: &[Object], now: u64, run_id: &str) -> Result<RunOutcome> {
        let candidates = objects
            .iter()
            .filter(|o| o.at <= now)
            .map(|o| CandidateFacts {
                source_ref: o.id.clone(),
                bytes: 10,
                content_address: Some(format!("addr-{}", o.id)),
                terminal: true,
                has_substance: true,
                ..CandidateFacts::default()
            })
            .collect();
        run_once(
            state_dir,
            &RunRequest {
                run_id: run_id.to_string(),
                batch_id: run_id.to_string(),
                source_class: CLASS,
                host: HOST.to_string(),
                at: iso_now(now),
                now_unix: now,
                candidates,
                item_failures: Vec::new(),
                measurements: Measurements {
                    src_free_bytes: 500 * GIB,
                    src_volume_bytes: 1000 * GIB,
                    stg_free_bytes: 500 * GIB,
                    ..Measurements::default()
                },
                envelope: Vec::new(),
                embed_usd: 0.0,
                embedding_ledger_ref: None,
                embedding_ledger: None,
                embed_usd_median: None,
            },
        )
    }

    fn landed(state_dir: &Path) -> BTreeSet<String> {
        load_state(state_dir).expect("state").landed
    }

    #[test]
    fn nudges_are_content_free_and_idempotent() {
        let dir = temp_dir("write");
        let nudge = Nudge::new(CLASS, HOST, "opencode", "ses_123", 1_000);
        let a = write_nudge(&dir, &nudge).expect("write");
        let b = write_nudge(&dir, &nudge).expect("rewrite");
        assert_eq!(a, b, "the same nudge is one spool file");
        assert_eq!(pending_nudges(&dir).expect("pending").0.len(), 1);

        let mut big = nudge.clone();
        big.hint = "x".repeat(MAX_HINT_BYTES + 1);
        assert!(write_nudge(&dir, &big).is_err());
        let mut multiline = nudge.clone();
        multiline.hint = "line one\nline two".into();
        assert!(write_nudge(&dir, &multiline).is_err());
        let mut no_host = nudge;
        no_host.host.clear();
        assert!(write_nudge(&dir, &no_host).is_err());

        std::fs::write(dir.join("nudges/00000000000000000001-bad.json"), "{").expect("bad");
        let (ok, bad) = pending_nudges(&dir).expect("pending");
        assert_eq!((ok.len(), bad.len()), (1, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn drain_coalesces_a_burst_into_one_run_and_defers_within_the_window() {
        let dir = temp_dir("burst");
        for i in 0..5 {
            write_nudge(
                &dir,
                &Nudge::new(CLASS, HOST, "s", &format!("ses_{i}"), 100 + i),
            )
            .expect("nudge");
        }
        write_nudge(
            &dir,
            &Nudge::new(SourceClass::Reports, HOST, "r", "rep", 101),
        )
        .expect("other pair");
        let mut started = Vec::new();
        let outcome = drain(&dir, 200, &[], |class, host, nudges| {
            started.push((class, host.to_string(), nudges.len()));
            leg_run(&dir, &[], 200, &format!("r-{}", class.name()))
        })
        .expect("drain");
        assert_eq!(outcome.runs(), 2);
        assert_eq!(started[0], (CLASS, HOST.to_string(), 5));
        assert!(pending_nudges(&dir).expect("pending").0.is_empty());

        // A nudge 30 seconds after the run waits; past the window it runs.
        write_nudge(&dir, &Nudge::new(CLASS, HOST, "s", "ses_9", 220)).expect("nudge");
        let deferred = drain(&dir, 230, &[], |_, _, _| unreachable!("deferred")).expect("drain");
        assert_eq!(deferred.pairs[0].action, PairAction::Deferred);
        assert_eq!(pending_nudges(&dir).expect("pending").0.len(), 1);
        let later = drain(&dir, 200 + COALESCE_SECONDS, &[], |_, _, _| {
            leg_run(&dir, &[], 260, "r-later")
        })
        .expect("drain");
        assert_eq!(later.runs(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mid_run_and_overlap_nudges_survive_for_the_next_drain() {
        let dir = temp_dir("midrun");
        write_nudge(&dir, &Nudge::new(CLASS, HOST, "s", "a", 100)).expect("nudge");
        let outcome = drain(&dir, 100, &[], |class, host, _| {
            // The hook fires again while the run is in flight.
            write_nudge(&dir, &Nudge::new(class, host, "s", "b", 100)).expect("mid-run");
            leg_run(&dir, &[], 100, "r1")
        })
        .expect("drain");
        assert_eq!(outcome.runs(), 1);
        let (left, _) = pending_nudges(&dir).expect("pending");
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].nudge.hint, "b");

        // Another runner holds the pair's lock: the nudge is kept.
        let held =
            crate::sweep::SweepLock::acquire(&dir, CLASS, HOST, "other", 1_000).expect("lock");
        assert!(held.is_some());
        let skipped =
            drain(&dir, 1_000, &[], |_, _, _| leg_run(&dir, &[], 1_000, "r2")).expect("drain");
        assert_eq!(
            skipped.pairs[0].action,
            PairAction::Ran {
                status: RunStatus::OverlapSkip,
                consumed: 0
            }
        );
        assert_eq!(pending_nudges(&dir).expect("pending").0.len(), 1);
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The design's §2 model test: duplicate, lost, mid-run and burst
    /// nudges, with drains every 15 minutes over an hourly schedule floor,
    /// land exactly what a schedule-only run lands.
    #[test]
    fn nudged_state_equals_a_schedule_only_run() {
        const SLOT: u64 = 3_600;
        const DRAIN: u64 = 900;
        const END: u64 = 4 * SLOT;
        let objects: Vec<Object> = [
            ("dup", 100),
            ("lost", 700),
            ("burst-1", 2_000),
            ("burst-2", 2_005),
            ("burst-3", 2_010),
            ("burst-4", 2_030),
            ("trigger", 4_400),
            ("mid-run", 4_501),
            ("late", 9_000),
            ("unhooked", 12_000),
        ]
        .into_iter()
        .map(|(id, at)| Object {
            id: id.to_string(),
            at,
        })
        .collect();

        // Schedule only: one run per slot, plus the closing run at END.
        let schedule_dir = temp_dir("model-schedule");
        let mut schedule_runs = 0;
        for t in (SLOT..=END).step_by(SLOT as usize) {
            leg_run(&schedule_dir, &objects, t, &format!("s-{t}")).expect("schedule run");
            schedule_runs += 1;
        }

        // Hooks plus drains, over the same schedule floor.
        let dir = temp_dir("model-nudged");
        let hook = |id: &str, at: u64| {
            write_nudge(&dir, &Nudge::new(CLASS, HOST, "sessions", id, at)).expect("nudge")
        };
        let mut nudged_runs = 0;
        let mut first_landed: BTreeMap<String, u64> = BTreeMap::new();
        for t in (DRAIN..=END).step_by(DRAIN as usize) {
            // Hooks that fired in (t - DRAIN, t]: the duplicate fires twice,
            // the lost one never fires, the burst fires four times.
            for o in objects.iter().filter(|o| o.at > t - DRAIN && o.at <= t) {
                match o.id.as_str() {
                    "lost" | "unhooked" | "mid-run" => {}
                    "dup" => {
                        hook(&o.id, o.at);
                        hook(&o.id, o.at + 1);
                    }
                    _ => {
                        hook(&o.id, o.at);
                    }
                }
            }
            let outcome = drain(&dir, t, &[], |_, _, _| {
                // The mid-run object becomes final, and its hook fires,
                // after this run read its candidates; the nudge must
                // survive to the next drain.
                if t == 4_500 {
                    hook("mid-run", 4_501);
                }
                nudged_runs += 1;
                leg_run(&dir, &objects, t, &format!("n-{t}"))
            })
            .expect("drain");
            if t == 2_700 {
                // The four burst nudges arrived within 30 s: one run.
                assert_eq!(outcome.pairs.len(), 1);
                assert_eq!(outcome.pairs[0].nudges, 4);
            }
            if t % SLOT == 0 {
                leg_run(&dir, &objects, t, &format!("s-{t}")).expect("schedule floor");
            }
            for id in landed(&dir) {
                first_landed.entry(id).or_insert(t);
            }
        }

        assert_eq!(landed(&dir), landed(&schedule_dir));
        assert_eq!(landed(&dir).len(), objects.len());
        assert!(pending_nudges(&dir).expect("pending").0.is_empty());
        // Duplicates cost runs, not data; hooks cut latency for the burst.
        assert!(nudged_runs >= 3, "nudged runs {nudged_runs}");
        assert_eq!(schedule_runs, 4);
        assert_eq!(first_landed["addr-burst-1"], 2_700);
        assert_eq!(first_landed["addr-mid-run"], 5_400);
        assert_eq!(first_landed["addr-unhooked"], END);
        let _ = std::fs::remove_dir_all(&schedule_dir);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hook_silent_flags_a_leg_whose_cursor_advances_without_its_hook() {
        let dir = temp_dir("silent");
        let objects = vec![
            Object {
                id: "a".into(),
                at: 10,
            },
            Object {
                id: "b".into(),
                at: 20_000,
            },
        ];
        write_nudge(&dir, &Nudge::new(CLASS, HOST, "s", "a", 10)).expect("nudge");
        drain(&dir, 100, &[], |_, _, _| {
            leg_run(&dir, &objects, 100, "n-100")
        })
        .expect("drain");
        let legs = [HookedLeg {
            class: CLASS,
            host: HOST.to_string(),
            slot_seconds: 900,
        }];
        // Within three slots of the nudge-started run: fine.
        assert!(
            hook_silent_legs(&dir, &legs, 2_000)
                .expect("hooks")
                .is_empty()
        );
        // Past three slots but nothing new accepted: quiet, not silent.
        leg_run(&dir, &objects, 3_000, "s-3000").expect("schedule");
        assert!(
            hook_silent_legs(&dir, &legs, 5_000)
                .expect("hooks")
                .is_empty()
        );
        // A schedule run accepts new items while the hook stays quiet.
        leg_run(&dir, &objects, 21_600, "s-21600").expect("schedule");
        assert_eq!(
            hook_silent_legs(&dir, &legs, 21_600).expect("hooks"),
            ["session-logs@amd"]
        );
        // External (queue-borne) nudges count like spooled ones.
        let external = [Nudge::new(CLASS, HOST, "s", "c", 21_700)];
        let outcome = drain(&dir, 21_700, &external, |_, _, _| {
            leg_run(&dir, &objects, 21_700, "n-21700")
        })
        .expect("drain");
        assert_eq!(outcome.runs(), 1);
        assert!(
            hook_silent_legs(&dir, &legs, 21_700)
                .expect("hooks")
                .is_empty()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
