//! Session fold for the TUI shell (#12818 slice 1).
//!
//! [`Session`] folds the server frames the statement presents
//! (`snapshot`, `event`, `view`, `records`, `form_result_status`,
//! `blob_stored`, `error`) into shell state. Every frame is checked against the
//! embedded contract on the way in. An `error` frame refuses the
//! session; it is never content.
//!
//! Reconnect follows the v1 history-identity rule: a reconnect
//! presents the last applied sequence and the session's resume
//! token. If the host continues contiguously from that sequence the
//! session resumes; otherwise continuity is unprovable and the
//! session is reset to the host's fresh snapshot. Divergence is never
//! merged.

use std::collections::BTreeMap;

use id::shell_contract::ShellContract;
use serde_json::Value;

/// Why a host frame could not be folded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionError {
    /// The embedded F13.1 contract could not be loaded.
    Contract(String),
    /// The frame violates the F13.1 contract.
    OutOfContract(String),
    /// The host refused the session with an `error` frame.
    Refused(String),
    /// A contract-valid frame is missing a field the fold requires.
    Malformed(&'static str),
    /// A frame kind the statement does not present.
    NotPresented(String),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Contract(why) => write!(f, "shell contract unavailable: {why}"),
            Self::OutOfContract(why) => write!(f, "host frame outside the F13.1 contract: {why}"),
            Self::Refused(message) => write!(f, "world host refused the session: {message}"),
            Self::Malformed(what) => write!(f, "host frame is malformed: {what}"),
            Self::NotPresented(kind) => write!(f, "host frame `{kind}` is not presented"),
        }
    }
}

impl std::error::Error for SessionError {}

impl SessionError {
    /// Whether the host refused the session with an `error` frame.
    #[must_use]
    pub const fn is_refused(&self) -> bool {
        matches!(self, Self::Refused(_))
    }

    /// Whether the frame violated the embedded F13.1 contract.
    #[must_use]
    pub const fn is_out_of_contract(&self) -> bool {
        matches!(self, Self::OutOfContract(_))
    }
}


/// What one folded host frame changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// A fresh snapshot replaced the session's state.
    Snapshot,
    /// A durable event was folded, advancing the history position.
    Event,
    /// A view replaced the presented screen.
    View,
    /// A records reply arrived.
    Records,
    /// The host answered a `form_result`.
    FormResultStatus,
    /// The host stored a joined-session blob and returned its address.
    BlobStored,
}

/// The TUI shell's folded session state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    last_sequence: u64,
    resume_token: Option<String>,
    resume_expect: Option<u64>,
    diverged: bool,
    events: Vec<Value>,
    view: Option<Value>,
    records: Option<Value>,
    last_form_status: Option<Value>,
    last_blob_stored: Option<Value>,
    participants: BTreeMap<u64, String>,
}

impl Session {
    /// A session with no folded state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The last applied sequence: the history position the shell
    /// presents on reconnect.
    #[must_use]
    pub const fn last_sequence(&self) -> u64 {
        self.last_sequence
    }

    /// The resume token the host last issued with a view, if any.
    #[must_use]
    pub fn resume_token(&self) -> Option<&str> {
        self.resume_token.as_deref()
    }

    /// Whether the last reconnect found its continuity unprovable.
    #[must_use]
    pub const fn diverged(&self) -> bool {
        self.diverged
    }

    /// Durable events folded since the last snapshot, oldest first.
    #[must_use]
    pub fn events(&self) -> &[Value] {
        &self.events
    }

    /// The presented view frame, if one arrived.
    #[must_use]
    pub const fn view(&self) -> Option<&Value> {
        self.view.as_ref()
    }

    /// The most recent `records` reply, if any.
    #[must_use]
    pub const fn records(&self) -> Option<&Value> {
        self.records.as_ref()
    }

    /// The most recent `form_result_status` reply, if any.
    #[must_use]
    pub const fn last_form_status(&self) -> Option<&Value> {
        self.last_form_status.as_ref()
    }

    /// The most recent joined-session blob receipt, if any.
    #[must_use]
    pub const fn last_blob_stored(&self) -> Option<&Value> {
        self.last_blob_stored.as_ref()
    }

    /// Display names from the last snapshot, keyed by participant
    /// id. A snapshot without a participant list leaves this empty.
    #[must_use]
    pub const fn participants(&self) -> &BTreeMap<u64, String> {
        &self.participants
    }

    /// Whether the session is currently awaiting a contiguous event
    /// after [`Session::begin_reconnect`].
    #[must_use]
    pub const fn is_reconnecting(&self) -> bool {
        self.resume_expect.is_some()
    }

    /// Number of durable events folded since the last snapshot.
    #[must_use]
    pub fn event_count(&self) -> usize {
        self.events.len()
    }

    /// Number of participants recorded in the last snapshot.
    #[must_use]
    pub fn participant_count(&self) -> usize {
        self.participants.len()
    }

    /// Look up one participant's display name by id from the last snapshot.
    #[must_use]
    pub fn participant_name(&self, id: u64) -> Option<&str> {
        self.participants.get(&id).map(String::as_str)
    }

    /// Whether a presented view frame has been folded since the last snapshot.
    #[must_use]
    pub const fn has_view(&self) -> bool {
        self.view.is_some()
    }

    /// Prepare a reconnect: remember that the next durable event must
    /// continue contiguously from the last applied sequence. The
    /// caller builds the `join` with [`crate::frames::join`] using
    /// [`Session::last_sequence`] and [`Session::resume_token`].
    pub fn begin_reconnect(&mut self) {
        self.resume_expect = self.last_sequence.checked_add(1);
        if self.resume_expect.is_none() {
            self.invalidate();
        }
    }

    fn invalidate(&mut self) {
        self.diverged = true;
        self.events.clear();
        self.view = None;
        self.resume_token = None;
        self.records = None;
        self.last_form_status = None;
        self.participants.clear();
    }

    /// Bound interactive history without changing the standalone fold.
    pub(crate) fn trim_history(&mut self) {
        // Evict in batches to amortize moving the retained slice.
        if self.events.len() > 512 {
            self.events.drain(..128);
        }
    }

    /// Fold one host frame.
    ///
    /// # Errors
    ///
    /// [`SessionError::OutOfContract`] for a frame the contract
    /// rejects, [`SessionError::Refused`] for an `error` frame,
    /// [`SessionError::Malformed`] for a missing required field, and
    /// [`SessionError::NotPresented`] for a contract-valid frame the
    /// statement does not present.
    pub fn apply(&mut self, frame: &Value) -> Result<Update, SessionError> {
        let contract = ShellContract::embedded().map_err(SessionError::Contract)?;
        let kind = contract
            .check_server_frame(frame)
            .map_err(SessionError::OutOfContract)?;
        // Never merge an unproven replay into the new history. A refusal
        // must still reach the caller even while waiting for a snapshot.
        if self.diverged && kind != "snapshot" && kind != "error" {
            return Err(SessionError::Malformed("waiting for a fresh snapshot"));
        }
        match kind {
            "snapshot" => {
                let snapshot = &frame["snapshot"];
                self.last_sequence = snapshot["current_sequence"]
                    .as_u64()
                    .ok_or(SessionError::Malformed("snapshot has no current_sequence"))?;
                self.participants = snapshot["participants"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .filter_map(|p| {
                                Some((p["id"].as_u64()?, p["display_name"].as_str()?.to_owned()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.events.clear();
                self.view = None;
                self.records = None;
                self.last_form_status = None;
                self.resume_token = None;
                self.resume_expect = None;
                self.diverged = false;
                Ok(Update::Snapshot)
            }
            "event" => {
                let event = &frame["event"];
                let sequence = event["sequence"]
                    .as_u64()
                    .ok_or(SessionError::Malformed("event has no unsigned sequence"))?;
                if let Some(expect) = self.resume_expect.take()
                    && sequence != expect
                {
                    self.invalidate();
                    self.last_sequence = self.last_sequence.max(sequence);
                    return Ok(Update::Event);
                }
                self.last_sequence = self.last_sequence.max(sequence);
                self.events.push(event.clone());
                Ok(Update::Event)
            }
            "view" => {
                let sequence = frame["sequence"]
                    .as_u64()
                    .ok_or(SessionError::Malformed("view has no unsigned sequence"))?;
                self.last_sequence = self.last_sequence.max(sequence);
                self.resume_token = frame["resume_token"].as_str().map(str::to_owned);
                self.view = Some(frame.clone());
                Ok(Update::View)
            }
            "records" => {
                self.records = Some(frame.clone());
                Ok(Update::Records)
            }
            "form_result_status" => {
                self.last_form_status = Some(frame.clone());
                Ok(Update::FormResultStatus)
            }
            "blob_stored" => {
                let hash = frame["hash"]
                    .as_str()
                    .ok_or(SessionError::Malformed("blob_stored has no hash"))?;
                let size = frame["size"]
                    .as_u64()
                    .ok_or(SessionError::Malformed("blob_stored has no size"))?;
                if !valid_blob_hash(hash) || size > crate::frames::MAX_BLOB_PUT_BYTES as u64 {
                    return Err(SessionError::Malformed(
                        "blob_stored receipt is out of bounds",
                    ));
                }
                self.last_blob_stored = Some(frame.clone());
                Ok(Update::BlobStored)
            }
            "error" => Err(SessionError::Refused(
                frame["message"]
                    .as_str()
                    .unwrap_or("unspecified error")
                    .to_owned(),
            )),
            other => Err(SessionError::NotPresented(other.to_owned())),
        }
    }
}

fn valid_blob_hash(hash: &str) -> bool {
    hash.len() == crate::frames::MAX_BLOB_HASH_BYTES
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::{Session, SessionError};

    #[test]
    fn session_error_predicates_classify_refusal_and_contract_violations() {
        let refused = SessionError::Refused("denied".to_owned());
        assert!(refused.is_refused());
        assert!(!refused.is_out_of_contract());

        let out = SessionError::OutOfContract("unknown frame".to_owned());
        assert!(!out.is_refused());
        assert!(out.is_out_of_contract());

        let malformed = SessionError::Malformed("missing sequence");
        assert!(!malformed.is_refused());
        assert!(!malformed.is_out_of_contract());
    }

    #[test]
    fn fresh_session_queries_and_reconnect_state_transitions() {
        let mut session = Session::new();
        assert!(!session.is_reconnecting());
        assert_eq!(session.event_count(), 0);
        assert_eq!(session.participant_count(), 0);
        assert_eq!(session.participant_name(1), None);
        assert!(!session.has_view());

        session.begin_reconnect();
        assert!(session.is_reconnecting());
        assert!(!session.diverged());
    }
}
