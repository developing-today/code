//! Replay of the membership and governance entries: expulsions and
//! admissions (#18842), governance grants, admission locks and tags
//! (#21488) and charter adoptions (#21495). Kept beside `restore` so the
//! replay loop stays a dispatcher.

use super::*;

impl WorldCore {
    /// Replay one membership or governance entry. Any other entry is a
    /// caller bug and is refused.
    pub(crate) fn restore_governance_entry(&mut self, entry: JournalEntry) -> Result<()> {
        match entry {
            JournalEntry::Expelled { subject, by, at_ms } => {
                self.restore_expulsion(subject, Expulsion { by, at_ms })
            }
            JournalEntry::Admitted { subject, .. } => self.restore_admission(&subject),
            JournalEntry::LockSet {
                domain,
                verb,
                lock,
                version,
                ..
            } => self.restore_lock_set(&domain, verb, lock, version),
            JournalEntry::LockCleared { domain, verb, .. } => {
                self.restore_lock_clear(&domain, verb)
            }
            JournalEntry::TagAdded { subject, tag, .. } => self.restore_tag_add(subject, tag),
            JournalEntry::TagRemoved { subject, tag, .. } => {
                self.restore_tag_remove(&subject, &tag)
            }
            JournalEntry::GovernanceGranted {
                participant_id,
                scopes,
                delegated_by,
            } => {
                self.validate_governance_assignment(participant_id, scopes, delegated_by)?;
                self.apply_governance_assignment(participant_id, scopes, delegated_by);
                Ok(())
            }
            JournalEntry::CharterAdopted {
                charter,
                version,
                effective_at_ms,
                ..
            } => self.restore_charter_adopted(charter, version, effective_at_ms),
            _ => anyhow::bail!("not a membership or governance journal entry"),
        }
    }
}
