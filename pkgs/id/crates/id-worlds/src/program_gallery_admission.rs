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

/// Maximum distinct `(content_hash, issuer)` entries held in one [`TombstoneSet`].
pub const MAX_TOMBSTONES: usize = 4_096;

/// Maximum distinct [`TombstoneRole::Author`] entries held in one [`TombstoneSet`].
///
/// Reserves `MAX_TOMBSTONES - MAX_AUTHOR_TOMBSTONES` (512) slots exclusively
/// for trusted [`TombstoneRole::Operator`] tombstones so unheld or prolific
/// author tombstones cannot exhaust operator malware takedown headroom.
pub const MAX_AUTHOR_TOMBSTONES: usize = 3_584;

/// Maximum signed tombstones returned in one page (Iroh or HTTP).
pub const MAX_TOMBSTONES_PAGE: usize = 128;

/// Maximum UTF-8 byte length of [`SignedProgramTombstone::tombstone`] before JSON parsing.
pub const MAX_TOMBSTONE_BYTES: usize = 4_096;

/// Maximum byte length of a serialized [`SignedProgramTombstone`] JSON wrapper file.
pub const MAX_SIGNED_TOMBSTONE_FILE_BYTES: usize = 8 * 1024;

/// Maximum byte size accepted when loading `operator/tombstones.jsonl` from disk.
pub(crate) const MAX_TOMBSTONES_FILE_BYTES: u64 = 64 * 1024 * 1024;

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

impl AdmissionConfig {
    /// Validate configuration fields, ensuring every entry in
    /// [`Self::trusted_tombstone_keys`] is a canonical, non-weak 64-char
    /// lowercase hex Ed25519 verifying key.
    ///
    /// # Errors
    ///
    /// Returns [`AdmissionError::Data`] if any trusted tombstone key is malformed,
    /// weak/small-order, non-canonically encoded, or not a valid Ed25519 verifying key.
    pub fn validate(&self) -> Result<(), AdmissionError> {
        validate_trusted_tombstone_keys(&self.trusted_tombstone_keys)
    }
}

/// Check canonical Curve25519 compressed y-coordinate encoding (`y < 2^255 - 19`).
fn is_canonical_ed25519_encoding(bytes: &[u8; 32]) -> bool {
    let high = bytes[31] & 0x7f;
    let is_ge_p = high == 0x7f && bytes[1..31].iter().all(|&b| b == 0xff) && bytes[0] >= 0xed;
    !is_ge_p
}

/// Validate that every entry in `keys` is a canonical, non-weak 64-char
/// lowercase hex Ed25519 verifying key.
///
/// # Errors
///
/// Returns [`AdmissionError::Data`] if any key is malformed, weak/small-order,
/// or non-canonically encoded.
pub fn validate_trusted_tombstone_keys(keys: &BTreeSet<String>) -> Result<(), AdmissionError> {
    for key in keys {
        if !is_lower_hex_of_len(key, 32) {
            return Err(AdmissionError::Data(format!(
                "trusted_tombstone_keys entry {key:?} must be 64 lower-case hex characters"
            )));
        }
        let bytes: [u8; 32] = decode_hex(key)
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| {
                AdmissionError::Data(format!(
                    "trusted_tombstone_keys entry {key:?} is not valid hex"
                ))
            })?;
        let verifying_key = VerifyingKey::from_bytes(&bytes).map_err(|_| {
            AdmissionError::Data(format!(
                "trusted_tombstone_keys entry {key:?} is not a valid Ed25519 verifying key"
            ))
        })?;
        if verifying_key.is_weak()
            || verifying_key.to_bytes() != bytes
            || !is_canonical_ed25519_encoding(&bytes)
        {
            return Err(AdmissionError::Data(format!(
                "trusted_tombstone_keys entry {key:?} is a weak or non-canonical Ed25519 verifying key"
            )));
        }
    }
    Ok(())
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
        self.entries.get(start..end).unwrap_or_default()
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
        if let Some(note) = &entry.note {
            if note.len() > MAX_NOTE_BYTES {
                return Err(data("note is too long"));
            }
            if note.chars().any(is_forbidden_note_char) {
                return Err(data(
                    "note must not contain control or formatting characters",
                ));
            }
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
            let parsed: AdmissionConfig =
                id_core::json_unique::from_slice_without_duplicate_keys(&bytes)
                    .map_err(|e| AdmissionError::Data(format!("{}: {e}", config.display())))?;
            parsed.validate()?;
            admission.config = parsed;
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
        config.validate()?;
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
    /// An author-role tombstone's `record` does not match the held bundle's identity.
    #[error("author tombstone identity mismatch for {content_hash}")]
    IdentityMismatch {
        /// The content hash of the conflicting bundle.
        content_hash: String,
    },
    /// The tombstone set reached [`MAX_TOMBSTONES`] (or [`MAX_AUTHOR_TOMBSTONES`]
    /// for new distinct author tombstones, preserving operator headroom).
    #[error(
        "tombstone set capacity reached (max {MAX_TOMBSTONES}, author max {MAX_AUTHOR_TOMBSTONES})"
    )]
    Capacity,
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
            Self::IdentityMismatch { .. } => "tombstone_identity_mismatch",
            Self::Capacity => "tombstone_capacity",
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
    bytes
        .checked_mul(2)
        .is_some_and(|expected| text.len() == expected)
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_forbidden_note_char(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{061C}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'
                | '\u{2066}'..='\u{2069}'
                | '\u{FEFF}'
        )
}

fn check_tombstone_fields(tombstone: &ProgramTombstone) -> Result<(), TombstoneError> {
    if tombstone.seq < 1 {
        return Err(TombstoneError::Invalid("seq must be >= 1".to_owned()));
    }
    if let Some(note) = &tombstone.note {
        if note.len() > MAX_NOTE_BYTES {
            return Err(TombstoneError::Note);
        }
        if note.chars().any(is_forbidden_note_char) {
            return Err(TombstoneError::Invalid(
                "tombstone note must not contain control or formatting characters".to_owned(),
            ));
        }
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
        let json =
            serde_json::to_string(tombstone).map_err(|e| TombstoneError::Invalid(e.to_string()))?;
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
        if self.tombstone.len() > MAX_TOMBSTONE_BYTES {
            return Err(TombstoneError::Invalid(format!(
                "tombstone payload exceeds {MAX_TOMBSTONE_BYTES} bytes"
            )));
        }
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
        if verifying_key.is_weak()
            || verifying_key.to_bytes() != issuer_bytes
            || !is_canonical_ed25519_encoding(&issuer_bytes)
        {
            return Err(TombstoneError::Signature);
        }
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

#[derive(Clone, Debug, PartialEq, Eq)]
struct StoredTombstone {
    signed: SignedProgramTombstone,
    role: TombstoneRole,
    record: ProgramIdentity,
    seq: u64,
}

/// Undo record capturing the single `(content_hash, issuer)` slot mutated by
/// [`TombstoneSet::apply_parsed_staged`], enabling O(log T) rollback on I/O
/// failure without cloning the entire set.
pub(crate) struct TombstoneUndo {
    hash: String,
    issuer: String,
    prev_entry: Option<StoredTombstone>,
    prev_author_count: usize,
    inserted_by_hash_hash: bool,
    inserted_by_hash_issuer: bool,
}

/// Physical file statistics for `operator/tombstones.jsonl` returned alongside
/// [`TombstoneSet::load_with_stats`] so [`crate::program_gallery::Gallery`] can
/// compact before exceeding line or byte limits (`PROBE_2d`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TombstoneLogStats {
    pub(crate) non_empty_lines: usize,
    pub(crate) file_bytes: u64,
}

/// Convergent, bounded, monotonic set of verified signed program tombstones
/// keyed by `(content_hash, issuer)` with an `O(log T)` secondary index by
/// `content_hash`.
///
/// Joining two valid non-equivocating sets is commutative, associative, and
/// idempotent (max `seq` wins per `(content_hash, issuer)`).
///
/// Authorization semantics on lookup:
/// - [`TombstoneRole::Operator`] tombstones (only accepted from
///   `trusted_tombstone_keys`) apply to any bundle sharing `content_hash`.
/// - [`TombstoneRole::Author`] tombstones apply only to a bundle whose full
///   [`ProgramIdentity`] (`author`, `name`, `version`, `content_hash`) matches
///   `tombstone.record`, preventing cross-author hijack over shared payload
///   hashes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TombstoneSet {
    entries: BTreeMap<(String, String), StoredTombstone>,
    by_hash: BTreeMap<String, BTreeSet<String>>,
    author_count: usize,
}

impl TombstoneSet {
    /// Verify and apply one signed tombstone under [`MAX_TOMBSTONES`] and
    /// [`MAX_AUTHOR_TOMBSTONES`] (reserving 512 slots for trusted operators).
    ///
    /// Returns `Ok(true)` if the tombstone was newly inserted or superseded an
    /// older `seq`, `Ok(false)` on idempotent duplicate or stale lower `seq`,
    /// `Err(TombstoneError::Equivocation)` if a different tombstone shares the
    /// same `(content_hash, issuer, seq)`, or `Err(TombstoneError::Capacity)`
    /// when inserting a new distinct key past the total or author quota.
    /// Higher-`seq` updates for existing keys remain allowed at capacity.
    ///
    /// # Errors
    ///
    /// Fails if verification, operator authorization, equivocation checks, or
    /// capacity checks fail.
    pub fn apply(
        &mut self,
        signed: SignedProgramTombstone,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<bool, TombstoneError> {
        self.apply_with_caps(
            signed,
            trusted_operators,
            MAX_TOMBSTONES,
            MAX_AUTHOR_TOMBSTONES,
        )
    }

    pub(crate) fn apply_parsed_staged(
        &mut self,
        signed: SignedProgramTombstone,
        parsed: ProgramTombstone,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<Option<TombstoneUndo>, TombstoneError> {
        self.apply_parsed_staged_with_caps(
            signed,
            parsed,
            trusted_operators,
            MAX_TOMBSTONES,
            MAX_AUTHOR_TOMBSTONES,
        )
    }

    pub(crate) fn rollback(&mut self, undo: TombstoneUndo) {
        let key = (undo.hash.clone(), undo.issuer.clone());
        match undo.prev_entry {
            Some(prev) => {
                self.entries.insert(key, prev);
            }
            None => {
                self.entries.remove(&key);
            }
        }
        self.author_count = undo.prev_author_count;
        if undo.inserted_by_hash_issuer
            && let Some(issuers) = self.by_hash.get_mut(&undo.hash)
        {
            issuers.remove(&undo.issuer);
            if undo.inserted_by_hash_hash && issuers.is_empty() {
                self.by_hash.remove(&undo.hash);
            }
        }
    }

    pub(crate) fn first_untrusted_active_operator_key(
        &self,
        trusted_operators: &BTreeSet<String>,
    ) -> Option<&str> {
        self.entries
            .iter()
            .find(|((_, issuer), stored)| {
                stored.role == TombstoneRole::Operator && !trusted_operators.contains(issuer)
            })
            .map(|((_, issuer), _)| issuer.as_str())
    }

    fn apply_with_caps(
        &mut self,
        signed: SignedProgramTombstone,
        trusted_operators: &BTreeSet<String>,
        max_entries: usize,
        max_author_entries: usize,
    ) -> Result<bool, TombstoneError> {
        let parsed = signed.verify_authorized(trusted_operators)?;
        self.apply_parsed_staged_with_caps(
            signed,
            parsed,
            trusted_operators,
            max_entries,
            max_author_entries,
        )
        .map(|undo| undo.is_some())
    }

    pub(crate) fn apply_parsed_staged_with_caps(
        &mut self,
        signed: SignedProgramTombstone,
        parsed: ProgramTombstone,
        trusted_operators: &BTreeSet<String>,
        max_entries: usize,
        max_author_entries: usize,
    ) -> Result<Option<TombstoneUndo>, TombstoneError> {
        let hash = parsed.record.content_hash.clone();
        let issuer = parsed.issuer.clone();
        let key = (hash.clone(), issuer.clone());
        let prev_role = if let Some(existing) = self.entries.get(&key) {
            let existing_parsed = existing.signed.verify_authorized(trusted_operators)?;
            if parsed.seq < existing_parsed.seq {
                return Ok(None);
            }
            if parsed.seq == existing_parsed.seq {
                if existing.signed == signed {
                    return Ok(None);
                }
                return Err(TombstoneError::Equivocation {
                    content_hash: hash,
                    issuer,
                    seq: parsed.seq,
                });
            }
            // Dual-role Operator -> Author downgrade consumes an author slot;
            // enforce the author quota so author_count never exceeds max_author_entries
            // (PROBE_3c).
            if existing.role == TombstoneRole::Operator
                && parsed.role == TombstoneRole::Author
                && self.author_count >= max_author_entries
            {
                return Err(TombstoneError::Capacity);
            }
            Some(existing.role)
        } else {
            if self.entries.len() >= max_entries {
                return Err(TombstoneError::Capacity);
            }
            if parsed.role == TombstoneRole::Author && self.author_count >= max_author_entries {
                return Err(TombstoneError::Capacity);
            }
            None
        };
        let role = parsed.role;
        let stored = StoredTombstone {
            signed,
            role,
            record: parsed.record,
            seq: parsed.seq,
        };
        let prev_author_count = self.author_count;
        let prev_entry = self.entries.insert(key, stored);
        match (prev_role, role) {
            (None, TombstoneRole::Author)
            | (Some(TombstoneRole::Operator), TombstoneRole::Author) => {
                self.author_count = self.author_count.saturating_add(1);
            }
            (Some(TombstoneRole::Author), TombstoneRole::Operator) => {
                self.author_count = self.author_count.saturating_sub(1);
            }
            _ => {}
        }
        let inserted_by_hash_hash = !self.by_hash.contains_key(&hash);
        let inserted_by_hash_issuer = self
            .by_hash
            .entry(hash.clone())
            .or_default()
            .insert(issuer.clone());
        Ok(Some(TombstoneUndo {
            hash,
            issuer,
            prev_entry,
            prev_author_count,
            inserted_by_hash_hash,
            inserted_by_hash_issuer,
        }))
    }

    /// Atomically merge all tombstones from `other` into `self`, verifying each
    /// against `trusted_operators`. Returns the number of entries inserted or
    /// updated. If any entry fails, `self` is left completely unchanged.
    ///
    /// # Errors
    ///
    /// Fails if any entry in `other` fails verification, authorization,
    /// equivocation checks, or [`MAX_TOMBSTONES`] capacity checks.
    pub fn merge(
        &mut self,
        other: &Self,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<usize, TombstoneError> {
        let mut next = self.clone();
        let mut changed = 0_usize;
        for stored in other.entries.values() {
            if next.apply(stored.signed.clone(), trusted_operators)? {
                changed = changed.saturating_add(1);
            }
        }
        if changed > 0 {
            *self = next;
        }
        Ok(changed)
    }

    /// Whether a trusted [`TombstoneRole::Operator`] tombstone or an exact
    /// [`ProgramIdentity`]-matching [`TombstoneRole::Author`] tombstone covers
    /// `id`.
    #[must_use]
    pub fn is_identity_tombstoned(&self, id: &ProgramIdentity) -> bool {
        self.tombstone_for_identity(id).is_some()
    }

    /// The deterministic tombstone covering `id`, if any.
    ///
    /// Prefers a trusted [`TombstoneRole::Operator`] tombstone matching
    /// `id.content_hash`, otherwise returns an [`TombstoneRole::Author`]
    /// tombstone only if its full [`ProgramIdentity`] equals `id`.
    #[must_use]
    pub fn tombstone_for_identity(&self, id: &ProgramIdentity) -> Option<&SignedProgramTombstone> {
        let issuers = self.by_hash.get(&id.content_hash)?;
        let mut author_match = None;
        for issuer in issuers {
            if let Some(stored) = self.entries.get(&(id.content_hash.clone(), issuer.clone())) {
                if stored.role == TombstoneRole::Operator {
                    return Some(&stored.signed);
                }
                if author_match.is_none() && stored.record == *id {
                    author_match = Some(&stored.signed);
                }
            }
        }
        author_match
    }

    /// The deterministic trusted [`TombstoneRole::Operator`] tombstone covering
    /// `content_hash`, if any. Never returns an [`TombstoneRole::Author`]
    /// tombstone because author tombstones require a full [`ProgramIdentity`].
    #[must_use]
    pub fn operator_tombstone_for(&self, content_hash: &str) -> Option<&SignedProgramTombstone> {
        let issuers = self.by_hash.get(content_hash)?;
        for issuer in issuers {
            if let Some(stored) = self.entries.get(&(content_hash.to_owned(), issuer.clone()))
                && stored.role == TombstoneRole::Operator
            {
                return Some(&stored.signed);
            }
        }
        None
    }

    /// Refuse installing or accepting a bundle covered by a trusted operator
    /// tombstone for its `content_hash` or an author tombstone matching its
    /// full [`ProgramIdentity`].
    ///
    /// # Errors
    ///
    /// Returns [`TombstoneError::Tombstoned`] if the bundle is covered by an
    /// active tombstone.
    pub fn check_install_allowed(&self, bundle: &ProgramBundle) -> Result<(), TombstoneError> {
        let identity = bundle.identity();
        if self.is_identity_tombstoned(&identity) {
            return Err(TombstoneError::Tombstoned(identity.content_hash));
        }
        Ok(())
    }

    /// All tombstones in deterministic `(content_hash, issuer)` order.
    pub fn iter(&self) -> impl Iterator<Item = &SignedProgramTombstone> {
        self.entries.values().map(|stored| &stored.signed)
    }

    /// Snapshot all tombstones as a `Vec` in deterministic `(content_hash, issuer)` order.
    #[must_use]
    pub fn entries_vec(&self) -> Vec<SignedProgramTombstone> {
        self.iter().cloned().collect()
    }

    /// Snapshot a bounded slice of tombstones starting at `offset` with at most
    /// `limit` items, in deterministic `(content_hash, issuer)` order.
    #[must_use]
    pub fn page(&self, offset: usize, limit: usize) -> Vec<SignedProgramTombstone> {
        self.iter().skip(offset).take(limit).cloned().collect()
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
    ///
    /// Entries are applied strictly in file order: a lower-`seq` line appearing
    /// *after* a higher-`seq` line for the same `(content_hash, issuer)` is
    /// ignored as stale (even if it would have equivocated with an earlier
    /// same-`seq` entry that was superseded before replay, `PROBE_2c`). A
    /// conflicting same-`seq` line appearing before a higher-`seq` line is
    /// rejected as [`TombstoneError::Equivocation`].
    ///
    /// # Errors
    ///
    /// Returns [`TombstoneError`] if the file exceeds bounds, cannot be read,
    /// contains invalid/duplicate-key JSON, or fails verification/authorization/
    /// equivocation/capacity checks.
    pub fn load(
        operator_dir: &Path,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<Self, TombstoneError> {
        Self::load_with_stats(operator_dir, trusted_operators).map(|(set, _)| set)
    }

    /// Internal loader returning `(set, TombstoneLogStats)` so [`crate::program_gallery::Gallery`]
    /// knows when to compact `operator/tombstones.jsonl` by either line count
    /// or physical byte size (`PROBE_2d`).
    pub(crate) fn load_with_stats(
        operator_dir: &Path,
        trusted_operators: &BTreeSet<String>,
    ) -> Result<(Self, TombstoneLogStats), TombstoneError> {
        let path = operator_dir.join(TOMBSTONES_FILE);
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok((Self::default(), TombstoneLogStats::default()));
            }
            Err(e) => {
                return Err(TombstoneError::Storage(format!("{}: {e}", path.display())));
            }
        };
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(
            &mut std::io::Read::take(file, MAX_TOMBSTONES_FILE_BYTES.saturating_add(1)),
            &mut bytes,
        )
        .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?;
        let file_bytes = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if file_bytes > MAX_TOMBSTONES_FILE_BYTES {
            return Err(TombstoneError::Storage(format!(
                "{} exceeds {MAX_TOMBSTONES_FILE_BYTES} bytes",
                path.display()
            )));
        }
        let text = String::from_utf8(bytes)
            .map_err(|e| TombstoneError::Invalid(format!("{}: {e}", path.display())))?;
        let mut set = Self::default();
        let mut non_empty_lines = 0_usize;
        for (idx, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            non_empty_lines = non_empty_lines.saturating_add(1);
            let signed: SignedProgramTombstone =
                id_core::json_unique::from_slice_without_duplicate_keys(line.as_bytes()).map_err(
                    |e| {
                        TombstoneError::Invalid(format!(
                            "{}:{}: {e}",
                            path.display(),
                            idx.saturating_add(1)
                        ))
                    },
                )?;
            set.apply(signed, trusted_operators)?;
        }
        Ok((
            set,
            TombstoneLogStats {
                non_empty_lines,
                file_bytes,
            },
        ))
    }

    /// Append a single verified tombstone line durably to `operator/tombstones.jsonl`
    /// (`sync_all` on file, plus parent directory `sync_all` on creation) only if
    /// the resulting physical file length stays within `max_file_bytes`.
    ///
    /// Returns `Ok(Some(new_file_bytes))` when appended, or `Ok(None)` without
    /// writing if appending would exceed `max_file_bytes` (signaling the caller
    /// to compact instead, `PROBE_2d`).
    ///
    /// # Errors
    ///
    /// Returns [`TombstoneError::Storage`] on I/O or serialization failure.
    pub(crate) fn append_one_within_limit(
        operator_dir: &Path,
        signed: &SignedProgramTombstone,
        max_file_bytes: u64,
    ) -> Result<Option<u64>, TombstoneError> {
        let path = operator_dir.join(TOMBSTONES_FILE);
        std::fs::create_dir_all(operator_dir)
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", operator_dir.display())))?;
        let line =
            serde_json::to_vec(signed).map_err(|e| TombstoneError::Storage(e.to_string()))?;
        let created = !path.exists();
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .append(true)
            .open(&path)
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?;
        let len = file
            .metadata()
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?
            .len();
        let needs_leading_newline = if len > 0 {
            let mut last = [0_u8; 1];
            std::io::Seek::seek(&mut file, std::io::SeekFrom::End(-1))
                .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?;
            std::io::Read::read_exact(&mut file, &mut last)
                .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?;
            last[0] != b'\n'
        } else {
            false
        };
        let mut out = Vec::with_capacity(line.len().saturating_add(2));
        if needs_leading_newline {
            out.push(b'\n');
        }
        out.extend_from_slice(&line);
        out.push(b'\n');
        let new_len = len.saturating_add(out.len() as u64);
        if new_len > max_file_bytes {
            return Ok(None);
        }
        std::io::Write::write_all(&mut file, &out)
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?;
        file.sync_all()
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", path.display())))?;
        if created {
            std::fs::File::open(operator_dir)
                .and_then(|dir| dir.sync_all())
                .map_err(|e| TombstoneError::Storage(format!("{}: {e}", operator_dir.display())))?;
        }
        Ok(Some(new_len))
    }

    #[cfg(test)]
    pub(crate) fn append_one(
        operator_dir: &Path,
        signed: &SignedProgramTombstone,
    ) -> Result<(), TombstoneError> {
        Self::append_one_within_limit(operator_dir, signed, MAX_TOMBSTONES_FILE_BYTES)?
            .ok_or_else(|| {
                TombstoneError::Storage(format!(
                    "{} would exceed {MAX_TOMBSTONES_FILE_BYTES} bytes",
                    operator_dir.join(TOMBSTONES_FILE).display()
                ))
            })?;
        Ok(())
    }

    /// Atomically persist the compacted tombstone set to `operator/tombstones.jsonl`
    /// with file `sync_all`, rename, and parent directory `sync_all`.
    ///
    /// # Errors
    ///
    /// Returns [`TombstoneError::Storage`] on I/O or serialization failure.
    pub fn save(&self, operator_dir: &Path) -> Result<(), TombstoneError> {
        self.save_with_bytes(operator_dir).map(|_| ())
    }

    pub(crate) fn save_with_bytes(&self, operator_dir: &Path) -> Result<u64, TombstoneError> {
        let path = operator_dir.join(TOMBSTONES_FILE);
        std::fs::create_dir_all(operator_dir)
            .map_err(|e| TombstoneError::Storage(format!("{}: {e}", operator_dir.display())))?;
        let mut buf = Vec::new();
        for stored in self.entries.values() {
            let line = serde_json::to_vec(&stored.signed)
                .map_err(|e| TombstoneError::Storage(e.to_string()))?;
            buf.extend_from_slice(&line);
            buf.push(b'\n');
        }
        let written = buf.len() as u64;
        if written > MAX_TOMBSTONES_FILE_BYTES {
            return Err(TombstoneError::Storage(format!(
                "{} would exceed {MAX_TOMBSTONES_FILE_BYTES} bytes",
                path.display()
            )));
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
        Ok(written)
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

    fn make_signed_tombstone(
        signer: &SigningKey,
        role: TombstoneRole,
        record: ProgramIdentity,
        seq: u64,
        note: Option<String>,
    ) -> SignedProgramTombstone {
        let issuer = encode_hex(signer.verifying_key().as_bytes());
        SignedProgramTombstone::sign(
            &ProgramTombstone {
                record,
                role,
                issuer,
                seq,
                issued_at: 1_800_000_000 + seq,
                reason: ReasonClass::Policy,
                note,
            },
            signer,
        )
        .unwrap()
    }

    #[test]
    fn trusted_tombstone_keys_rejects_malformed_weak_non_canonical_and_uppercase_hex() {
        // Oracle: only canonical, non-weak 64-char lowercase hex Ed25519 verifying keys pass.
        let op = SigningKey::from_bytes(&[9; 32]);
        let good = encode_hex(op.verifying_key().as_bytes());
        assert!(validate_trusted_tombstone_keys(&BTreeSet::from([good.clone()])).is_ok());

        let zero_key = "00".repeat(32);
        let mut id_point = [0_u8; 32];
        id_point[0] = 0x01;
        let id_point_hex = encode_hex(&id_point);
        let mut non_canon_y = [0xff_u8; 32];
        non_canon_y[0] = 0xed;
        let non_canon_hex = encode_hex(&non_canon_y);

        for bad in [
            String::new(),
            good.to_uppercase(),
            format!(" {good}"),
            "abcd".to_owned(),
            "zz".repeat(32),
            zero_key,
            id_point_hex,
            non_canon_hex,
        ] {
            let cfg = AdmissionConfig {
                trusted_tombstone_keys: BTreeSet::from([bad.clone()]),
                ..AdmissionConfig::default()
            };
            assert!(cfg.validate().is_err(), "expected {bad:?} to be rejected");
        }
        let mut admission = Admission::default();
        let bad_cfg = AdmissionConfig {
            trusted_tombstone_keys: BTreeSet::from([good.to_uppercase()]),
            ..AdmissionConfig::default()
        };
        assert!(admission.set_config(bad_cfg, None).is_err());

        // Persisted bad admission.json must fail closed on load.
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(ADMISSION_FILE),
            format!(
                r#"{{"posture":"open","trusted_tombstone_keys":["{}"]}}"#,
                good.to_uppercase()
            ),
        )
        .unwrap();
        assert!(Admission::load(root.path()).is_err());
    }

    #[test]
    fn tombstone_cap_reserves_operator_headroom_allows_seq_bump_and_merge_is_atomic() {
        // Oracle: author quota caps new distinct Author keys below total cap so
        // trusted Operator tombstones always retain headroom; seq bumps on
        // existing keys remain allowed at cap; merge() is atomic; constants match spec.
        assert_eq!(MAX_TOMBSTONES, 4_096);
        assert_eq!(MAX_AUTHOR_TOMBSTONES, 3_584);
        assert_eq!(MAX_TOMBSTONES_FILE_BYTES, 64 * 1024 * 1024);
        assert_eq!(MAX_TOMBSTONES_PAGE, 128);
        let author = SigningKey::from_bytes(&[1; 32]);
        let operator = SigningKey::from_bytes(&[9; 32]);
        let trusted = BTreeSet::from([encode_hex(operator.verifying_key().as_bytes())]);
        let mut set = TombstoneSet::default();

        let t1 = make_signed_tombstone(&author, TombstoneRole::Author, identity('a'), 1, None);
        let t1_v2 = make_signed_tombstone(
            &author,
            TombstoneRole::Author,
            identity('a'),
            2,
            Some("updated".into()),
        );
        let t2 = make_signed_tombstone(&author, TombstoneRole::Author, identity('b'), 1, None);
        let t3 = make_signed_tombstone(&author, TombstoneRole::Author, identity('c'), 1, None);
        let op1 = make_signed_tombstone(&operator, TombstoneRole::Operator, identity('d'), 1, None);
        let op2 = make_signed_tombstone(&operator, TombstoneRole::Operator, identity('e'), 1, None);
        let op3 = make_signed_tombstone(&operator, TombstoneRole::Operator, identity('f'), 1, None);

        assert!(set.apply_with_caps(t1, &trusted, 4, 2).unwrap());
        assert!(set.apply_with_caps(t2, &trusted, 4, 2).unwrap());
        assert_eq!(
            set.apply_with_caps(t3.clone(), &trusted, 4, 2),
            Err(TombstoneError::Capacity),
            "third distinct Author must hit author quota"
        );
        assert!(
            set.apply_with_caps(t1_v2, &trusted, 4, 2).unwrap(),
            "seq bump on existing Author key allowed at author quota"
        );
        assert!(
            set.apply_with_caps(op1, &trusted, 4, 2).unwrap(),
            "trusted Operator must retain headroom past author quota"
        );
        assert!(set.apply_with_caps(op2, &trusted, 4, 2).unwrap());
        assert_eq!(
            set.apply_with_caps(op3, &trusted, 4, 2),
            Err(TombstoneError::Capacity),
            "total cap stops further distinct Operator entries"
        );
        assert_eq!(set.len(), 4);
        assert_eq!(set.author_count, 2);
        assert_eq!(set.page(1, 1), vec![set.entries_vec()[1].clone()]);

        // Atomic merge: `other` has valid `c` (sorts after `a`, before `d`) and equivocating `a@seq=2`.
        let equiv_a = make_signed_tombstone(
            &author,
            TombstoneRole::Author,
            identity('a'),
            2,
            Some("conflicting".into()),
        );
        let mut other = TombstoneSet::default();
        other.apply(t3, &trusted).unwrap();
        other.apply(equiv_a, &trusted).unwrap();
        let before = set.clone();
        assert!(matches!(
            set.merge(&other, &trusted),
            Err(TombstoneError::Equivocation { .. })
        ));
        assert_eq!(set, before, "failed merge must not partially mutate self");
    }

    #[test]
    fn append_one_inserts_newline_when_existing_jsonl_lacks_trailing_newline() {
        // Oracle: externally written valid JSONL without trailing '\n' must not
        // produce concatenated '{...}{...}' when append_one adds the next entry.
        let root = tempfile::tempdir().unwrap();
        let author = SigningKey::from_bytes(&[1; 32]);
        let trusted = BTreeSet::new();
        let t1 = make_signed_tombstone(&author, TombstoneRole::Author, identity('a'), 1, None);
        let t2 = make_signed_tombstone(&author, TombstoneRole::Author, identity('b'), 1, None);
        let path = root.path().join(TOMBSTONES_FILE);
        std::fs::write(&path, serde_json::to_vec(&t1).unwrap()).unwrap();

        TombstoneSet::append_one(root.path(), &t2).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(
            !raw.contains("}{"),
            "records must be newline-separated: {raw}"
        );
        assert!(raw.ends_with('\n'));
        let loaded = TombstoneSet::load(root.path(), &trusted).unwrap();
        assert_eq!(loaded.len(), 2);
    }

    #[test]
    fn oversized_tombstone_and_note_control_and_format_chars_are_rejected() {
        // Oracle: verify() rejects payloads > MAX_TOMBSTONE_BYTES before parse
        // and check_tombstone_fields rejects control, bidi, separator, and zero-width chars in note.
        let author = SigningKey::from_bytes(&[1; 32]);
        let mut valid = make_signed_tombstone(
            &author,
            TombstoneRole::Author,
            identity('a'),
            1,
            Some("ok".into()),
        );
        assert!(valid.verify().is_ok());

        let padded = format!("{}{}", valid.tombstone, " ".repeat(MAX_TOMBSTONE_BYTES));
        valid.tombstone = padded;
        assert!(matches!(valid.verify(), Err(TombstoneError::Invalid(_))));

        for bad_note in [
            "line\nbreak",
            "cr\rhere",
            "nul\0byte",
            "\x1b[31mansi",
            "alm\u{061C}here",
            "zwsp\u{200B}here",
            "zwnj\u{200C}here",
            "zwj\u{200D}here",
            "lrm\u{200E}here",
            "rlm\u{200F}here",
            "wj\u{2060}here",
            "rlo\u{202E}here",
            "lre\u{202A}here",
            "lri\u{2066}here",
            "pdi\u{2069}here",
            "ls\u{2028}here",
            "ps\u{2029}here",
            "bom\u{FEFF}here",
        ] {
            let err = SignedProgramTombstone::sign(
                &ProgramTombstone {
                    record: identity('a'),
                    role: TombstoneRole::Author,
                    issuer: encode_hex(author.verifying_key().as_bytes()),
                    seq: 1,
                    issued_at: 1_800_000_001,
                    reason: ReasonClass::Policy,
                    note: Some(bad_note.to_owned()),
                },
                &author,
            )
            .unwrap_err();
            assert!(
                matches!(err, TombstoneError::Invalid(_)),
                "expected forbidden note {bad_note:?} rejected, got {err:?}"
            );

            // Oracle (#28216): TransparencyEntry::note enforces the same
            // control and bidi/format character ban as ProgramTombstone::note.
            let mut admission = Admission::default();
            let adm_err = admission
                .remove(
                    identity('a'),
                    ReasonClass::Policy,
                    1,
                    Some(bad_note.to_owned()),
                    None,
                )
                .unwrap_err();
            assert!(
                matches!(adm_err, AdmissionError::Data(ref msg) if msg.contains("control or formatting")),
                "expected TransparencyEntry forbidden note {bad_note:?} rejected, got {adm_err:?}"
            );
            assert!(admission.list().is_empty());
        }
    }

    #[test]
    fn signed_tombstone_verify_rejects_non_canonical_and_weak_keys() {
        // Oracle (#28216): SignedProgramTombstone::verify enforces the same
        // canonical/non-weak Ed25519 encoding invariant as validate_trusted_tombstone_keys.
        let mut non_canon_y = [0xff_u8; 32];
        non_canon_y[0] = 0xed;
        let non_canon_hex = encode_hex(&non_canon_y);
        let mut id_point = [0_u8; 32];
        id_point[0] = 0x01;
        let weak_hex = encode_hex(&id_point);
        for bad_issuer in [non_canon_hex, weak_hex] {
            let tombstone_json = serde_json::to_string(&ProgramTombstone {
                record: identity('a'),
                role: TombstoneRole::Operator,
                issuer: bad_issuer.clone(),
                seq: 1,
                issued_at: 1_800_000_001,
                reason: ReasonClass::Malware,
                note: None,
            })
            .unwrap();
            let signed = SignedProgramTombstone {
                tombstone: tombstone_json,
                signature: "00".repeat(64),
            };
            assert_eq!(
                signed.verify(),
                Err(TombstoneError::Signature),
                "expected bad issuer {bad_issuer} to fail verify()"
            );
        }
    }

    #[test]
    fn dual_role_operator_to_author_downgrade_respects_author_quota_probe_3c() {
        // Oracle (PROBE_3c, #28216): downgrading a dual-role key from
        // Some(Operator) to Author consumes an author slot and must return
        // TombstoneError::Capacity when author_count >= max_author_entries.
        let dual = SigningKey::from_bytes(&[1; 32]);
        let other_author = SigningKey::from_bytes(&[2; 32]);
        let trusted = BTreeSet::from([encode_hex(dual.verifying_key().as_bytes())]);
        let mut set = TombstoneSet::default();

        let op_dual = make_signed_tombstone(&dual, TombstoneRole::Operator, identity('a'), 1, None);
        let mut id_b = identity('b');
        id_b.author = encode_hex(other_author.verifying_key().as_bytes());
        let auth_b = make_signed_tombstone(&other_author, TombstoneRole::Author, id_b, 1, None);
        let downgrade = make_signed_tombstone(&dual, TombstoneRole::Author, identity('a'), 2, None);

        assert!(set.apply_with_caps(op_dual, &trusted, 4, 1).unwrap());
        assert!(set.apply_with_caps(auth_b, &trusted, 4, 1).unwrap());
        assert_eq!(set.author_count, 1);

        let before = set.clone();
        assert_eq!(
            set.apply_with_caps(downgrade, &trusted, 4, 1),
            Err(TombstoneError::Capacity)
        );
        assert_eq!(set, before, "failed downgrade must not mutate set");
    }

    #[test]
    fn tombstone_undo_rollback_restores_exact_prior_state() {
        // Oracle (#28216): staging a single entry and rolling back via
        // TombstoneUndo must leave the set bit-for-bit equal to a snapshot
        // taken before staging across insert, seq bump, downgrade, and upgrade.
        let dual = SigningKey::from_bytes(&[1; 32]);
        let trusted = BTreeSet::from([encode_hex(dual.verifying_key().as_bytes())]);
        let mut set = TombstoneSet::default();

        let seq1_auth = make_signed_tombstone(&dual, TombstoneRole::Author, identity('a'), 1, None);
        let seq2_op = make_signed_tombstone(&dual, TombstoneRole::Operator, identity('a'), 2, None);
        let seq3_auth = make_signed_tombstone(&dual, TombstoneRole::Author, identity('a'), 3, None);

        // New insert rollback.
        let snap0 = set.clone();
        let parsed1 = seq1_auth.verify_authorized(&trusted).unwrap();
        let undo1 = set
            .apply_parsed_staged(seq1_auth.clone(), parsed1.clone(), &trusted)
            .unwrap()
            .unwrap();
        set.rollback(undo1);
        assert_eq!(set, snap0);

        // Keep seq1_auth, then roll back upgrade to Operator.
        set.apply_parsed_staged(seq1_auth, parsed1, &trusted)
            .unwrap()
            .unwrap();
        let snap1 = set.clone();
        let parsed2 = seq2_op.verify_authorized(&trusted).unwrap();
        let undo2 = set
            .apply_parsed_staged(seq2_op.clone(), parsed2.clone(), &trusted)
            .unwrap()
            .unwrap();
        assert_eq!(set.author_count, 0);
        set.rollback(undo2);
        assert_eq!(set, snap1);

        // Keep seq2_op, then roll back downgrade to Author.
        set.apply_parsed_staged(seq2_op, parsed2, &trusted)
            .unwrap()
            .unwrap();
        let snap2 = set.clone();
        let parsed3 = seq3_auth.verify_authorized(&trusted).unwrap();
        let undo3 = set
            .apply_parsed_staged(seq3_auth, parsed3, &trusted)
            .unwrap()
            .unwrap();
        assert_eq!(set.author_count, 1);
        set.rollback(undo3);
        assert_eq!(set, snap2);
    }

    #[test]
    fn append_one_within_limit_refuses_write_past_cap_probe_2d() {
        // Oracle (PROBE_2d, #28216): externally whitespace-padded JSONL near
        // max_file_bytes must cause append_one_within_limit to return Ok(None)
        // without extending the file past the cap.
        let root = tempfile::tempdir().unwrap();
        let author = SigningKey::from_bytes(&[1; 32]);
        let t1 = make_signed_tombstone(&author, TombstoneRole::Author, identity('a'), 1, None);
        let t2 = make_signed_tombstone(&author, TombstoneRole::Author, identity('b'), 1, None);
        let path = root.path().join(TOMBSTONES_FILE);
        let mut initial = serde_json::to_vec(&t1).unwrap();
        initial.push(b'\n');
        initial.extend(std::iter::repeat_n(b'\n', 128));
        std::fs::write(&path, &initial).unwrap();

        let cap = initial.len() as u64 + 10;
        let result = TombstoneSet::append_one_within_limit(root.path(), &t2, cap).unwrap();
        assert_eq!(result, None);
        assert_eq!(
            std::fs::metadata(&path).unwrap().len(),
            initial.len() as u64
        );

        let (_, stats) = TombstoneSet::load_with_stats(root.path(), &BTreeSet::new()).unwrap();
        assert_eq!(stats.non_empty_lines, 1);
        assert_eq!(stats.file_bytes, initial.len() as u64);
    }

    #[test]
    fn load_ignores_stale_equivocation_behind_higher_seq_probe_2c() {
        // Oracle (PROBE_2c, #28216): file-order replay ignores a stale seq=1
        // line appearing after seq=2, while rejecting equivocating seq=1
        // lines appearing before seq=2.
        let root = tempfile::tempdir().unwrap();
        let author = SigningKey::from_bytes(&[1; 32]);
        let trusted = BTreeSet::new();
        let t1a = make_signed_tombstone(
            &author,
            TombstoneRole::Author,
            identity('a'),
            1,
            Some("a".into()),
        );
        let t1b = make_signed_tombstone(
            &author,
            TombstoneRole::Author,
            identity('a'),
            1,
            Some("b".into()),
        );
        let t2 = make_signed_tombstone(&author, TombstoneRole::Author, identity('a'), 2, None);

        let path = root.path().join(TOMBSTONES_FILE);
        let stale_after = format!(
            "{}\n{}\n",
            serde_json::to_string(&t2).unwrap(),
            serde_json::to_string(&t1b).unwrap()
        );
        std::fs::write(&path, stale_after).unwrap();
        let loaded = TombstoneSet::load(root.path(), &trusted).unwrap();
        assert_eq!(loaded.entries_vec(), vec![t2.clone()]);

        let equiv_before = format!(
            "{}\n{}\n{}\n",
            serde_json::to_string(&t1a).unwrap(),
            serde_json::to_string(&t1b).unwrap(),
            serde_json::to_string(&t2).unwrap()
        );
        std::fs::write(&path, equiv_before).unwrap();
        assert!(matches!(
            TombstoneSet::load(root.path(), &trusted),
            Err(TombstoneError::Equivocation { .. })
        ));
    }

    mod proptest_invariants {
        use ed25519_dalek::SigningKey;
        use proptest::prelude::*;

        use super::*;

        fn reason_strategy() -> impl Strategy<Value = ReasonClass> {
            prop_oneof![
                Just(ReasonClass::Malware),
                Just(ReasonClass::Spam),
                Just(ReasonClass::Policy),
                Just(ReasonClass::IllegalContent),
            ]
        }

        fn posture_strategy() -> impl Strategy<Value = AdmissionPosture> {
            prop_oneof![
                Just(AdmissionPosture::Open),
                Just(AdmissionPosture::Reviewed),
            ]
        }

        fn action_strategy() -> impl Strategy<Value = AdmissionAction> {
            prop_oneof![
                Just(AdmissionAction::Removed),
                Just(AdmissionAction::Refused),
                Just(AdmissionAction::Reinstated),
            ]
        }

        fn author_identity(seed: u8, hash_char: char) -> (SigningKey, ProgramIdentity) {
            let key = SigningKey::from_bytes(&[seed; 32]);
            let id = ProgramIdentity {
                author: crate::world_session::encode_hex(key.verifying_key().as_bytes()),
                name: format!("app-{seed}"),
                version: 1,
                content_hash: hash_char.to_string().repeat(64),
            };
            (key, id)
        }

        proptest! {
            #[test]
            fn prop_enums_and_config_serde_roundtrip(
                posture in posture_strategy(),
                reason in reason_strategy(),
                action in action_strategy(),
                hours in 1u32..=168,
            ) {
                let r_json = serde_json::to_string(&reason).unwrap();
                prop_assert_eq!(serde_json::from_str::<ReasonClass>(&r_json).unwrap(), reason);

                let a_json = serde_json::to_string(&action).unwrap();
                prop_assert_eq!(serde_json::from_str::<AdmissionAction>(&a_json).unwrap(), action);

                let config = AdmissionConfig {
                    posture,
                    response_hours: BTreeMap::from([(reason, hours)]),
                    trusted_tombstone_keys: BTreeSet::new(),
                };
                let c_json = serde_json::to_string(&config).unwrap();
                prop_assert_eq!(serde_json::from_str::<AdmissionConfig>(&c_json).unwrap(), config);
            }

            #[test]
            fn prop_transparency_list_page_never_panics_and_respects_bounds(
                count in 0usize..=10,
                after in prop_oneof![0u64..=15, Just(u64::MAX)],
                limit in prop_oneof![0usize..=20, Just(MAX_TRANSPARENCY_PAGE), Just(usize::MAX)],
            ) {
                let hex_chars = ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9'];
                let mut admission = Admission::default();
                for (i, ch) in hex_chars.into_iter().take(count).enumerate() {
                    admission
                        .remove(identity(ch), ReasonClass::Spam, i as u64, None, None)
                        .unwrap();
                }
                let page = admission.list().page(after, limit);
                prop_assert!(page.len() <= limit.min(MAX_TRANSPARENCY_PAGE));
                for entry in page {
                    prop_assert!(entry.sequence > after);
                }
            }

            #[test]
            fn prop_remove_reinstate_cycles_roundtrip_through_from_entries(
                reasons in prop::collection::vec(reason_strategy(), 1..=5),
                base_at in 1u64..1_000_000,
            ) {
                let mut admission = Admission::default();
                let rec = identity('a');
                let hash = rec.content_hash.clone();
                let mut ts = base_at;

                for reason in reasons {
                    prop_assert!(admission.lists(&hash));
                    admission.remove(rec.clone(), reason, ts, None, None).unwrap();
                    prop_assert!(!admission.lists(&hash));
                    ts = ts.saturating_add(1);
                    admission.reinstate(&hash, ts, None, None).unwrap();
                    prop_assert!(admission.lists(&hash));
                    ts = ts.saturating_add(1);
                }

                let rebuilt = TransparencyList::from_entries(
                    admission.list().entries().iter().cloned(),
                )
                .unwrap();
                prop_assert_eq!(&rebuilt, admission.list());
            }

            #[test]
            fn prop_tombstone_set_merge_is_commutative_and_idempotent(
                seq_a in 1u64..=100,
                seq_b in 1u64..=100,
                issued_a in 1u64..1_000_000,
                issued_b in 1u64..1_000_000,
                reason_a in reason_strategy(),
                reason_b in reason_strategy(),
            ) {
                let (key_a, id_a) = author_identity(11, 'a');
                let (key_b, id_b) = author_identity(22, 'b');
                let trusted = BTreeSet::new();

                let signed_a = SignedProgramTombstone::sign(
                    &ProgramTombstone {
                        record: id_a.clone(),
                        role: TombstoneRole::Author,
                        issuer: id_a.author.clone(),
                        seq: seq_a,
                        issued_at: issued_a,
                        reason: reason_a,
                        note: None,
                    },
                    &key_a,
                )
                .unwrap();
                let signed_b = SignedProgramTombstone::sign(
                    &ProgramTombstone {
                        record: id_b.clone(),
                        role: TombstoneRole::Author,
                        issuer: id_b.author.clone(),
                        seq: seq_b,
                        issued_at: issued_b,
                        reason: reason_b,
                        note: None,
                    },
                    &key_b,
                )
                .unwrap();

                let mut set_a = TombstoneSet::default();
                set_a.apply(signed_a.clone(), &trusted).unwrap();
                let mut set_b = TombstoneSet::default();
                set_b.apply(signed_b.clone(), &trusted).unwrap();

                let mut ab = set_a.clone();
                ab.merge(&set_b, &trusted).unwrap();
                let mut ba = set_b.clone();
                ba.merge(&set_a, &trusted).unwrap();

                prop_assert_eq!(&ab, &ba);
                prop_assert_eq!(ab.merge(&set_b, &trusted).unwrap(), 0);
                prop_assert!(ab.is_identity_tombstoned(&id_a));
                prop_assert!(ab.is_identity_tombstoned(&id_b));

                let mut wrong_name = id_a.clone();
                wrong_name.name = "other-app".to_owned();
                prop_assert!(!ab.is_identity_tombstoned(&wrong_name));
            }
        }
    }
}
