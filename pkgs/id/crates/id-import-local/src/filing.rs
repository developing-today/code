//! In-memory paper-inbox labels and reversible confirmation receipts.
//!
//! A host calls this model after explicit user confirmation. It preserves
//! input paths and blob digests but never reads or modifies files, grants
//! access, or persists anything across a restart.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;

use crate::ManifestEntry;

type EntryKey = (String, [u8; 32]);

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilingLabel {
    title: String,
    tag: String,
}

impl FilingLabel {
    /// Trim outside whitespace and reject empty or control-bearing labels.
    #[must_use]
    pub fn new(title: &str, tag: &str) -> Option<Self> {
        let title = title.trim();
        let tag = tag.trim();
        if [title, tag]
            .iter()
            .any(|value| value.is_empty() || value.chars().any(char::is_control))
        {
            return None;
        }
        Some(Self {
            title: title.to_owned(),
            tag: tag.to_owned(),
        })
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[must_use]
    pub fn tag(&self) -> &str {
        &self.tag
    }
}

#[derive(Clone, Debug)]
struct LabeledEntry {
    revision: u64,
    label: FilingLabel,
}

/// One caller-selected, currently filed revision, without source bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FiledMetadata<'a> {
    pub relative_path: &'a str,
    pub blake3_digest: [u8; 32],
    pub label: &'a FilingLabel,
}

#[derive(Debug)]
pub struct FilingReceipt {
    scope: [u8; 16],
    key: EntryKey,
    revision: u64,
    before: Option<LabeledEntry>,
}

/// Why a group of selected filings could not be confirmed together.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilingBatchConfirmError {
    /// No entries were supplied.
    Empty,
    /// The same path and content revision was supplied twice.
    Repeated { index: usize },
    /// There are not enough local revision numbers for the full batch.
    RevisionLimit,
}

/// Why a batch could not be undone without changing some other edit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilingBatchUndoError {
    /// No receipt was supplied.
    Empty,
    /// The receipt's local scope or revision is not current.
    NotCurrent { index: usize },
    /// The same entry was supplied twice.
    Repeated { index: usize },
}

/// A read-only local undo proposal row for an exact intake revision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FilingUndoPreviewRow<'a> {
    pub relative_path: &'a str,
    pub blake3_digest: [u8; 32],
    pub current: &'a FilingLabel,
    /// None means undo will remove the filing label, not the file.
    pub restored: Option<&'a FilingLabel>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilingUndoPreviewError {
    /// More than 64 requested receipts.
    TooManyRows,
    InvalidBatch(FilingBatchUndoError),
}

/// An owned snapshot of a proposed undo row. It holds metadata, not source bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilingUndoReviewRow {
    pub relative_path: String,
    pub blake3_digest: [u8; 32],
    pub current: FilingLabel,
    /// None means the filing label would be removed, not the file.
    pub restored: Option<FilingLabel>,
}

/// A batch that binds the reviewed rows to exactly the selected receipts.
/// This proposal is not permission to access or publish files.
pub struct FilingUndoProposal<'a> {
    receipts: Vec<&'a FilingReceipt>,
    rows: Vec<FilingUndoReviewRow>,
}

impl FilingUndoProposal<'_> {
    #[must_use]
    pub fn rows(&self) -> &[FilingUndoReviewRow] {
        &self.rows
    }
}

const MAX_FILING_PREVIEW_ROWS: usize = 64;

/// Exact selected metadata shown for review. This does not authorize access
/// or publication and contains no source-file contents.
pub struct FilingExportProposal {
    scope: [u8; 16],
    rows: Vec<(EntryKey, LabeledEntry)>,
}

impl FilingExportProposal {
    pub fn rows(&self) -> impl Iterator<Item = FiledMetadata<'_>> {
        self.rows.iter().map(|(key, entry)| FiledMetadata {
            relative_path: &key.0,
            blake3_digest: key.1,
            label: &entry.label,
        })
    }
}

#[derive(Debug)]
pub enum FilingExportError {
    TooManyRows,
    WrongScope,
    Changed { index: usize },
    Write(serde_json::Error),
}

/// One row of a local filing batch preview, without source bytes.
pub struct FilingBatchPreviewRow<'a> {
    entry: &'a ManifestEntry,
    expected_revision: Option<u64>,
    /// Label in effect when the preview was made.
    pub previous: Option<FilingLabel>,
    /// Proposed label for this exact intake revision.
    pub proposed: FilingLabel,
}

impl FilingBatchPreviewRow<'_> {
    /// The caller-selected relative path.
    #[must_use]
    pub fn relative_path(&self) -> &str {
        &self.entry.relative_path
    }

    /// Digest distinguishing different revisions at the same path.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        self.entry.blake3_digest
    }
}

/// A local batch proposal; it is not authorization to access or publish files.
pub struct FilingBatchPreview<'a> {
    scope: [u8; 16],
    rows: Vec<FilingBatchPreviewRow<'a>>,
}

impl<'a> FilingBatchPreview<'a> {
    /// Review the rows in selection order before asking for confirmation.
    #[must_use]
    pub fn rows(&self) -> &[FilingBatchPreviewRow<'a>] {
        &self.rows
    }
}

/// Why a local preview or its confirmation could not be completed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilingBatchPreviewError {
    /// More than 64 requested rows.
    TooManyRows,
    /// The underlying batch cannot be confirmed.
    InvalidBatch(FilingBatchConfirmError),
    /// The preview belongs to another live book.
    WrongScope,
    /// A selected row changed after the preview was made (zero-based index).
    Stale { index: usize },
}

#[derive(Debug)]
pub struct LocalFilingBook {
    scope: [u8; 16],
    next_revision: u64,
    labels: BTreeMap<EntryKey, LabeledEntry>,
}

impl LocalFilingBook {
    /// Use a fresh local scope per live book; receipts from another scope
    /// cannot be applied here, and receipts do not survive a cold restart.
    #[must_use]
    pub fn new(scope: [u8; 16]) -> Self {
        Self {
            scope,
            next_revision: 0,
            labels: BTreeMap::new(),
        }
    }

    /// Attach labels to the exact selected intake revision after confirmation.
    /// Returns no receipt or state change if the local revision counter is full.
    pub fn confirm(&mut self, entry: &ManifestEntry, label: FilingLabel) -> Option<FilingReceipt> {
        let revision = self.next_revision.checked_add(1)?;
        Some(self.apply_confirmation(entry, label, revision))
    }

    /// Confirm all selected entries together, returning receipts in input order.
    ///
    /// # Errors
    /// Refuses empty batches, duplicate intake revisions, and a full local
    /// counter without altering any label. An index is zero-based.
    pub fn confirm_batch(
        &mut self,
        entries: &[(&ManifestEntry, FilingLabel)],
    ) -> Result<Vec<FilingReceipt>, FilingBatchConfirmError> {
        self.check_confirm_batch(entries)?;

        let mut receipts = Vec::with_capacity(entries.len());
        for (entry, label) in entries {
            // The entire revision range was checked before the first update.
            let revision = self.next_revision + 1;
            receipts.push(self.apply_confirmation(entry, label.clone(), revision));
        }
        Ok(receipts)
    }

    fn check_confirm_batch(
        &self,
        entries: &[(&ManifestEntry, FilingLabel)],
    ) -> Result<(), FilingBatchConfirmError> {
        if entries.is_empty() {
            return Err(FilingBatchConfirmError::Empty);
        }
        let count =
            u64::try_from(entries.len()).map_err(|_| FilingBatchConfirmError::RevisionLimit)?;
        self.next_revision
            .checked_add(count)
            .ok_or(FilingBatchConfirmError::RevisionLimit)?;

        let mut keys = BTreeSet::new();
        for (index, (entry, _)) in entries.iter().enumerate() {
            if !keys.insert((entry.relative_path.as_str(), entry.blake3_digest)) {
                return Err(FilingBatchConfirmError::Repeated { index });
            }
        }
        Ok(())
    }

    /// Preview previous and proposed labels for up to 64 selected exact revisions.
    /// Requires no file reads and changes no state.
    ///
    /// # Errors
    /// Refuses excessive, empty, duplicate or revision-exhausting proposals.
    pub fn preview_batch<'a>(
        &self,
        entries: &[(&'a ManifestEntry, FilingLabel)],
    ) -> Result<FilingBatchPreview<'a>, FilingBatchPreviewError> {
        if entries.len() > MAX_FILING_PREVIEW_ROWS {
            return Err(FilingBatchPreviewError::TooManyRows);
        }
        self.check_confirm_batch(entries)
            .map_err(FilingBatchPreviewError::InvalidBatch)?;
        let rows = entries
            .iter()
            .map(|(entry, proposed)| {
                let current = self
                    .labels
                    .get(&(entry.relative_path.clone(), entry.blake3_digest));
                FilingBatchPreviewRow {
                    entry,
                    expected_revision: current.map(|row| row.revision),
                    previous: current.map(|row| row.label.clone()),
                    proposed: proposed.clone(),
                }
            })
            .collect();
        Ok(FilingBatchPreview {
            scope: self.scope,
            rows,
        })
    }

    /// Apply the proposal only if its selected rows still match the review.
    /// The caller obtains explicit user confirmation before calling this.
    ///
    /// # Errors
    /// Refuses a foreign book, stale row or exhausted revision range, without changes.
    pub fn confirm_preview(
        &mut self,
        preview: FilingBatchPreview<'_>,
    ) -> Result<Vec<FilingReceipt>, FilingBatchPreviewError> {
        if preview.scope != self.scope {
            return Err(FilingBatchPreviewError::WrongScope);
        }
        for (index, row) in preview.rows.iter().enumerate() {
            let current = self
                .labels
                .get(&(row.entry.relative_path.clone(), row.entry.blake3_digest));
            if current.map(|entry| entry.revision) != row.expected_revision {
                return Err(FilingBatchPreviewError::Stale { index });
            }
        }
        let entries: Vec<_> = preview
            .rows
            .into_iter()
            .map(|row| (row.entry, row.proposed))
            .collect();
        self.confirm_batch(&entries)
            .map_err(FilingBatchPreviewError::InvalidBatch)
    }

    fn apply_confirmation(
        &mut self,
        entry: &ManifestEntry,
        label: FilingLabel,
        revision: u64,
    ) -> FilingReceipt {
        let key = (entry.relative_path.clone(), entry.blake3_digest);
        let before = self
            .labels
            .insert(key.clone(), LabeledEntry { revision, label });
        self.next_revision = revision;
        FilingReceipt {
            scope: self.scope,
            key,
            revision,
            before,
        }
    }

    /// Undo only while this exact update is current, never a later edit.
    /// A repeated, foreign, or out-of-order receipt is a no-op.
    pub fn undo(&mut self, receipt: &FilingReceipt) -> bool {
        if !self.receipt_is_current(receipt) {
            return false;
        }
        self.undo_current(receipt);
        true
    }

    /// Undo one set of current confirmations together or change nothing.
    ///
    /// # Errors
    /// Refuses empty batches, repeated entries, and stale or foreign receipts.
    /// Reported indexes are zero-based in the supplied order.
    pub fn undo_batch(&mut self, receipts: &[&FilingReceipt]) -> Result<(), FilingBatchUndoError> {
        self.check_undo_batch(receipts)?;
        for receipt in receipts {
            self.undo_current(receipt);
        }
        Ok(())
    }

    /// Preview only the selected current receipts in their supplied order.
    /// Labels are local metadata; the host may not use this to authorize access.
    /// Apply with undo_batch after explicit confirmation; it rechecks freshness.
    ///
    /// # Errors
    /// Refuses excessive, empty, duplicate, stale, or foreign receipts.
    pub fn preview_undo_batch<'a>(
        &'a self,
        receipts: &[&'a FilingReceipt],
    ) -> Result<Vec<FilingUndoPreviewRow<'a>>, FilingUndoPreviewError> {
        if receipts.len() > MAX_FILING_PREVIEW_ROWS {
            return Err(FilingUndoPreviewError::TooManyRows);
        }
        self.check_undo_batch(receipts)
            .map_err(FilingUndoPreviewError::InvalidBatch)?;
        receipts
            .iter()
            .enumerate()
            .map(|(index, receipt)| {
                let row =
                    self.labels
                        .get(&receipt.key)
                        .ok_or(FilingUndoPreviewError::InvalidBatch(
                            FilingBatchUndoError::NotCurrent { index },
                        ))?;
                Ok(FilingUndoPreviewRow {
                    relative_path: &receipt.key.0,
                    blake3_digest: receipt.key.1,
                    current: &row.label,
                    restored: receipt.before.as_ref().map(|before| &before.label),
                })
            })
            .collect()
    }

    /// Make a reviewable undo proposal that does not borrow the live book.
    /// Unrelated edits can proceed while the caller reviews this snapshot.
    ///
    /// # Errors
    /// Refuses anything that the bounded undo preview refuses.
    pub fn prepare_undo_batch<'a>(
        &self,
        receipts: &[&'a FilingReceipt],
    ) -> Result<FilingUndoProposal<'a>, FilingUndoPreviewError> {
        let rows = self
            .preview_undo_batch(receipts)?
            .into_iter()
            .map(|row| FilingUndoReviewRow {
                relative_path: row.relative_path.to_owned(),
                blake3_digest: row.blake3_digest,
                current: row.current.clone(),
                restored: row.restored.cloned(),
            })
            .collect();
        Ok(FilingUndoProposal {
            receipts: receipts.to_vec(),
            rows,
        })
    }

    /// Undo exactly the reviewed batch after the caller confirms it.
    ///
    /// # Errors
    /// Refuses the entire group if any selected receipt is no longer current.
    pub fn confirm_undo_preview(
        &mut self,
        proposal: FilingUndoProposal<'_>,
    ) -> Result<(), FilingBatchUndoError> {
        self.undo_batch(&proposal.receipts)
    }

    fn check_undo_batch(&self, receipts: &[&FilingReceipt]) -> Result<(), FilingBatchUndoError> {
        if receipts.is_empty() {
            return Err(FilingBatchUndoError::Empty);
        }
        let mut keys = BTreeSet::new();
        for (index, receipt) in receipts.iter().enumerate() {
            if !self.receipt_is_current(receipt) {
                return Err(FilingBatchUndoError::NotCurrent { index });
            }
            if !keys.insert(&receipt.key) {
                return Err(FilingBatchUndoError::Repeated { index });
            }
        }
        Ok(())
    }

    fn receipt_is_current(&self, receipt: &FilingReceipt) -> bool {
        receipt.scope == self.scope
            && self
                .labels
                .get(&receipt.key)
                .is_some_and(|row| row.revision == receipt.revision)
    }

    fn undo_current(&mut self, receipt: &FilingReceipt) {
        if let Some(before) = &receipt.before {
            self.labels.insert(receipt.key.clone(), before.clone());
        } else {
            self.labels.remove(&receipt.key);
        }
    }

    /// Project only explicitly selected, currently filed revisions.
    ///
    /// Output is sorted by path and digest. Repeated selections, unfiled
    /// revisions, and labels undone before this call do not create rows.
    /// The caller is responsible for selecting authorized entries before
    /// using this local projection; this does not write or share anything.
    #[must_use]
    pub fn project_selected<'a>(&'a self, selected: &[ManifestEntry]) -> Vec<FiledMetadata<'a>> {
        let mut chosen = BTreeMap::new();
        for entry in selected {
            if let Some((key, row)) = self
                .labels
                .get_key_value(&(entry.relative_path.clone(), entry.blake3_digest))
            {
                chosen.insert(
                    key,
                    FiledMetadata {
                        relative_path: &key.0,
                        blake3_digest: key.1,
                        label: &row.label,
                    },
                );
            }
        }
        chosen.into_values().collect()
    }

    /// Write deterministic version-1 JSON for the caller's explicit selection.
    ///
    /// Contains only relative paths, content digests and filing labels, not
    /// file bytes. The caller chooses the sink and is responsible for both
    /// authorization and any atomic publication of the bytes.
    ///
    /// # Errors
    /// Returns the serialization or sink error without mutating the book.
    pub fn write_selected_json(
        &self,
        selected: &[ManifestEntry],
        sink: impl Write,
    ) -> serde_json::Result<()> {
        write_filed_json(self.project_selected(selected), sink)
    }

    /// Take a bounded snapshot of the caller-selected current metadata.
    /// Missing and duplicate selections are handled as in project_selected.
    ///
    /// # Errors
    /// Refuses more than 64 selections before inspecting the book.
    pub fn prepare_export(
        &self,
        selected: &[ManifestEntry],
    ) -> Result<FilingExportProposal, FilingExportError> {
        if selected.len() > MAX_FILING_PREVIEW_ROWS {
            return Err(FilingExportError::TooManyRows);
        }
        let rows = self
            .project_selected(selected)
            .into_iter()
            .filter_map(|row| {
                let key = (row.relative_path.to_owned(), row.blake3_digest);
                self.labels.get(&key).cloned().map(|entry| (key, entry))
            })
            .collect();
        Ok(FilingExportProposal {
            scope: self.scope,
            rows,
        })
    }

    /// Write precisely the reviewed metadata if the selected revisions are
    /// still current. The caller must recheck permission and choose the sink.
    ///
    /// # Errors
    /// Scope or revision mismatches fail before writing. A failing sink may
    /// still contain partial bytes; atomic publication remains the host's job.
    pub fn write_reviewed_export(
        &self,
        proposal: &FilingExportProposal,
        sink: impl Write,
    ) -> Result<(), FilingExportError> {
        if proposal.scope != self.scope {
            return Err(FilingExportError::WrongScope);
        }
        for (index, (key, shown)) in proposal.rows.iter().enumerate() {
            if self
                .labels
                .get(key)
                .is_none_or(|row| row.revision != shown.revision)
            {
                return Err(FilingExportError::Changed { index });
            }
        }
        write_filed_json(proposal.rows(), sink).map_err(FilingExportError::Write)
    }

    #[must_use]
    pub fn label_for(&self, entry: &ManifestEntry) -> Option<&FilingLabel> {
        self.labels
            .get(&(entry.relative_path.clone(), entry.blake3_digest))
            .map(|row| &row.label)
    }
}

fn write_filed_json<'a>(
    rows: impl IntoIterator<Item = FiledMetadata<'a>>,
    sink: impl Write,
) -> serde_json::Result<()> {
    let entries: Vec<_> = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "path": row.relative_path,
                "blake3": crate::hex_digest(&row.blake3_digest),
                "title": row.label.title(),
                "tag": row.label.tag(),
            })
        })
        .collect();
    serde_json::to_writer(
        sink,
        &serde_json::json!({"format": "id.paperwork-filed-metadata.v1", "entries": entries}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LocalTextCompanion, local_intake_manifest};

    fn entry(path: &str, bytes: &[u8]) -> ManifestEntry {
        local_intake_manifest(&[LocalTextCompanion {
            relative_path: path,
            bytes,
        }])
        .unwrap()
        .remove(0)
    }

    #[test]
    fn undo_preview_shows_restore_and_unfile_and_never_overwrites_a_later_edit() {
        let edited = entry("receipts/same.txt", b"edited");
        let created = entry("receipts/same.txt", b"created");
        let old = FilingLabel::new("Previous", "manual").unwrap();
        let new = FilingLabel::new("Current", "inbox").unwrap();
        let later = FilingLabel::new("Later", "archive").unwrap();
        let mut book = LocalFilingBook::new([7; 16]);
        book.confirm(&edited, old.clone()).unwrap();
        let first = book.confirm(&edited, new.clone()).unwrap();
        let second = book.confirm(&created, new.clone()).unwrap();

        let rows = book.preview_undo_batch(&[&second, &first]).unwrap();
        assert_eq!(rows[0].relative_path, "receipts/same.txt");
        assert_eq!(rows[0].blake3_digest, created.blake3_digest);
        assert_eq!(rows[0].current, &new);
        assert_eq!(rows[0].restored, None);
        assert_eq!(rows[1].blake3_digest, edited.blake3_digest);
        assert_eq!(rows[1].restored, Some(&old));
        drop(rows);

        book.confirm(&edited, later.clone()).unwrap();
        assert_eq!(
            book.preview_undo_batch(&[&second, &first]),
            Err(FilingUndoPreviewError::InvalidBatch(
                FilingBatchUndoError::NotCurrent { index: 1 }
            ))
        );
        assert_eq!(
            book.undo_batch(&[&second, &first]),
            Err(FilingBatchUndoError::NotCurrent { index: 1 })
        );
        assert_eq!(book.label_for(&created), Some(&new));
        assert_eq!(book.label_for(&edited), Some(&later));
    }

    #[test]
    fn prepared_undo_binds_rows_and_refuses_a_stale_later_receipt_atomically() {
        let one = entry("same.pdf", b"first revision");
        let two = entry("same.pdf", b"second revision");
        let unrelated = entry("other.pdf", b"other revision");
        let label = FilingLabel::new("Review", "inbox").unwrap();
        let later = FilingLabel::new("Later edit", "keep").unwrap();
        let mut book = LocalFilingBook::new([7; 16]);
        let a = book.confirm(&one, label.clone()).unwrap();
        let b = book.confirm(&two, label.clone()).unwrap();
        let reviewed = book.prepare_undo_batch(&[&a, &b]).unwrap();
        assert_eq!(reviewed.rows()[0].blake3_digest, one.blake3_digest);
        assert_eq!(reviewed.rows()[1].blake3_digest, two.blake3_digest);
        assert_eq!(reviewed.rows()[1].restored, None);
        let newer = book.confirm(&two, later.clone()).unwrap();
        assert_eq!(reviewed.rows()[1].current, label);
        assert_eq!(
            book.confirm_undo_preview(reviewed),
            Err(FilingBatchUndoError::NotCurrent { index: 1 }),
        );
        assert_eq!(book.label_for(&one), Some(&label));
        assert_eq!(book.label_for(&two), Some(&later));

        let reviewed = book.prepare_undo_batch(&[&newer, &a]).unwrap();
        assert_eq!(reviewed.rows()[0].restored.as_ref(), Some(&label));
        book.confirm(&unrelated, later.clone()).unwrap();
        assert_eq!(book.confirm_undo_preview(reviewed), Ok(()));
        assert_eq!(book.label_for(&one), None);
        assert_eq!(book.label_for(&two), Some(&label));
        assert_eq!(book.label_for(&unrelated), Some(&later));
    }

    #[test]
    fn filing_undo_keeps_other_revisions_and_newer_edits() {
        let first = entry("receipts/paper.txt", b"revision one");
        let other = entry("receipts/paper.txt", b"revision two");
        let old = FilingLabel::new("Old receipt", "reading").unwrap();
        let new = FilingLabel::new("New receipt", "archive").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);

        let created = book.confirm(&first, old.clone()).unwrap();
        let edited = book.confirm(&first, new.clone()).unwrap();
        book.confirm(&other, new.clone()).unwrap();
        assert!(!book.undo(&created));
        assert_eq!(book.label_for(&first), Some(&new));
        assert!(book.undo(&edited));
        assert!(!book.undo(&edited));
        assert_eq!(book.label_for(&first), Some(&old));
        assert!(book.undo(&created));
        assert!(book.label_for(&first).is_none());
        assert_eq!(book.label_for(&other), Some(&new));
    }

    #[test]
    fn filing_rejects_blank_labels_and_foreign_undo_receipts() {
        assert!(FilingLabel::new("  ", "valid").is_none());
        assert!(FilingLabel::new("valid", "new\nline").is_none());
        let label = FilingLabel::new("  A title  ", " manuals ").unwrap();
        assert_eq!((label.title(), label.tag()), ("A title", "manuals"));

        let selected = entry("manuals/paper.txt", b"same bytes");
        let mut first = LocalFilingBook::new([1; 16]);
        let mut second = LocalFilingBook::new([2; 16]);
        let receipt = first.confirm(&selected, label.clone()).unwrap();
        second.confirm(&selected, label.clone()).unwrap();
        assert!(!second.undo(&receipt));
        assert_eq!(second.label_for(&selected), Some(&label));
    }

    #[test]
    fn projection_contains_only_explicit_current_revisions_once() {
        let a = entry("a.txt", b"first");
        let old_a = entry("a.txt", b"old");
        let b = entry("b.txt", b"second");
        let private = entry("private.txt", b"not selected");
        let label = FilingLabel::new("Filed", "work").unwrap();
        let mut book = LocalFilingBook::new([3; 16]);
        book.confirm(&private, label.clone()).unwrap();
        book.confirm(&a, label.clone()).unwrap();
        let receipt = book.confirm(&b, label.clone()).unwrap();

        let selected = [b.clone(), old_a, a.clone(), a.clone()];
        let rows = book.project_selected(&selected);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[0].relative_path, rows[0].blake3_digest),
            ("a.txt", a.blake3_digest)
        );
        assert_eq!(
            (rows[1].relative_path, rows[1].blake3_digest),
            ("b.txt", b.blake3_digest)
        );
        assert_eq!(rows[0].label, &label);
        assert!(book.project_selected(&[]).is_empty());

        assert!(book.undo(&receipt));
        let after_undo = book.project_selected(&selected);
        assert_eq!(after_undo.len(), 1);
        assert_eq!(after_undo[0].relative_path, "a.txt");
    }

    #[test]
    fn portable_json_is_versioned_sorted_and_contains_only_selected_metadata() {
        let a = entry("a-café.txt", b"unexported companion contents");
        let b = entry("b.txt", b"second companion contents");
        let hidden = entry("private.txt", b"not selected");
        let label = FilingLabel::new("Café \"receipts\"", "inbox").unwrap();
        let mut book = LocalFilingBook::new([4; 16]);
        for item in [&a, &b, &hidden] {
            book.confirm(item, label.clone()).unwrap();
        }
        let mut first = Vec::new();
        let mut second = Vec::new();
        book.write_selected_json(&[b.clone(), a.clone(), b.clone()], &mut first)
            .unwrap();
        book.write_selected_json(&[a.clone(), b.clone()], &mut second)
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&first).unwrap(),
            serde_json::json!({
                "format": "id.paperwork-filed-metadata.v1",
                "entries": [
                    {"path": "a-café.txt", "blake3": crate::hex_digest(&a.blake3_digest), "title": "Café \"receipts\"", "tag": "inbox"},
                    {"path": "b.txt", "blake3": crate::hex_digest(&b.blake3_digest), "title": "Café \"receipts\"", "tag": "inbox"},
                ]
            })
        );
    }

    #[test]
    fn filing_export_review_rechecks_before_writing_any_metadata() {
        let first = entry("a.txt", b"first");
        let second = entry("b.txt", b"second");
        let unrelated = entry("c.txt", b"other");
        let label = FilingLabel::new("Paper", "inbox").unwrap();
        let mut book = LocalFilingBook::new([9; 16]);
        book.confirm(&first, label.clone()).unwrap();
        book.confirm(&second, label.clone()).unwrap();
        let selection = [second.clone(), first.clone(), second.clone()];
        let shown = book.prepare_export(&selection).unwrap();
        assert_eq!(
            shown
                .rows()
                .map(|row| row.relative_path)
                .collect::<Vec<_>>(),
            ["a.txt", "b.txt"]
        );

        book.confirm(&unrelated, label.clone()).unwrap();
        let mut direct = Vec::new();
        let mut reviewed = Vec::new();
        book.write_selected_json(&selection, &mut direct).unwrap();
        book.write_reviewed_export(&shown, &mut reviewed).unwrap();
        assert_eq!(reviewed, direct);

        // Even reconfirming the same title spends a new filing revision.
        book.confirm(&second, label).unwrap();
        let mut denied = Vec::new();
        assert!(matches!(
            book.write_reviewed_export(&shown, &mut denied),
            Err(FilingExportError::Changed { index: 1 })
        ));
        assert!(matches!(
            LocalFilingBook::new([8; 16]).write_reviewed_export(&shown, &mut denied),
            Err(FilingExportError::WrongScope)
        ));
        assert!(matches!(
            book.prepare_export(&vec![first; 65]),
            Err(FilingExportError::TooManyRows)
        ));
        assert!(denied.is_empty());
    }

    #[test]
    fn interrupted_metadata_sink_leaves_selection_retryable() {
        struct LimitedSink(Vec<u8>);
        impl Write for LimitedSink {
            fn write(&mut self, input: &[u8]) -> std::io::Result<usize> {
                let capacity = 10_usize.saturating_sub(self.0.len());
                if capacity == 0 {
                    return Err(std::io::Error::other("simulated sink failure"));
                }
                let count = input.len().min(capacity);
                self.0.extend_from_slice(&input[..count]);
                Ok(count)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        let selected = [entry("receipts/synthetic.txt", b"synthetic companion")];
        let label = FilingLabel::new("Receipt", "test").unwrap();
        let mut book = LocalFilingBook::new([5; 16]);
        let receipt = book.confirm(&selected[0], label.clone()).unwrap();

        let mut expected = Vec::new();
        book.write_selected_json(&selected, &mut expected).unwrap();

        let mut failed = LimitedSink(Vec::new());
        let error = book
            .write_selected_json(&selected, &mut failed)
            .unwrap_err();
        assert!(error.is_io());
        assert_eq!(failed.0, expected[..10]);
        assert_eq!(book.label_for(&selected[0]), Some(&label));

        let mut retried = Vec::new();
        book.write_selected_json(&selected, &mut retried).unwrap();
        assert_eq!(retried, expected);
        assert!(book.undo(&receipt));
        assert!(book.project_selected(&selected).is_empty());
    }

    #[test]
    fn batch_undo_restores_each_prior_label_and_removes_new_entries() {
        let first = entry("paper.txt", b"first");
        let second = entry("paper.txt", b"second");
        let prior = FilingLabel::new("Old", "reading").unwrap();
        let filed = FilingLabel::new("New", "archive").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        book.confirm(&first, prior.clone()).unwrap();
        let update = book.confirm(&first, filed.clone()).unwrap();
        let created = book.confirm(&second, filed).unwrap();
        assert_eq!(book.undo_batch(&[&created, &update]), Ok(()));
        assert_eq!(book.label_for(&first), Some(&prior));
        assert!(book.label_for(&second).is_none());
        assert_eq!(
            book.undo_batch(&[&created]),
            Err(FilingBatchUndoError::NotCurrent { index: 0 })
        );
    }

    #[test]
    fn batch_undo_does_not_apply_a_valid_prefix_before_later_refusal() {
        let first = entry("one.txt", b"one");
        let second = entry("two.txt", b"two");
        let filed = FilingLabel::new("Filed", "archive").unwrap();
        let later = FilingLabel::new("Later", "review").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        let one = book.confirm(&first, filed.clone()).unwrap();
        let stale = book.confirm(&second, filed.clone()).unwrap();
        book.confirm(&second, later.clone()).unwrap();
        assert_eq!(
            book.undo_batch(&[&one, &stale]),
            Err(FilingBatchUndoError::NotCurrent { index: 1 })
        );
        assert_eq!(book.label_for(&first), Some(&filed));
        assert_eq!(book.label_for(&second), Some(&later));

        let mut other = LocalFilingBook::new([2; 16]);
        let foreign = other.confirm(&second, filed.clone()).unwrap();
        assert_eq!(
            book.undo_batch(&[&one, &foreign]),
            Err(FilingBatchUndoError::NotCurrent { index: 1 })
        );
        assert_eq!(book.label_for(&first), Some(&filed));
    }

    #[test]
    fn batch_undo_refuses_empty_or_duplicate_receipts() {
        let paper = entry("paper.txt", b"paper");
        let filed = FilingLabel::new("Filed", "archive").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        let receipt = book.confirm(&paper, filed.clone()).unwrap();
        assert_eq!(book.undo_batch(&[]), Err(FilingBatchUndoError::Empty));
        assert_eq!(
            book.undo_batch(&[&receipt, &receipt]),
            Err(FilingBatchUndoError::Repeated { index: 1 })
        );
        assert_eq!(book.label_for(&paper), Some(&filed));
    }

    #[test]
    fn batch_confirmation_supports_same_path_distinct_revisions_and_one_undo() {
        let first = entry("paper.txt", b"first");
        let second = entry("paper.txt", b"second");
        let prior = FilingLabel::new("Old", "review").unwrap();
        let next = FilingLabel::new("New", "filed").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        book.confirm(&first, prior.clone()).unwrap();
        let receipts = book
            .confirm_batch(&[(&first, next.clone()), (&second, next.clone())])
            .unwrap();
        assert_eq!(receipts.len(), 2);
        assert_eq!(receipts[0].revision, 2);
        assert_eq!(receipts[1].revision, 3);
        assert_eq!(book.label_for(&first), Some(&next));
        assert_eq!(book.label_for(&second), Some(&next));
        let undo = receipts.iter().collect::<Vec<_>>();
        assert_eq!(book.undo_batch(&undo), Ok(()));
        assert_eq!(book.label_for(&first), Some(&prior));
        assert!(book.label_for(&second).is_none());
    }

    #[test]
    fn batch_confirmation_rejects_a_duplicate_before_allocating_a_revision() {
        let revision = entry("paper.txt", b"original");
        let label = FilingLabel::new("New", "filed").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        assert!(matches!(
            book.confirm_batch(&[]),
            Err(FilingBatchConfirmError::Empty)
        ));
        assert!(matches!(
            book.confirm_batch(&[(&revision, label.clone()), (&revision, label)]),
            Err(FilingBatchConfirmError::Repeated { index: 1 })
        ));
        assert_eq!(book.next_revision, 0);
        assert!(book.label_for(&revision).is_none());
    }

    #[test]
    fn batch_confirmation_uses_the_final_revisions_without_recycling() {
        let first = entry("one.txt", b"one");
        let second = entry("two.txt", b"two");
        let label = FilingLabel::new("New", "filed").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        book.next_revision = u64::MAX - 2;
        let receipts = book
            .confirm_batch(&[(&first, label.clone()), (&second, label.clone())])
            .unwrap();
        assert_eq!(receipts[0].revision, u64::MAX - 1);
        assert_eq!(receipts[1].revision, u64::MAX);
        assert_eq!(book.undo_batch(&[&receipts[0], &receipts[1]]), Ok(()));
        assert!(book.label_for(&first).is_none());
        assert!(book.label_for(&second).is_none());
        assert_eq!(book.next_revision, u64::MAX);
        assert!(book.confirm(&first, label).is_none());
        assert!(book.label_for(&first).is_none());
    }

    #[test]
    fn batch_confirmation_refuses_when_only_some_revisions_fit() {
        let first = entry("one.txt", b"one");
        let second = entry("two.txt", b"two");
        let label = FilingLabel::new("New", "filed").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        book.next_revision = u64::MAX - 1;
        assert!(matches!(
            book.confirm_batch(&[(&first, label.clone()), (&second, label)]),
            Err(FilingBatchConfirmError::RevisionLimit)
        ));
        assert_eq!(book.next_revision, u64::MAX - 1);
        assert!(book.label_for(&first).is_none());
        assert!(book.label_for(&second).is_none());
    }

    #[test]
    fn preview_filing_batch_shows_old_and_proposed_and_ignores_unrelated_edits() {
        let first = entry("paper.txt", b"first");
        let second = entry("paper.txt", b"second");
        let unrelated = entry("outside.txt", b"outside");
        let old = FilingLabel::new("Old", "review").unwrap();
        let new = FilingLabel::new("New", "filed").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        book.confirm(&first, old.clone()).unwrap();
        let preview = book
            .preview_batch(&[(&first, new.clone()), (&second, new.clone())])
            .unwrap();
        assert_eq!(preview.rows()[0].relative_path(), "paper.txt");
        assert_ne!(preview.rows()[0].digest(), preview.rows()[1].digest());
        assert_eq!(preview.rows()[0].previous.as_ref(), Some(&old));
        assert!(preview.rows()[1].previous.is_none());
        assert_eq!(&preview.rows()[1].proposed, &new);
        assert!(book.label_for(&second).is_none());
        book.confirm(&unrelated, old).unwrap();
        assert_eq!(book.confirm_preview(preview).unwrap().len(), 2);
        assert_eq!(book.label_for(&second), Some(&new));
    }

    #[test]
    fn test_filing_preview_accepts_64_and_refuses_65_without_partial_change() {
        let entries: Vec<_> = (0..65)
            .map(|index| entry(&format!("scan-{index:02}.txt"), b"synthetic scan"))
            .collect();
        let old = FilingLabel::new("Original", "review").unwrap();
        let proposed = FilingLabel::new("Confirmed", "filed").unwrap();
        let choices: Vec<_> = entries
            .iter()
            .map(|entry| (entry, proposed.clone()))
            .collect();
        let mut book = LocalFilingBook::new([1; 16]);
        book.confirm(&entries[0], old.clone()).unwrap();

        assert_eq!(MAX_FILING_PREVIEW_ROWS, 64);
        assert!(matches!(
            book.preview_batch(&choices),
            Err(FilingBatchPreviewError::TooManyRows)
        ));
        assert_eq!(book.label_for(&entries[0]), Some(&old));
        assert!(
            entries[1..]
                .iter()
                .all(|entry| book.label_for(entry).is_none())
        );

        let preview = book.preview_batch(&choices[..64]).unwrap();
        assert_eq!(preview.rows().len(), 64);
        let receipts = book.confirm_preview(preview).unwrap();
        assert_eq!(receipts.len(), 64);
        assert!(
            entries[..64]
                .iter()
                .all(|entry| book.label_for(entry) == Some(&proposed))
        );
        assert!(book.label_for(&entries[64]).is_none());

        let receipt_refs: Vec<_> = receipts.iter().collect();
        book.undo_batch(&receipt_refs).unwrap();
        assert_eq!(book.label_for(&entries[0]), Some(&old));
        assert!(
            entries[1..]
                .iter()
                .all(|entry| book.label_for(entry).is_none())
        );
    }

    #[test]
    fn preview_filing_batch_refuses_stale_later_row_and_foreign_scope() {
        let first = entry("one.txt", b"one");
        let second = entry("two.txt", b"two");
        let proposed = FilingLabel::new("Proposed", "filed").unwrap();
        let newer = FilingLabel::new("Newer", "review").unwrap();
        let mut book = LocalFilingBook::new([1; 16]);
        let mut another = LocalFilingBook::new([2; 16]);
        let choices = [(&first, proposed.clone()), (&second, proposed)];
        let foreign = book.preview_batch(&choices).unwrap();
        assert!(matches!(
            another.confirm_preview(foreign),
            Err(FilingBatchPreviewError::WrongScope)
        ));
        let stale = book.preview_batch(&choices).unwrap();
        book.confirm(&second, newer.clone()).unwrap();
        assert!(matches!(
            book.confirm_preview(stale),
            Err(FilingBatchPreviewError::Stale { index: 1 })
        ));
        assert!(book.label_for(&first).is_none());
        assert_eq!(book.label_for(&second), Some(&newer));
    }
}
