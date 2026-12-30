//! Shared Study Cards state for the optional Slint presenter.
//! ABI reference: drives an in-process Wasm guest via `id_roc_web_guest::Guest`
//! (`../../roc-web-wasm/ABI.md`, `../../roc-web-wasm/platform.roc`, 14 `web_*`
//! exports + linear `memory`, `web_abi_version() -> 1`; peer to
//! `../../roc-world/ABI.md`).
use anyhow::{Context, Result, ensure};
use id_roc_web_guest::Guest;
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Next,
    Reveal,
    Miss,
    Remember,
    Day,
    CopyDeck,
    CopyProgress,
}

/// One in-process Wasm guest and its latest owned records document.
pub struct Study {
    guest: Guest,
    record: Value,
    revision: u64,
    stopped: bool,
    notice: String,
}

impl Study {
    /// Load the same guest, deck and optional private progress as the other presenters.
    pub fn open(wasm: &[u8], deck: &str, progress: Option<&str>) -> Result<Self> {
        let mut guest = Guest::new(wasm)?;
        ensure!(
            guest.records()?["app_id"] == "study",
            "expected a Study Cards guest"
        );
        guest.update(&format!("import {}", deck.trim()))?;
        let mut record = guest.records()?;
        ensure!(
            record["last_msg"]
                .as_str()
                .unwrap_or("")
                .starts_with("IMPORTED"),
            "invalid deck: {}",
            record["last_msg"]
        );
        ensure!(
            record["cards"].as_u64().unwrap_or(0) > 0,
            "choose a nonempty deck"
        );
        if let Some(progress) = progress {
            guest.update(&format!("restore {}", progress.trim()))?;
            record = guest.records()?;
            ensure!(
                record["last_msg"]
                    .as_str()
                    .unwrap_or("")
                    .starts_with("RESTORED"),
                "invalid progress: {}",
                record["last_msg"]
            );
        }
        Ok(Self {
            guest,
            record,
            revision: 0,
            stopped: false,
            notice: String::new(),
        })
    }

    pub fn record(&self) -> &Value {
        &self.record
    }

    pub fn field(&self, name: &str) -> &str {
        self.record[name].as_str().unwrap_or_default()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// True only for callbacks produced from the currently rendered state.
    pub fn accepts_view_revision(current: u64, event: u64) -> bool {
        current == event
    }

    pub fn stopped(&self) -> bool {
        self.stopped
    }

    pub fn notice(&self) -> &str {
        &self.notice
    }

    pub fn set_notice(&mut self, notice: impl Into<String>) {
        self.notice = notice.into();
    }

    pub fn can_reveal(&self) -> bool {
        !self.stopped && !self.field("front").is_empty()
    }

    pub fn can_grade(&self) -> bool {
        let day = self.record["day"].as_u64().unwrap_or_default();
        self.can_reveal()
            && self.record["revealed"] == true
            && self.record["due_day"]
                .as_u64()
                .is_some_and(|due| due <= day)
    }

    pub fn can_next(&self) -> bool {
        !self.stopped && self.record["due_today"].as_u64().unwrap_or_default() > 0
    }

    pub fn can_advance_day(&self) -> bool {
        !self.stopped && self.record["day"].as_u64().unwrap_or_default() < 365_000
    }

    /// Apply one UI action. A stale revision is an obsolete callback from a
    /// prior view and is ignored; grading is also gated by the guest record.
    /// Copy actions return their serialized payload without mutating the guest.
    pub fn dispatch(&mut self, action: Action, view_revision: u64) -> Result<Option<String>> {
        if self.stopped
            || !Self::accepts_view_revision(self.revision, view_revision)
            || !self.enabled(action)
        {
            return Ok(None);
        }
        self.notice.clear();
        let command = match action {
            Action::Next => "next".to_owned(),
            Action::Reveal => "show".to_owned(),
            Action::Miss => "miss".to_owned(),
            Action::Remember => "remember".to_owned(),
            Action::Day => format!(
                "day {}",
                self.record["day"].as_u64().unwrap_or_default() + 1
            ),
            Action::CopyDeck => return Ok(Some(self.field("deck_export").to_owned())),
            Action::CopyProgress => return Ok(Some(self.field("progress_export").to_owned())),
        };
        let update = self
            .guest
            .update(&command)
            .and_then(|()| self.guest.records());
        match update {
            Ok(record) => {
                self.record = record;
                self.revision += 1;
                Ok(None)
            }
            Err(error) => {
                self.stopped = true;
                Err(error).context("Study Cards guest stopped")
            }
        }
    }

    /// Read the guest's current view. This is observational and must not grade.
    pub fn view(&mut self) -> Result<String> {
        self.guest.view()
    }

    fn enabled(&self, action: Action) -> bool {
        match action {
            Action::Next => self.can_next(),
            Action::Reveal => self.can_reveal(),
            Action::Miss | Action::Remember => self.can_grade(),
            Action::Day => self.can_advance_day(),
            Action::CopyDeck | Action::CopyProgress => !self.stopped,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Study;

    #[test]
    fn stale_view_callbacks_are_rejected_by_revision_oracle() {
        // The oracle is exact generation equality: once an action updates the
        // rendered revision, a duplicate callback from the old view is ignored.
        assert!(Study::accepts_view_revision(4, 4));
        assert!(!Study::accepts_view_revision(5, 4));
        assert!(!Study::accepts_view_revision(4, 5));
    }
}
