//! Error types for collaborative editing sessions, split out of
//! `collab.rs` (#23818) when it regrew past the 2500 production-line
//! limit. Re-exported from `collab.rs`; public paths are unchanged.

use crate::collab_steps::StepRefusal;
use id_store::documents::DocumentError;
use id_store::note_checkpoints::CheckpointError;
use id_store::talk_page::{ChainError, TalkPageError};

/// Why [`Document::try_apply_steps`](crate::collab::Document::try_apply_steps) refused a batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepsRejected {
    /// The batch was built on a stale version; `current` is the
    /// document's version now.
    VersionMismatch {
        /// The document's current version.
        current: u64,
    },
    /// A step breaks the step contract (#1618).
    Invalid(StepRefusal),
}

/// Why publishing a note checkpoint from a live session was refused
/// (#3819 slice 2).
#[derive(Debug)]
pub enum PublishCheckpointError {
    /// The session key does not name a note session (a filename session,
    /// or a note session this state never opened): checkpoints belong to
    /// notes, and a filename is not one.
    NotNoteSession(String),
    /// The checkpoint core refused the publication — notably
    /// [`CheckpointError::ExplicitMergeRequired`] when the note has
    /// concurrent heads: a save must never join them silently.
    Checkpoint(CheckpointError),
    /// The session's current content breaks the document rules.
    Document(DocumentError),
}

impl std::fmt::Display for PublishCheckpointError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotNoteSession(key) => write!(f, "session {key} is not a note session"),
            Self::Checkpoint(err) => write!(f, "{err}"),
            Self::Document(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for PublishCheckpointError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotNoteSession(_) => None,
            Self::Checkpoint(err) => Some(err),
            Self::Document(err) => Some(err),
        }
    }
}

impl From<CheckpointError> for PublishCheckpointError {
    fn from(err: CheckpointError) -> Self {
        Self::Checkpoint(err)
    }
}

impl From<DocumentError> for PublishCheckpointError {
    fn from(err: DocumentError) -> Self {
        Self::Document(err)
    }
}

/// Why a note session's end could not be recorded in the note's
/// changelog (#14272).
#[derive(Debug)]
pub enum SessionEntryError {
    /// The session entry could not be drafted or signed.
    Entry(TalkPageError),
    /// The note's changelog would not verify with the entry appended.
    Chain(ChainError),
}

impl std::fmt::Display for SessionEntryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Entry(err) => write!(f, "{err}"),
            Self::Chain(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for SessionEntryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Entry(err) => Some(err),
            Self::Chain(err) => Some(err),
        }
    }
}

impl From<TalkPageError> for SessionEntryError {
    fn from(err: TalkPageError) -> Self {
        Self::Entry(err)
    }
}

impl From<ChainError> for SessionEntryError {
    fn from(err: ChainError) -> Self {
        Self::Chain(err)
    }
}
