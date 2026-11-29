//! The group log: the events one node has recorded for its groups, kept in a file, one JSON object
//! per line (P6.7a and P6.7b).
//!
//! The log stands in for the events sync will carry. Every recorded event is kept, including the
//! ones the fold refuses, so the fold decides what took effect and the file is the author's record.
//! Each event names as its `after` the IDs that were the log's heads when it was recorded, so it
//! comes after every event before it. The fold needs that: it refuses an `after` it cannot place.
//!
//! Events are not signed here. The caller names the author, and the log is trusted as the file the
//! node keeps. Signature checks belong to the event store (see [`id_store::chain`]).

use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use anyhow::{Context, Result};
use p2panda_core::Hash;

use super::fold::{FoldError, Outcome, Projection, fold};

use super::{Body, Event, Key};

/// The file a node keeps its group log in, under its data directory.
pub const FILE_NAME: &str = "groups.jsonl";

/// What one recorded event did: its ID, and what the fold made of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    /// The event's ID.
    pub event: Hash,
    /// Whether it took effect, or why not.
    pub outcome: Outcome,
}

/// How much of a [`GroupLog::record_pair`] was appended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PairAppend {
    /// Both events were appended.
    Both,
    /// Only the first event was appended: it was refused, and a refused event is kept as the
    /// author's record, as a single `record` keeps it. The second was dropped unrecorded.
    FirstOnly,
    /// Neither event was appended: the second was refused, so the pair was rolled back and the
    /// first leaves no trace.
    Neither,
}

/// Forms an event by `author` after `events`: it names the events' heads in its `after`, and its
/// ID is the hash of the event with a placeholder ID. Each event names every event before it, so
/// two events never serialize alike, and the ID is unique.
fn form_event(events: &[Event], author: Key, group: Option<Hash>, body: Body) -> Result<Event> {
    let at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .ok();
    let mut event = Event {
        id: Hash::from_bytes([0; 32]),
        author,
        after: heads_of(events),
        group,
        at,
        body,
    };
    event.id = Hash::digest(serde_json::to_vec(&event)?);
    Ok(event)
}

/// The IDs in `events` that no event in `events` names in its `after`.
fn heads_of(events: &[Event]) -> Vec<Hash> {
    let named: BTreeSet<Hash> = events
        .iter()
        .flat_map(|event| event.after.iter().copied())
        .collect();
    events
        .iter()
        .map(|event| event.id)
        .filter(|id| !named.contains(id))
        .collect()
}

/// The events one node has recorded, read from and appended to a file.
#[derive(Debug)]
pub struct GroupLog {
    path: PathBuf,
    events: Vec<Event>,
}

impl GroupLog {
    /// Opens the log at `path`. A file that does not exist is an empty log.
    ///
    /// A torn final line, left by a crash mid-append, is dropped and
    /// truncated away: that event was never acknowledged, and keeping it
    /// would glue it onto the next append. A newline-terminated line that
    /// does not parse was fully written, so it is corruption and stays
    /// fatal, mirroring `Outbox::open` and the world journal.
    ///
    /// # Errors
    ///
    /// Fails if the file cannot be read, or a complete line is not an event.
    pub fn open(path: &Path) -> Result<Self> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error).with_context(|| format!("read {}", path.display())),
        };
        let mut events = Vec::new();
        let mut kept = 0;
        for (number, line) in bytes.split_inclusive(|byte| *byte == b'\n').enumerate() {
            if !line.ends_with(b"\n") {
                tracing::warn!(
                    "group log {}: dropping torn final entry at byte {kept}",
                    path.display()
                );
                break;
            }
            let text = std::str::from_utf8(line).with_context(|| {
                format!("{}: line {} is not an event", path.display(), number + 1)
            })?;
            if text.trim().is_empty() {
                kept += line.len();
                continue;
            }
            match serde_json::from_str::<Event>(text.trim_end()) {
                Ok(event) => {
                    events.push(event);
                    kept += line.len();
                }
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("{}: line {} is not an event", path.display(), number + 1)
                    });
                }
            }
        }
        if kept < bytes.len() {
            OpenOptions::new()
                .write(true)
                .open(path)
                .with_context(|| format!("open {} to truncate its torn tail", path.display()))?
                .set_len(kept as u64)
                .with_context(|| format!("truncate torn tail of {}", path.display()))?;
        }
        Ok(Self {
            path: path.to_path_buf(),
            events,
        })
    }

    /// Every recorded event, in the order it was recorded.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// The groups the events give, and what became of each event.
    ///
    /// # Errors
    ///
    /// Fails if the events cannot be folded.
    pub fn projection(&self) -> Result<Projection, FoldError> {
        fold(&self.events)
    }

    /// Records an event by `author`, in `group` if it names one, after every event in the log. The
    /// fold decides its effect, and the event is written whether or not it took effect.
    ///
    /// # Errors
    ///
    /// Fails if the events cannot be folded, or the file cannot be written. Nothing is written when
    /// the fold fails.
    pub fn record(&mut self, author: Key, group: Option<Hash>, body: Body) -> Result<Recorded> {
        let event = form_event(&self.events, author, group, body)?;
        let id = event.id;
        let mut next = self.events.clone();
        next.push(event);
        let outcome = fold(&next)?
            .outcome(&id)
            .cloned()
            .context("the fold did not decide the event")?;
        if let Some(added) = next.last() {
            self.append(added)?;
        }
        self.events = next;
        Ok(Recorded { event: id, outcome })
    }

    /// Records two events as a pair gated on the second, for an action that is only worth
    /// recording whole (a delegation's mode change and its grant, #14877). Both events are formed
    /// in order — the second names the first in its `after` — and judged by one fold of the log
    /// extended with both, which is exactly the judgment two sequential `record` calls would
    /// reach, because the fold is a pure function of the event list.
    ///
    /// The appends follow the outcomes: both events are appended when both take effect; when the
    /// second is refused, neither is appended, so the first leaves no trace; when the first is
    /// refused, it alone is appended, as a single `record` keeps a refused event as the author's
    /// record, and the second is dropped unrecorded. The returned outcomes are the trial fold's,
    /// so the caller can report a refusal that was never recorded.
    ///
    /// # Errors
    ///
    /// Fails if the events cannot be folded, or the file cannot be written. Nothing is written
    /// when the fold fails.
    pub(crate) fn record_pair(
        &mut self,
        author: Key,
        group: Hash,
        first: Body,
        second: Body,
    ) -> Result<(Recorded, Recorded, PairAppend)> {
        let first = form_event(&self.events, author, Some(group), first)?;
        let mut trial = self.events.clone();
        trial.push(first.clone());
        let second = form_event(&trial, author, Some(group), second)?;
        trial.push(second.clone());
        let projection = fold(&trial)?;
        let first_outcome = projection
            .outcome(&first.id)
            .cloned()
            .context("the fold did not decide the first event")?;
        let second_outcome = projection
            .outcome(&second.id)
            .cloned()
            .context("the fold did not decide the second event")?;
        let first_id = first.id;
        let second_id = second.id;
        let appended = match (&first_outcome, &second_outcome) {
            (Outcome::Applied, Outcome::Applied) => {
                self.append(&first)?;
                self.append(&second)?;
                self.events = trial;
                PairAppend::Both
            }
            (Outcome::Refused(_), _) => {
                self.append(&first)?;
                self.events.push(first);
                PairAppend::FirstOnly
            }
            (Outcome::Applied, Outcome::Refused(_)) => PairAppend::Neither,
        };
        Ok((
            Recorded {
                event: first_id,
                outcome: first_outcome,
            },
            Recorded {
                event: second_id,
                outcome: second_outcome,
            },
            appended,
        ))
    }

    /// Records an event that was already formed elsewhere, keeping its
    /// ID and its place in its own chain: the seeding path for events a
    /// config provisioned (#5119 slice 3). An event whose ID the log
    /// already holds is skipped and changes nothing, so seeding the
    /// same events on every start is a no-op after the first.
    ///
    /// # Errors
    ///
    /// Fails if the events cannot be folded, or the file cannot be
    /// written. Nothing is written when the fold fails.
    pub fn record_preformed(&mut self, event: &Event) -> Result<Option<Recorded>> {
        if self.events.iter().any(|held| held.id == event.id) {
            return Ok(None);
        }
        let mut next = self.events.clone();
        next.push(event.clone());
        let outcome = fold(&next)?
            .outcome(&event.id)
            .cloned()
            .context("the fold did not decide the event")?;
        self.append(event)?;
        self.events = next;
        Ok(Some(Recorded {
            event: event.id,
            outcome,
        }))
    }

    /// Appends one event as a line, and syncs it to disk.
    fn append(&self, event: &Event) -> Result<()> {
        append_with_parent_sync(&self.path, event, |dir| {
            std::fs::File::open(dir)?.sync_all()
        })
    }
}

/// [`GroupLog::append`] with the parent-directory sync step supplied by
/// the caller, so a test can inject the post-create sync failure that
/// must be reported instead of acknowledged as durable. Appends to an
/// existing file are durable once the file data is synced, but a freshly
/// created group log is a new directory entry: without a parent sync
/// after creation, a crash can lose the whole log even though the append
/// reported success — and [`GroupLog::open`] treats the missing file as
/// an empty log, so the event would disappear (and later events name it
/// in their `after`, which the fold then cannot place). The creation
/// path therefore syncs the parent and propagates a failure, which also
/// keeps the in-memory log unchanged (callers push only after this
/// returns).
fn append_with_parent_sync(
    path: &Path,
    event: &Event,
    sync_parent: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<()> {
    let mut line = serde_json::to_string(event)?;
    line.push('\n');
    let created = !path.exists();
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("open {}", path.display()))?;
    file.write_all(line.as_bytes())
        .with_context(|| format!("write {}", path.display()))?;
    file.sync_data()
        .with_context(|| format!("sync {}", path.display()))?;
    if created {
        let dir = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        sync_parent(dir).with_context(|| {
            format!(
                "sync {} (after create; the new file at {} is not durable)",
                dir.display(),
                path.display()
            )
        })?;
    }
    Ok(())
}

/// Parses an account key from its 64 hex characters.
///
/// # Errors
///
/// Fails if the text is not 64 hex characters.
pub fn key_from_hex(text: &str) -> Result<Key> {
    Ok(*hash_from_hex(text)?.as_bytes())
}

/// Parses an event or group ID from its 64 hex characters.
///
/// # Errors
///
/// Fails if the text is not 64 hex characters.
pub fn hash_from_hex(text: &str) -> Result<Hash> {
    Hash::from_str(text.trim()).with_context(|| format!("`{text}` is not 64 hex characters"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::groups::actions::NewGroup;
    use crate::groups::policy::{
        Delegation, Policy, RemoveMode, RemoveModeKind, RemovePolicy, Template,
    };
    use crate::groups::{Create, Delegate, MemberOp, Outcome, Refusal, Role};
    use tempfile::TempDir;

    const OWNER: Key = [1; 32];
    const ANN: Key = [2; 32];

    fn create_body() -> Body {
        Body::Create(Create {
            template: Template::Custom,
            policy: Policy::default(),
            members: Vec::new(),
            admins_on_create: false,
        })
    }

    #[test]
    fn test_record_preformed_seeds_once_and_then_skips() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        // Form the event in a scratch log, as provisioning forms it
        // away from the log it will seed.
        let scratch = dir.path().join("scratch.jsonl");
        let mut formed = GroupLog::open(&scratch).unwrap();
        let recorded = formed.record(OWNER, None, create_body()).unwrap();
        let event = formed.events()[0].clone();

        let mut log = GroupLog::open(&path).unwrap();
        let seeded = log.record_preformed(&event).unwrap().unwrap();
        assert_eq!(seeded.event, recorded.event);
        assert_eq!(seeded.outcome, Outcome::Applied);
        // Seeding the same event again changes nothing.
        assert!(log.record_preformed(&event).unwrap().is_none());
        assert_eq!(log.events().len(), 1);
        // And the seeded event is what a reopen reads back.
        let reopened = GroupLog::open(&path).unwrap();
        assert_eq!(reopened.events(), log.events());
        assert!(
            reopened
                .projection()
                .unwrap()
                .group(&recorded.event)
                .is_some()
        );
    }

    #[test]
    fn test_a_recorded_event_is_read_back_and_folds_the_same() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut log = GroupLog::open(&path).unwrap();
        let created = log.record(OWNER, None, create_body()).unwrap();
        assert_eq!(created.outcome, Outcome::Applied);

        let reopened = GroupLog::open(&path).unwrap();
        assert_eq!(reopened.events(), log.events());
        let projection = reopened.projection().unwrap();
        assert!(projection.group(&created.event).is_some());
    }

    #[test]
    fn test_a_refused_grant_rolls_back_its_mode_change() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut log = GroupLog::open(&path).unwrap();
        let group = log
            .create(
                OWNER,
                NewGroup::Normal {
                    max: None,
                    admins_on_create: false,
                },
            )
            .unwrap()
            .group;
        log.add(OWNER, group, ANN, Role::Read).unwrap();
        let before = log.events().len();

        // A grant to oneself is refused by the fold (BadGrantee). With a mode change attached,
        // the pair is atomic (#14877): neither event is recorded, and the mode is unchanged.
        let refused = log
            .delegate(
                OWNER,
                group,
                Delegate {
                    grantee: OWNER,
                    scope: Role::Read,
                    can_redelegate: false,
                    expires_at: None,
                },
                Some(Delegation::KeepPrior),
            )
            .unwrap();
        assert!(refused.mode_change.is_none());
        assert_eq!(
            refused.grant.unwrap().outcome,
            Outcome::Refused(Refusal::BadGrantee)
        );
        assert_eq!(log.events().len(), before);
        assert_eq!(
            log.view(group).unwrap().policy.delegation_mode(),
            Delegation::Cascade
        );

        // The same mode change with a grant that applies records both events.
        let applied = log
            .delegate(
                OWNER,
                group,
                Delegate {
                    grantee: ANN,
                    scope: Role::Read,
                    can_redelegate: false,
                    expires_at: None,
                },
                Some(Delegation::KeepPrior),
            )
            .unwrap();
        assert_eq!(applied.mode_change.unwrap().outcome, Outcome::Applied);
        assert_eq!(applied.grant.unwrap().outcome, Outcome::Applied);
        assert_eq!(log.events().len(), before + 2);
        assert_eq!(
            log.view(group).unwrap().policy.delegation_mode(),
            Delegation::KeepPrior
        );
    }

    #[test]
    fn test_a_refused_event_is_kept_with_its_refusal() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut log = GroupLog::open(&path).unwrap();
        let group = log.record(OWNER, None, create_body()).unwrap().event;
        let stranger = Body::Member(MemberOp::Add {
            member: ANN,
            role: Role::Read,
        });
        let refused = log.record(ANN, Some(group), stranger).unwrap();

        assert!(matches!(refused.outcome, Outcome::Refused(_)));
        assert_eq!(GroupLog::open(&path).unwrap().events().len(), 2);
    }

    #[test]
    fn test_remove_resolves_server_default_and_validates_before_recording() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut log = GroupLog::open(&path).unwrap();
        let group = log
            .create(
                OWNER,
                NewGroup::Normal {
                    max: None,
                    admins_on_create: false,
                },
            )
            .unwrap()
            .group;
        log.add(OWNER, group, ANN, Role::Read).unwrap();
        let policy = Policy {
            remove_policy: RemovePolicy {
                allowed_modes: vec![RemoveModeKind::Revoke],
                allowed_successors: Vec::new(),
                default_mode: RemoveMode::Revoke,
            },
            ..Policy::default()
        };
        log.record(OWNER, Some(group), Body::Policy(policy))
            .unwrap();

        let action = log
            .remove(OWNER, group, ANN, RemoveMode::ServerDefault)
            .unwrap();
        assert_eq!(action.outcome, Outcome::Applied);
        assert!(matches!(
            &log.events().last().unwrap().body,
            Body::Member(MemberOp::Remove {
                mode: RemoveMode::Revoke,
                ..
            })
        ));

        let before = log.events().len();
        assert!(
            log.remove(OWNER, group, OWNER, RemoveMode::KeepPrior)
                .is_err()
        );
        assert_eq!(
            log.events().len(),
            before,
            "a disallowed mode is not recorded"
        );

        let refused = log
            .record(
                OWNER,
                Some(group),
                Body::Member(MemberOp::Remove {
                    member: OWNER,
                    mode: RemoveMode::KeepPrior,
                }),
            )
            .unwrap();
        assert_eq!(
            refused.outcome,
            Outcome::Refused(Refusal::RemoveModeNotAllowed(RemoveModeKind::KeepPrior))
        );
    }

    #[test]
    fn test_legacy_remove_events_map_successor_to_a_deterministic_mode() {
        let member = Hash::from_bytes(ANN).to_hex();
        let successor = Hash::from_bytes([3; 32]).to_hex();
        let legacy_revoke = serde_json::json!({
            "Remove": { "member": member, "successor": null }
        });
        let legacy_transfer = serde_json::json!({
            "Remove": { "member": member, "successor": successor }
        });

        assert_eq!(
            serde_json::from_value::<MemberOp>(legacy_revoke).unwrap(),
            MemberOp::Remove {
                member: ANN,
                mode: RemoveMode::Revoke,
            }
        );
        assert_eq!(
            serde_json::from_value::<MemberOp>(legacy_transfer).unwrap(),
            MemberOp::Remove {
                member: ANN,
                mode: RemoveMode::Transfer(crate::groups::TransferOpts {
                    successor: crate::groups::RemoveSuccessor::Member([3; 32]),
                }),
            }
        );

        let encoded = serde_json::to_value(MemberOp::Remove {
            member: ANN,
            mode: RemoveMode::Revoke,
        })
        .unwrap();
        let remove = &encoded["Remove"];
        assert_eq!(remove["mode"], serde_json::json!("Revoke"));
        assert!(remove.get("successor").is_none());
    }

    #[test]
    fn test_each_event_names_every_head_before_it() {
        let dir = TempDir::new().unwrap();
        let mut log = GroupLog::open(&dir.path().join(FILE_NAME)).unwrap();
        let first = log.record(OWNER, None, create_body()).unwrap().event;
        let second = log.record(OWNER, None, create_body()).unwrap().event;
        assert_eq!(log.events()[1].after, vec![first]);
        assert_ne!(first, second);
    }

    #[test]
    fn test_a_line_that_is_not_an_event_is_an_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, "not json\n").unwrap();
        assert!(GroupLog::open(&path).is_err());
    }

    #[test]
    fn test_a_torn_final_fragment_is_dropped_and_truncated() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        // A log whose only content is a fragment: the writer crashed
        // mid-append, before the event was ever acknowledged.
        std::fs::write(&path, "{\"id\":\"abc").unwrap();
        let log = GroupLog::open(&path).unwrap();
        assert_eq!(log.events(), []);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
    }

    #[test]
    fn test_a_torn_fragment_after_valid_events_keeps_them_and_folds() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut log = GroupLog::open(&path).unwrap();
        let created = log.record(OWNER, None, create_body()).unwrap();
        drop(log);
        let good = std::fs::read(&path).unwrap();
        // A crash after the first byte of a multibyte name leaves invalid
        // UTF-8 in the unterminated final event.
        let mut torn = good.clone();
        torn.extend_from_slice(b"{\"name\":\"Jos");
        torn.push(0xc3); // First byte of "é".
        std::fs::write(&path, torn).unwrap();

        let mut reopened = GroupLog::open(&path).unwrap();
        assert_eq!(reopened.events().len(), 1);
        let projection = reopened.projection().unwrap();
        assert!(projection.group(&created.event).is_some());
        // The torn bytes are truncated, so the next append is not glued
        // onto them and replays cleanly on the next open.
        assert_eq!(std::fs::read(&path).unwrap(), good);
        reopened.record(OWNER, None, create_body()).unwrap();
        drop(reopened);
        assert_eq!(GroupLog::open(&path).unwrap().events().len(), 2);
    }

    #[test]
    fn test_a_parseable_torn_final_line_is_dropped_before_append() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let mut log = GroupLog::open(&path).unwrap();
        let first = log.record(OWNER, None, create_body()).unwrap().event;
        log.record(OWNER, None, create_body()).unwrap();
        drop(log);

        let complete = std::fs::read_to_string(&path).unwrap();
        let last_complete_line_end = complete[..complete.len() - 1].rfind('\n').unwrap() + 1;
        let kept = &complete[..last_complete_line_end];
        std::fs::write(&path, &complete[..complete.len() - 1]).unwrap();

        let mut reopened = GroupLog::open(&path).unwrap();
        assert_eq!(reopened.events().len(), 1);
        assert!(reopened.projection().unwrap().group(&first).is_some());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), kept);

        reopened.record(OWNER, None, create_body()).unwrap();
        drop(reopened);
        let roundtrip = GroupLog::open(&path).unwrap();
        assert_eq!(roundtrip.events().len(), 2);
        assert!(roundtrip.projection().unwrap().group(&first).is_some());
    }

    // Oracle (#16711): creating groups.jsonl is a new directory entry
    // and needs a parent-directory sync after the file sync; appending
    // to an existing log does not (the file-data sync already covers it).
    #[test]
    fn append_syncs_the_parent_only_when_it_creates_the_log() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let first = form_event(&[], OWNER, None, create_body()).unwrap();
        let second = form_event(std::slice::from_ref(&first), OWNER, None, create_body()).unwrap();

        let syncs = std::cell::Cell::new(0_u32);
        append_with_parent_sync(&path, &first, |synced_dir| {
            assert_eq!(synced_dir, dir.path());
            assert!(path.exists(), "sync ran before the file was created");
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(syncs.get(), 1, "creation must sync the parent directory");

        append_with_parent_sync(&path, &second, |_| {
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(syncs.get(), 1, "append to an existing log must not re-sync");

        assert_eq!(GroupLog::open(&path).unwrap().events().len(), 2);
    }

    // Oracle (#16711): a parent-directory sync failure on first creation
    // is returned to the caller as an error, not acknowledged as a
    // durable record.
    #[test]
    fn a_parent_sync_failure_on_creation_is_not_acknowledged() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join(FILE_NAME);
        let event = form_event(&[], OWNER, None, create_body()).unwrap();
        let error = append_with_parent_sync(&path, &event, |_| {
            Err(std::io::Error::other("injected directory sync failure"))
        })
        .unwrap_err();
        assert!(
            format!("{error:#}").contains("not durable"),
            "creation sync failure must propagate, got {error:#}"
        );
    }
}
