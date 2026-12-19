//! Gallery admission and its public transparency list (#10005; v3 design
//! `doc/2026-11-14T13-33-00Z_design_id_program_ecosystem_v3/`, G6).
//!
//! Validity is protocol, admission is policy (D6). Whether a verified record
//! is listed by *this* gallery is the operator's decision, and it binds only
//! this endpoint: a removed record keeps verifying, keeps its bundle file
//! here, and stays listed on any other host. What this module adds is that
//! the decision is never silent. Every removal, every refusal and every
//! reinstatement is appended to a [`TransparencyList`] that the gallery
//! serves publicly: the record's identity, when, and one of four reason
//! classes ([`ReasonClass`]).
//!
//! The default posture and the abuse response times are operator rulings,
//! so both are configuration ([`AdmissionConfig`], stored as
//! `operator/admission.json`), never constants:
//!
//! - [`AdmissionPosture::Open`]: every verified record is listed until it is
//!   removed.
//! - [`AdmissionPosture::Reviewed`]: a record is listed once the operator
//!   approves it; until then it is pending, and the operator may refuse it
//!   (which is public, like a removal).
//!
//! Switching posture changes what is listed at once, because a record's
//! visibility is computed from the posture, the approvals and the list.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::str::FromStr;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::program_bundle::{ProgramBundle, ProgramIdentity, check_identity};
use crate::world_session::{decode_hex, encode_hex};

/// Longest public note on one transparency entry, in bytes.
pub const MAX_NOTE_BYTES: usize = 500;

/// Most transparency entries one page of the list returns.
pub const MAX_TRANSPARENCY_PAGE: usize = 500;

/// File, under the operator directory, holding the admission configuration.
pub const ADMISSION_FILE: &str = "admission.json";

/// File, under the operator directory, holding the transparency list as one
/// JSON entry per line, appended in sequence order.
pub const TRANSPARENCY_FILE: &str = "transparency.jsonl";

/// File, under the operator directory, holding the approved content hashes.
pub const APPROVED_FILE: &str = "approved.json";

/// Domain separator for signed program tombstones (v2 ecosystem design).
pub const TOMBSTONE_DOMAIN: &[u8] = b"developing-today/id-program-tombstone/v1\0";

/// File, under the operator directory, holding verified signed tombstones as
/// one JSON object per line.
pub const TOMBSTONES_FILE: &str = "tombstones.jsonl";

/// Why the operator stopped listing a record (G6). The classes are coarse
/// on purpose: the list is auditable without publishing the details of an
/// abuse report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReasonClass {
    /// The content is unlawful where the operator runs the endpoint.
    IllegalContent,
    /// The program is malicious.
    Malware,
    /// The record is spam.
    Spam,
    /// The record breaks the operator's published policy.
    Policy,
}

impl ReasonClass {
    /// Every class, in the documented order.
    pub const ALL: [Self; 4] = [
        Self::IllegalContent,
        Self::Malware,
        Self::Spam,
        Self::Policy,
    ];

    /// The class's wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IllegalContent => "illegal_content",
            Self::Malware => "malware",
            Self::Spam => "spam",
            Self::Policy => "policy",
        }
    }
}

impl std::fmt::Display for ReasonClass {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ReasonClass {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|class| class.as_str() == text.replace('-', "_"))
            .ok_or_else(|| {
                format!(
                    "reason class is one of illegal_content, malware, spam or policy, not {text:?}"
                )
            })
    }
}

/// Which records the gallery lists before the operator has looked at them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionPosture {
    /// Every verified record is listed until it is removed.
    #[default]
    Open,
    /// A record is listed once the operator approves it.
    Reviewed,
}

impl AdmissionPosture {
    /// The posture's wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Reviewed => "reviewed",
        }
    }
}

impl FromStr for AdmissionPosture {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "open" => Ok(Self::Open),
            "reviewed" => Ok(Self::Reviewed),
            _ => Err(format!("posture is open or reviewed, not {text:?}")),
        }
    }
}

/// The operator's admission configuration, published with the list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdmissionConfig {
    /// Whether records are listed before review.
    #[serde(default)]
    pub posture: AdmissionPosture,
    /// The operator's stated response time for each reason class, in hours.
    /// A class without an entry has no stated commitment.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub response_hours: BTreeMap<ReasonClass, u32>,
    /// Ed25519 verifying keys (64-char lower-case hex) authorized to issue
    /// [`TombstoneRole::Operator`] tombstones. Empty means fail-closed: only
    /// author-signed tombstones are accepted.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub trusted_tombstone_keys: BTreeSet<String>,
}

/// What an operator did to a record's listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionAction {
    /// A listed record stopped being listed.
    Removed,
    /// A pending record was refused (reviewed posture).
    Refused,
    /// A removal or refusal was reversed, on appeal or otherwise.
    Reinstated,
}

/// One public admission decision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransparencyEntry {
    /// Position in the list, counting from 1 with no gaps.
    pub sequence: u64,
    /// When the operator recorded it, in Unix seconds by the operator's
    /// clock.
    pub at: u64,
    /// What was done.
    pub action: AdmissionAction,
    /// The record it was done to, exactly as signed.
    pub record: ProgramIdentity,
    /// The reason class. A reinstatement carries the class of the decision
    /// it reverses.
    pub reason: ReasonClass,
    /// For a reinstatement, the sequence of the removal or refusal it
    /// reverses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverses: Option<u64>,
    /// The operator's public note, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl TransparencyEntry {
    /// Whether this entry, as a record's latest, keeps it unlisted.
    #[must_use]
    pub const fn hides(&self) -> bool {
        matches!(
            self.action,
            AdmissionAction::Removed | AdmissionAction::Refused
        )
    }
}

/// Why an admission step or admission data was refused.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AdmissionError {
    /// No bundle with this content hash is held here.
    #[error("no bundle {0} is held here")]
    NotFound(String),
    /// The record is not listed, so there is nothing to remove.
    #[error("{0} is not listed")]
    NotListed(String),
    /// The record is not waiting for review.
    #[error("{0} is not pending review")]
    NotPending(String),
    /// The record is not removed or refused, so there is nothing to reverse.
    #[error("{0} is not removed or refused")]
    NotHidden(String),
    /// The note is longer than [`MAX_NOTE_BYTES`].
    #[error("a note is at most {MAX_NOTE_BYTES} bytes")]
    Note,
    /// The stored configuration, list or approvals are malformed.
    #[error("admission data: {0}")]
    Data(String),
    /// Reading or writing admission data failed.
    #[error("admission storage: {0}")]
    Storage(String),
    /// The record has a verified authoritative tombstone and cannot be reinstated or approved.
    #[error("bundle {0} is tombstoned and cannot be listed again")]
    Tombstoned(String),
}

/// The append-only public record of admission decisions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransparencyList {
    entries: Vec<TransparencyEntry>,
    latest: BTreeMap<String, usize>,
}

impl TransparencyList {
    /// Rebuild a list from its entries, checking that it is well formed:
    /// sequences count from 1 with no gaps, every identity is canonical,
    /// a removal follows a listing, a refusal follows nothing, and a
    /// reinstatement reverses its record's latest decision with that
    /// decision's reason class.
    ///
    /// # Errors
    ///
    /// The entries do not form such a list.
    pub fn from_entries(
        entries: impl IntoIterator<Item = TransparencyEntry>,
    ) -> Result<Self, AdmissionError> {
        let mut list = Self::default();
        for entry in entries {
            list.check_next(&entry)?;
            list.push(entry);
        }
        Ok(list)
    }

    /// Every entry, in sequence order.
    #[must_use]
    pub fn entries(&self) -> &[TransparencyEntry] {
        &self.entries
    }

    /// The entries after `sequence`, at most `limit` of them (and never
    /// more than [`MAX_TRANSPARENCY_PAGE`]).
    #[must_use]
    pub fn page(&self, after: u64, limit: usize) -> &[TransparencyEntry] {
        let start = usize::try_from(after)
            .unwrap_or(usize::MAX)
            .min(self.entries.len());
        let end = start
            .saturating_add(limit.min(MAX_TRANSPARENCY_PAGE))
            .min(self.entries.len());
        &self.entries[start..end]
    }

    /// The latest decision about the record with `content_hash`.
    #[must_use]
    pub fn latest(&self, content_hash: &str) -> Option<&TransparencyEntry> {
        self.latest
            .get(content_hash)
            .and_then(|&at| self.entries.get(at))
    }

    /// Whether the latest decision about this record keeps it unlisted.
    #[must_use]
    pub fn hides(&self, content_hash: &str) -> bool {
        self.latest(content_hash)
            .is_some_and(TransparencyEntry::hides)
    }

    /// How many entries the list holds.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the list is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn next_sequence(&self) -> u64 {
        u64::try_from(self.entries.len()).map_or(u64::MAX, |n| n.saturating_add(1))
    }

    fn check_next(&self, entry: &TransparencyEntry) -> Result<(), AdmissionError> {
        let data = |why: &str| AdmissionError::Data(format!("entry {}: {why}", entry.sequence));
        if entry.sequence != self.next_sequence() {
            return Err(data("is out of sequence"));
        }
        check_identity(&entry.record).map_err(|e| data(&e))?;
        if entry
            .note
            .as_ref()
            .is_some_and(|n| n.len() > MAX_NOTE_BYTES)
        {
            return Err(data("note is too long"));
        }
        let latest = self.latest(&entry.record.content_hash);
        match entry.action {
            AdmissionAction::Removed | AdmissionAction::Refused => {
                if entry.reverses.is_some() {
                    return Err(data("only a reinstatement reverses an entry"));
                }
                if latest.is_some_and(TransparencyEntry::hides) {
                    return Err(data("the record is already unlisted"));
                }
            }
            AdmissionAction::Reinstated => {
                let Some(latest) = latest.filter(|latest| latest.hides()) else {
                    return Err(data("nothing to reinstate"));
                };
                if entry.reverses != Some(latest.sequence) || entry.reason != latest.reason {
                    return Err(data(
                        "a reinstatement must reverse the record's latest decision",
                    ));
                }
                if entry.record != latest.record {
                    return Err(data("a reinstatement names the record it reverses"));
                }
            }
        }
        Ok(())
    }

    fn push(&mut self, entry: TransparencyEntry) {
        self.latest
            .insert(entry.record.content_hash.clone(), self.entries.len());
        self.entries.push(entry);
    }
}

/// A gallery's admission state: its configuration, its approvals and its
/// transparency list, kept under the operator directory when it has one.
#[derive(Clone, Debug, Default)]
pub struct Admission {
    config: AdmissionConfig,
    approved: BTreeSet<String>,
    list: TransparencyList,
}

impl Admission {
    /// Admission in memory with this configuration and no decisions.
    #[must_use]
    pub fn with_config(config: AdmissionConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// Load the admission data under `operator_dir`; a missing file means
    /// the default (open posture, nothing approved, an empty list).
    ///
    /// # Errors
    ///
    /// A file cannot be read or is malformed.
    pub fn load(operator_dir: &Path) -> Result<Self, AdmissionError> {
        let mut admission = Self::default();
        let config = operator_dir.join(ADMISSION_FILE);
        if config.is_file() {
            let bytes = std::fs::read(&config).map_err(|e| storage(&config, &e))?;
            admission.config = id_core::json_unique::from_slice_without_duplicate_keys(&bytes)
                .map_err(|e| AdmissionError::Data(format!("{}: {e}", config.display())))?;
        }
        let approved = operator_dir.join(APPROVED_FILE);
        if approved.is_file() {
            let bytes = std::fs::read(&approved).map_err(|e| storage(&approved, &e))?;
            let hashes: Vec<String> =
                id_core::json_unique::from_slice_without_duplicate_keys(&bytes)
                    .map_err(|e| AdmissionError::Data(format!("{}: {e}", approved.display())))?;
            admission.approved = hashes.into_iter().collect();
        }
        let list = operator_dir.join(TRANSPARENCY_FILE);
        if list.is_file() {
            let text = std::fs::read_to_string(&list).map_err(|e| storage(&list, &e))?;
            let entries = text
                .lines()
                .filter(|line| !line.trim().is_empty())
                .map(|line| {
                    id_core::json_unique::from_slice_without_duplicate_keys(line.as_bytes())
                        .map_err(|e| AdmissionError::Data(format!("{}: {e}", list.display())))
                })
                .collect::<Result<Vec<TransparencyEntry>, _>>()?;
            admission.list = TransparencyList::from_entries(entries)?;
        }
        Ok(admission)
    }

    /// The configuration in force.
    #[must_use]
    pub const fn config(&self) -> &AdmissionConfig {
        &self.config
    }

    /// The public transparency list.
    #[must_use]
    pub const fn list(&self) -> &TransparencyList {
        &self.list
    }

    /// Whether the record with `content_hash` is listed by this gallery,
    /// given that it holds the bundle.
    #[must_use]
    pub fn lists(&self, content_hash: &str) -> bool {
        !self.list.hides(content_hash)
            && (self.config.posture == AdmissionPosture::Open
                || self.approved.contains(content_hash))
    }

    /// Whether the record is waiting for the operator (reviewed posture).
    #[must_use]
    pub fn is_pending(&self, content_hash: &str) -> bool {
        self.config.posture == AdmissionPosture::Reviewed
            && !self.approved.contains(content_hash)
            && !self.list.hides(content_hash)
    }

    /// Change the configuration, storing it under `operator_dir` if given.
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    pub fn set_config(
        &mut self,
        config: AdmissionConfig,
        operator_dir: Option<&Path>,
    ) -> Result<(), AdmissionError> {
        if let Some(dir) = operator_dir {
            write_json(&dir.join(ADMISSION_FILE), &config)?;
        }
        self.config = config;
        Ok(())
    }

    /// Approve a pending record so it is listed. Approval is not a public
    /// decision: listing is what the gallery does by default.
    ///
    /// # Errors
    ///
    /// The record is not pending, or the approvals cannot be stored.
    pub fn approve(
        &mut self,
        content_hash: &str,
        operator_dir: Option<&Path>,
    ) -> Result<(), AdmissionError> {
        if !self.is_pending(content_hash) {
            return Err(AdmissionError::NotPending(content_hash.to_owned()));
        }
        self.approve_unchecked(content_hash, operator_dir)
    }

    /// Record that a listed record is removed from this gallery.
    ///
    /// # Errors
    ///
    /// The record is not listed, the note is too long, or the list cannot
    /// be stored.
    pub fn remove(
        &mut self,
        record: ProgramIdentity,
        reason: ReasonClass,
        at: u64,
        note: Option<String>,
        operator_dir: Option<&Path>,
    ) -> Result<TransparencyEntry, AdmissionError> {
        if !self.lists(&record.content_hash) {
            return Err(AdmissionError::NotListed(record.content_hash));
        }
        self.decide(
            AdmissionAction::Removed,
            record,
            reason,
            at,
            note,
            operator_dir,
        )
    }

    /// Record that a pending record is refused.
    ///
    /// # Errors
    ///
    /// The record is not pending, the note is too long, or the list cannot
    /// be stored.
    pub fn refuse(
        &mut self,
        record: ProgramIdentity,
        reason: ReasonClass,
        at: u64,
        note: Option<String>,
        operator_dir: Option<&Path>,
    ) -> Result<TransparencyEntry, AdmissionError> {
        if !self.is_pending(&record.content_hash) {
            return Err(AdmissionError::NotPending(record.content_hash));
        }
        self.decide(
            AdmissionAction::Refused,
            record,
            reason,
            at,
            note,
            operator_dir,
        )
    }

    /// Reverse the record's removal or refusal, and approve it so it is
    /// listed under either posture.
    ///
    /// # Errors
    ///
    /// The record is not removed or refused, the note is too long, or the
    /// list cannot be stored.
    pub fn reinstate(
        &mut self,
        content_hash: &str,
        at: u64,
        note: Option<String>,
        operator_dir: Option<&Path>,
    ) -> Result<TransparencyEntry, AdmissionError> {
        let Some(latest) = self.list.latest(content_hash).filter(|e| e.hides()) else {
            return Err(AdmissionError::NotHidden(content_hash.to_owned()));
        };
        let (record, reason, reverses) = (latest.record.clone(), latest.reason, latest.sequence);
        let entry = self.append(
            TransparencyEntry {
                sequence: self.list.next_sequence(),
                at,
                action: AdmissionAction::Reinstated,
                record,
                reason,
                reverses: Some(reverses),
                note,
            },
            operator_dir,
        )?;
        self.approve_unchecked(content_hash, operator_dir)?;
        Ok(entry)
    }

    fn decide(
        &mut self,
        action: AdmissionAction,
        record: ProgramIdentity,
        reason: ReasonClass,
        at: u64,
        note: Option<String>,
        operator_dir: Option<&Path>,
    ) -> Result<TransparencyEntry, AdmissionError> {
        self.append(
            TransparencyEntry {
                sequence: self.list.next_sequence(),
                at,
                action,
                record,
                reason,
                reverses: None,
                note,
            },
            operator_dir,
        )
    }

    fn append(
        &mut self,
        entry: TransparencyEntry,
        operator_dir: Option<&Path>,
    ) -> Result<TransparencyEntry, AdmissionError> {
        if entry
            .note
            .as_ref()
            .is_some_and(|n| n.len() > MAX_NOTE_BYTES)
        {
            return Err(AdmissionError::Note);
        }
        self.list.check_next(&entry)?;
        if let Some(dir) = operator_dir {
            append_line(&dir.join(TRANSPARENCY_FILE), &entry)?;
        }
        self.list.push(entry.clone());
        Ok(entry)
    }

    fn approve_unchecked(
        &mut self,
        content_hash: &str,
        operator_dir: Option<&Path>,
    ) -> Result<(), AdmissionError> {
        let mut approved = self.approved.clone();
        if !approved.insert(content_hash.to_owned()) {
            return Ok(());
        }
        if let Some(dir) = operator_dir {
            write_json(&dir.join(APPROVED_FILE), &approved)?;
        }
        self.approved = approved;
        Ok(())
    }
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), AdmissionError> {
    write_json_with_parent_sync(path, value, |dir| std::fs::File::open(dir)?.sync_all())
}

/// [`write_json`] with the parent-directory sync step supplied by the
/// caller, so a test can inject the post-rename sync failure that must be
/// reported as [`AdmissionError::Storage`] instead of acknowledged as
/// durable. The sync runs after `persist`: without it, a crash can lose
/// the rename itself, so `set_config`/`approve` would report an operator
/// decision durable that [`Admission::load`] never sees on restart.
fn write_json_with_parent_sync(
    path: &Path,
    value: &impl Serialize,
    sync_parent: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), AdmissionError> {
    let dir = path
        .parent()
        .ok_or_else(|| AdmissionError::Storage(format!("{} has no parent", path.display())))?;
    std::fs::create_dir_all(dir).map_err(|e| storage(dir, &e))?;
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|e| AdmissionError::Storage(e.to_string()))?;
    let mut staged = tempfile::NamedTempFile::new_in(dir).map_err(|e| storage(dir, &e))?;
    std::io::Write::write_all(&mut staged, &bytes).map_err(|e| storage(path, &e))?;
    staged.as_file().sync_all().map_err(|e| storage(path, &e))?;
    staged.persist(path).map_err(|e| storage(path, &e.error))?;
    sync_parent(dir).map_err(|e| {
        AdmissionError::Storage(format!(
            "{}: {e} (after rename; the write at {} is not durable)",
            dir.display(),
            path.display()
        ))
    })?;
    Ok(())
}

fn append_line(path: &Path, entry: &TransparencyEntry) -> Result<(), AdmissionError> {
    append_line_with_parent_sync(path, entry, |dir| std::fs::File::open(dir)?.sync_all())
}

/// [`append_line`] with the parent-directory sync step supplied by the
/// caller. Appends to an existing file are durable once the file data is
/// synced, but a freshly created transparency log is a new directory
/// entry: without a parent sync after creation, the same crash window
/// that [`write_json_with_parent_sync`] closes would lose the whole log,
/// so the creation path syncs the parent and propagates a failure.
fn append_line_with_parent_sync(
    path: &Path,
    entry: &TransparencyEntry,
    sync_parent: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<(), AdmissionError> {
    let dir = path
        .parent()
        .ok_or_else(|| AdmissionError::Storage(format!("{} has no parent", path.display())))?;
    std::fs::create_dir_all(dir).map_err(|e| storage(dir, &e))?;
    let mut line = serde_json::to_vec(entry).map_err(|e| AdmissionError::Storage(e.to_string()))?;
    line.push(b'\n');
    let created = !path.exists();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| storage(path, &e))?;
    std::io::Write::write_all(&mut file, &line).map_err(|e| storage(path, &e))?;
    file.sync_all().map_err(|e| storage(path, &e))?;
    if created {
        sync_parent(dir).map_err(|e| {
            AdmissionError::Storage(format!(
                "{}: {e} (after create; the new file at {} is not durable)",
                dir.display(),
                path.display()
            ))
        })?;
    }
    Ok(())
}

fn storage(path: &Path, error: &std::io::Error) -> AdmissionError {
    AdmissionError::Storage(format!("{}: {error}", path.display()))
}

/// Who issued a signed [`ProgramTombstone`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TombstoneRole {
    /// The program's own author key (`issuer == record.author`).
    Author,
    /// A gallery operator key listed in [`AdmissionConfig::trusted_tombstone_keys`].
    Operator,
}

/// The signed payload of a permanent, authoritative delisting tombstone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramTombstone {
    /// The exact program identity (`author`, `name`, `version`, `content_hash`).
    pub record: ProgramIdentity,
    /// Whether this tombstone is author speech or operator policy.
    pub role: TombstoneRole,
    /// 64-char lower-case hex Ed25519 verifying key that signed this tombstone.
    pub issuer: String,
    /// Monotonic sequence number per `(content_hash, issuer)`, starting at 1.
    pub seq: u64,
    /// Unix seconds when the tombstone was issued.
    pub issued_at: u64,
    /// Coarse reason class.
    pub reason: ReasonClass,
    /// Optional short public note (at most [`MAX_NOTE_BYTES`] bytes).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Wire wrapper holding the exact canonical JSON string that was signed and its
/// 128-char lower-case hex Ed25519 signature over
/// `TOMBSTONE_DOMAIN || blake3(tombstone.as_bytes())`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedProgramTombstone {
    /// Exact JSON text covered by `signature`.
    pub tombstone: String,
    /// 128-char lower-case hex Ed25519 signature.
    pub signature: String,
}

/// Why a tombstone was refused or could not be loaded/saved.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TombstoneError {
    /// The tombstone JSON, fields, sequence, or identity are malformed.
    #[error("invalid tombstone: {0}")]
    Invalid(String),
    /// The Ed25519 signature or key encoding did not verify strictly.
    #[error("tombstone signature verification failed")]
    Signature,
    /// The issuer is not authorized for the tombstone's role.
    #[error("unauthorized tombstone issuer: {0}")]
    Unauthorized(String),
    /// Two different tombstones share the same `(content_hash, issuer, seq)`.
    #[error("conflicting tombstone equivocation for {content_hash} by {issuer} at seq {seq}")]
    Equivocation {
        /// The tombstoned content hash.
        content_hash: String,
        /// The issuer key.
        issuer: String,
        /// The conflicting sequence number.
        seq: u64,
    },
    /// The tombstone note exceeds [`MAX_NOTE_BYTES`].
    #[error("a tombstone note is at most {MAX_NOTE_BYTES} bytes")]
    Note,
    /// The bundle matches an active tombstone and cannot be installed or published.
    #[error("bundle {0} is tombstoned")]
    Tombstoned(String),
    /// Reading or writing `operator/tombstones.jsonl` failed.
    #[error("tombstone storage: {0}")]
    Storage(String),
}

impl TombstoneError {
    /// A stable short code for wire protocols and logs.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "invalid_tombstone",
            Self::Signature => "tombstone_signature",
            Self::Unauthorized(_) => "tombstone_unauthorized",
            Self::Equivocation { .. } => "tombstone_equivocation",
            Self::Note => "tombstone_note_too_long",
            Self::Tombstoned(_) => "tombstoned",
            Self::Storage(_) => "tombstone_storage",
        }
    }
}

fn tombstone_message(tombstone_json: &str) -> Vec<u8> {
    let mut message = TOMBSTONE_DOMAIN.to_vec();
    message.extend_from_slice(blake3::hash(tombstone_json.as_bytes()).as_bytes());
    message
}

fn is_lower_hex_of_len(text: &str, bytes: usize) -> bool {
    text.len() == bytes * 2
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn check_tombstone_fields(tombstone: &ProgramTombstone) -> Result<(), TombstoneError> {
    if tombstone.seq < 1 {
        return Err(TombstoneError::Invalid("seq must be >= 1".to_owned()));
    }
    if tombstone
        .note
        .as_ref()
        .is_some_and(|n| n.len() > MAX_NOTE_BYTES)
    {
        return Err(TombstoneError::Note);
    }
    check_identity(&tombstone.record).map_err(|e| TombstoneError::Invalid(e.to_string()))?;
    if !is_lower_hex_of_len(&tombstone.issuer, 32) {
        return Err(TombstoneError::Invalid(
            "issuer must be 64 lower-case hex characters".to_owned(),
        ));
    }
    if tombstone.role == TombstoneRole::Author && tombstone.issuer != tombstone.record.author {
        return Err(TombstoneError::Unauthorized(
            "author tombstone issuer must equal record.author".to_owned(),
        ));
    }
    Ok(())
}

impl SignedProgramTombstone {
    /// Sign `tombstone` with `signing_key`.
    ///
    /// # Errors
    ///
    /// Fields are invalid or `signing_key` does not match `tombstone.issuer`
    /// (or `record.author` for [`TombstoneRole::Author`]).
    pub fn sign(
        tombstone: &ProgramTombstone,
        signing_key: &SigningKey,
    ) -> Result<Self, TombstoneError> {
        check_tombstone_fields(tombstone)?;
        let expected_issuer = encode_hex(&signing_key.verifying_key().to_bytes());
        if tombstone.issuer != expected_issuer {
            return Err(TombstoneError::Unauthorized(
                "signing key does not match tombstone issuer".to_owned(),
            ));
        }
        let json = serde_json::to_string(tombstone)
            .map_err(|e| TombstoneError::Invalid(e.to_string()))?;
        let signature = signing_key.sign(&tombstone_message(&json));
        Ok(Self {
            tombstone: json,
            signature: encode_hex(&signature.to_bytes()),
        })
    }

    /// Parse (rejecting duplicate JSON keys) and strictly verify the Ed25519
    /// signature and structural/author-role invariants.
    ///
    /// # Errors
    ///
    /// Malformed JSON, duplicate keys, bad fields, invalid signature, or an
    /// author-role tombstone signed by someone other than `record.author`.
    pub fn verify(&self) -> Result<ProgramTombstone, TombstoneError> {
        let parsed: ProgramTombstone =
            id_core::json_unique::from_slice_without_duplicate_keys(self.tombstone.as_bytes())
                .map_err(|e| TombstoneError::Invalid(e.to_string()))?;
        check_tombstone_fields(&parsed)?;
        if !is_lower_hex_of_len(&self.signature, 64) {
            return Err(TombstoneError::Signature);
        }
        let issuer_bytes: [u8; 32] = decode_hex(&parsed.issuer)
            .and_then(|v| v.try_into().ok())
            .ok_or(TombstoneError::Signature)?;
        let sig_bytes: [u8; 64] = decode_hex(&self.signature)
            .and_then(|v| v.try_into().ok())
            .ok_or(TombstoneError::Signature)?;
        let verifying_key =
            VerifyingKey::from_bytes(&issuer_bytes).map_err(|_| TombstoneError::Signature)?;
        let signature = Signature::from_bytes(&sig_bytes);
        verifying_key
            .verify_strict(&tombstone_message(&self.tombstone), &signature)
            .map_err(|_| TombstoneError::Signature)?;
        Ok(parsed)
    }

    /// Verify cryptographically AND check role authorization against
    /// `trusted_operators` (fail-closed when empty for operator tombstones).
    ///
    /// # Errors
    ///
    /// Fails if [`Self::verify`] fails or if an operator tombstone's issuer is
    /// not in `trusted_operators`.
    pub fn verify_authorized(
        &self,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<ProgramTombstone, TombstoneError> {
        let parsed = self.verify()?;
        if parsed.role == TombstoneRole::Operator && !trusted_operators.contains(&parsed.issuer) {
            return Err(TombstoneError::Unauthorized(format!(
                "operator key {} is not trusted",
                parsed.issuer
            )));
        }
        Ok(parsed)
    }
}

/// Convergent, monotonic set of verified signed program tombstones keyed by
/// `(content_hash, issuer)`.
///
/// Joining two valid non-equivocating sets is commutative, associative, and
/// idempotent (max `seq` wins per `(content_hash, issuer)`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TombstoneSet {
    entries: BTreeMap<(String, String), SignedProgramTombstone>,
}

impl TombstoneSet {
    /// Verify and apply one signed tombstone.
    ///
    /// Returns `Ok(true)` if the tombstone was newly inserted or superseded an
    /// older `seq`, `Ok(false)` on idempotent duplicate or stale lower `seq`,
    /// and `Err(TombstoneError::Equivocation)` if a different tombstone shares
    /// the same `(content_hash, issuer, seq)`.
    pub fn apply(
        &mut self,
        signed: SignedProgramTombstone,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<bool, TombstoneError> {
        let parsed = signed.verify_authorized(trusted_operators)?;
        let key = (parsed.record.content_hash.clone(), parsed.issuer.clone());
        if let Some(existing) = self.entries.get(&key) {
            let existing_parsed = existing.verify_authorized(trusted_operators)?;
            if parsed.seq < existing_parsed.seq {
                return Ok(false);
            }
            if parsed.seq == existing_parsed.seq {
                if *existing == signed {
                    return Ok(false);
                }
                return Err(TombstoneError::Equivocation {
                    content_hash: parsed.record.content_hash,
                    issuer: parsed.issuer,
                    seq: parsed.seq,
                });
            }
        }
        self.entries.insert(key, signed);
        Ok(true)
    }

    /// Merge all tombstones from `other` into `self`, verifying each against
    /// `trusted_operators`. Returns the number of entries inserted or updated.
    pub fn merge(
        &mut self,
        other: &Self,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<usize, TombstoneError> {
        let mut changed = 0_usize;
        for signed in other.entries.values() {
            if self.apply(signed.clone(), trusted_operators)? {
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Whether any authoritative tombstone covers `content_hash`.
    #[must_use]
    pub fn is_tombstoned(&self, content_hash: &str) -> bool {
        self.tombstone_for(content_hash).is_some()
    }

    /// The deterministic tombstone covering `content_hash`, if any.
    #[must_use]
    pub fn tombstone_for(&self, content_hash: &str) -> Option<&SignedProgramTombstone> {
        self.entries
            .iter()
            .find(|((hash, _), _)| hash == content_hash)
            .map(|(_, signed)| signed)
    }

    /// Refuse installing or accepting a bundle whose `content_hash` is tombstoned.
    pub fn check_install_allowed(&self, bundle: &ProgramBundle) -> Result<(), TombstoneError> {
        let hash = &bundle.manifest().content_hash;
        if self.is_tombstoned(hash) {
            return Err(TombstoneError::Tombstoned(hash.clone()));
        }
        Ok(())
    }

    /// All tombstones in deterministic `(content_hash, issuer)` order.
    pub fn iter(&self) -> impl Iterator<Item = &SignedProgramTombstone> {
        self.entries.values()
    }

    /// Snapshot all tombstones as a `Vec`.
    #[must_use]
    pub fn entries_vec(&self) -> Vec<SignedProgramTombstone> {
        self.entries.values().cloned().collect()
    }

    /// Number of distinct `(content_hash, issuer)` tombstones stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether no tombstones are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Load and fail-closed re-verify `operator/tombstones.jsonl`.
    pub fn load(
        operator_dir: &Path,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<Self, TombstoneError> {
        let path = operator_dir.join(TOMBSTONES_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(TombstoneError::Storage(format!("{}: {e}", path.display())));
            }
        };
        let mut set = Self::default();
        for (idx, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let signed: SignedProgramTombstone =
                id_core::json_unique::from_slice_without_duplicate_keys(line.as_bytes()).map_err(
                    |e| TombstoneError::Invalid(format!("{}:{}: {e}", path.display(), idx + 1)),
                )?;
            set.apply(signed, trusted_operators)?;
        }
        Ok(set)
    }

    /// Atomically persist the compacted tombstone set to `operator/tombstones.jsonl`
    /// with file `sync_all`, rename, and parent directory `sync_all`.
    pub fn save(&self, operator_dir: &Path) -> Result<(), TombstoneError> {
        let path = operator_dir.join(TOMBSTONES_FILE);
        std::fs::create_dir_all(operator_dir)
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", operator_dir.display())))?;
        let mut buf = Vec::new();
        for signed in self.entries.values() {
            let line = serde_json::to_vec(signed)
                .map_err(|e| TombstoneError::Storage(e.to_string()))?;
            buf.extend_from_slice(&line);
            buf.push(b'\n');
        }
        let mut staged = tempfile::NamedTempFile::new_in(operator_dir)
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", operator_dir.display())))?;
        std::io::Write::write_all(&mut staged, &buf)
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?;
        staged
            .as_file()
            .sync_all()
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?;
        staged
            .persist(&path)
            .map_err(|e| TombstoneError::Storage(format!("{}: {}", path.display(), e.error)))?;
        std::fs::File::open(operator_dir)
            .and_then(|dir| dir.sync_all())
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", operator_dir.display())))?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn identity(hash_byte: char) -> ProgramIdentity {
        ProgramIdentity {
            author: crate::world_session::encode_hex(
                ed25519_dalek::SigningKey::from_bytes(&[1; 32])
                    .verifying_key()
                    .as_bytes(),
            ),
            name: "chess".to_owned(),
            version: 1,
            content_hash: hash_byte.to_string().repeat(64),
        }
    }

    #[test]
    fn removal_and_reinstatement_are_public_and_reverse_each_other() {
        let root = tempfile::tempdir().unwrap();
        let dir = Some(root.path());
        let mut admission = Admission::default();
        let record = identity('a');
        let hash = record.content_hash.clone();
        assert!(admission.lists(&hash));

        let removed = admission
            .remove(record.clone(), ReasonClass::Malware, 10, None, dir)
            .unwrap();
        assert_eq!(
            (removed.sequence, removed.action),
            (1, AdmissionAction::Removed)
        );
        assert!(!admission.lists(&hash));
        assert_eq!(
            admission.remove(record, ReasonClass::Spam, 11, None, dir),
            Err(AdmissionError::NotListed(hash.clone()))
        );

        let back = admission
            .reinstate(&hash, 20, Some("appeal upheld".to_owned()), dir)
            .unwrap();
        assert_eq!(back.reverses, Some(1));
        assert_eq!(back.reason, ReasonClass::Malware);
        assert!(admission.lists(&hash));
        assert_eq!(
            admission.reinstate(&hash, 21, None, dir),
            Err(AdmissionError::NotHidden(hash.clone()))
        );

        let reloaded = Admission::load(root.path()).unwrap();
        assert_eq!(reloaded.list(), admission.list());
        assert!(reloaded.lists(&hash));
    }

    #[test]
    fn reviewed_posture_lists_only_approved_records_and_switches_at_once() {
        let root = tempfile::tempdir().unwrap();
        let dir = Some(root.path());
        let mut admission = Admission::with_config(AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            response_hours: BTreeMap::from([(ReasonClass::Malware, 4)]),
            trusted_tombstone_keys: BTreeSet::new(),
        });
        let (a, b) = (identity('a'), identity('b'));
        assert!(admission.is_pending(&a.content_hash));
        assert!(!admission.lists(&a.content_hash));

        admission.approve(&a.content_hash, dir).unwrap();
        assert!(admission.lists(&a.content_hash));
        assert_eq!(
            admission.approve(&a.content_hash, dir),
            Err(AdmissionError::NotPending(a.content_hash.clone()))
        );
        let refused = admission
            .refuse(b.clone(), ReasonClass::Spam, 5, None, dir)
            .unwrap();
        assert_eq!(refused.action, AdmissionAction::Refused);
        assert!(!admission.is_pending(&b.content_hash));

        let open = AdmissionConfig {
            posture: AdmissionPosture::Open,
            ..admission.config().clone()
        };
        admission.set_config(open, dir).unwrap();
        assert!(admission.lists(&identity('c').content_hash));
        assert!(!admission.lists(&b.content_hash), "a refusal still holds");

        let reloaded = Admission::load(root.path()).unwrap();
        assert_eq!(reloaded.config().posture, AdmissionPosture::Open);
        assert_eq!(reloaded.config().response_hours[&ReasonClass::Malware], 4);
        assert!(reloaded.lists(&a.content_hash));
        assert!(!reloaded.lists(&b.content_hash));
    }

    #[test]
    fn a_tampered_list_is_refused_on_load() {
        let mut admission = Admission::default();
        admission
            .remove(identity('a'), ReasonClass::Policy, 1, None, None)
            .unwrap();
        let mut entries = admission.list().entries().to_vec();

        let mut gap = entries.clone();
        gap[0].sequence = 2;
        assert!(TransparencyList::from_entries(gap).is_err());

        entries.push(TransparencyEntry {
            sequence: 2,
            at: 2,
            action: AdmissionAction::Reinstated,
            record: identity('a'),
            reason: ReasonClass::Spam,
            reverses: Some(1),
            note: None,
        });
        assert!(
            TransparencyList::from_entries(entries.clone()).is_err(),
            "a reinstatement keeps the reversed class"
        );
        entries[1].reason = ReasonClass::Policy;
        assert!(TransparencyList::from_entries(entries).is_ok());
    }

    #[test]
    fn notes_are_bounded_and_classes_parse() {
        let mut admission = Admission::default();
        assert_eq!(
            admission.remove(
                identity('a'),
                ReasonClass::Spam,
                1,
                Some("x".repeat(MAX_NOTE_BYTES + 1)),
                None
            ),
            Err(AdmissionError::Note)
        );
        assert!(admission.list().is_empty());
        assert_eq!("illegal-content".parse(), Ok(ReasonClass::IllegalContent));
        assert!("other".parse::<ReasonClass>().is_err());
        assert_eq!("reviewed".parse(), Ok(AdmissionPosture::Reviewed));
        let json = serde_json::to_string(&AdmissionConfig {
            posture: AdmissionPosture::Reviewed,
            response_hours: BTreeMap::from([(ReasonClass::IllegalContent, 24)]),
            trusted_tombstone_keys: BTreeSet::new(),
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"posture":"reviewed","response_hours":{"illegal_content":24}}"#
        );
    }

    #[test]
    fn pages_follow_the_sequence() {
        let mut admission = Admission::default();
        for (i, byte) in ['a', 'b', 'c'].into_iter().enumerate() {
            admission
                .remove(identity(byte), ReasonClass::Spam, i as u64, None, None)
                .unwrap();
        }
        let page = admission.list().page(1, 1);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].sequence, 2);
        assert_eq!(admission.list().page(3, 10), []);
        assert_eq!(admission.list().page(u64::MAX, 10), []);
    }

    // Oracle (#16251): the parent-directory sync is what makes a rename
    // durable, so it must run after the rename has landed, and its
    // failure must surface as an error instead of a durable ack.
    #[test]
    fn write_json_syncs_the_parent_directory_after_the_rename() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("approved.json");
        let value = BTreeMap::from([("hash".to_owned(), 1_u32)]);
        write_json_with_parent_sync(&path, &value, |dir| {
            assert_eq!(dir, root.path());
            assert!(path.exists(), "sync ran before the rename landed");
            Ok(())
        })
        .unwrap();
        assert!(path.exists());

        let error = write_json_with_parent_sync(&path, &value, |_| {
            Err(std::io::Error::other("injected directory sync failure"))
        })
        .unwrap_err();
        assert!(
            matches!(&error, AdmissionError::Storage(message) if message.contains("not durable")),
            "sync failure must propagate as a storage error, got {error:?}"
        );
    }

    // Oracle (#16251): creating the transparency log is a new directory
    // entry and needs the same post-create parent sync; appending to an
    // existing log does not (the file-data sync already covers it).
    #[test]
    fn append_line_syncs_the_parent_only_when_it_creates_the_log() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("transparency.jsonl");
        let mut admission = Admission::default();
        let entry = admission
            .remove(identity('a'), ReasonClass::Spam, 1, None, None)
            .unwrap();

        let syncs = std::cell::Cell::new(0_u32);
        append_line_with_parent_sync(&path, &entry, |_| {
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(syncs.get(), 1, "creation must sync the parent directory");

        append_line_with_parent_sync(&path, &entry, |_| {
            syncs.set(syncs.get() + 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(syncs.get(), 1, "append to an existing log must not re-sync");

        let fresh = root.path().join("other.jsonl");
        let error = append_line_with_parent_sync(&fresh, &entry, |_| {
            Err(std::io::Error::other("injected directory sync failure"))
        })
        .unwrap_err();
        assert!(
            matches!(&error, AdmissionError::Storage(message) if message.contains("not durable")),
            "creation sync failure must propagate, got {error:?}"
        );
    }
}
