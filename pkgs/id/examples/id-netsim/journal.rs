//! Bounded virtual journal storage for repeatable crash/reopen fixtures.
//! A commit atomically moves staged entries into the durable prefix. This
//! model neither touches disk nor predicts a particular filesystem's behavior.
//!
//! Pure native Rust crash/reopen fixture; invokes no Wasm guest ABI exports
//! (see `../roc-world/ABI.md` for Plaza Wasm32 guest ABI v1).

const MAX_RECORD_BYTES: usize = 4096;
const MAX_RECORDS: usize = 128;

#[derive(Debug, Eq, PartialEq)]
pub enum JournalError {
    InvalidLength,
    Full,
    AlreadyStaged,
    NothingStaged,
    Offline,
    WrongCommitKind,
}

enum Staged {
    Single(Vec<u8>),
    Batch(Vec<Vec<u8>>),
}

#[derive(Default)]
pub struct VirtualJournal {
    durable: Vec<Vec<u8>>,
    staged: Option<Staged>,
    offline: bool,
    torn_prefix_bytes: usize,
}

impl VirtualJournal {
    pub fn stage(&mut self, bytes: &[u8]) -> Result<(), JournalError> {
        if self.offline {
            return Err(JournalError::Offline);
        }
        if self.staged.is_some() {
            return Err(JournalError::AlreadyStaged);
        }
        if bytes.is_empty() || bytes.len() > MAX_RECORD_BYTES {
            return Err(JournalError::InvalidLength);
        }
        if self.durable.len() == MAX_RECORDS {
            return Err(JournalError::Full);
        }
        self.staged = Some(Staged::Single(bytes.to_vec()));
        Ok(())
    }

    /// Returns the zero-based durable index only after the committed append.
    pub fn commit(&mut self) -> Result<usize, JournalError> {
        if self.offline {
            return Err(JournalError::Offline);
        }
        match self.staged.take().ok_or(JournalError::NothingStaged)? {
            Staged::Single(bytes) => {
                let index = self.durable.len();
                self.durable.push(bytes);
                Ok(index)
            }
            batch @ Staged::Batch(_) => {
                self.staged = Some(batch);
                Err(JournalError::WrongCommitKind)
            }
        }
    }

    /// Validate an entire synthetic batch before retaining any of its bytes.
    pub fn stage_batch(&mut self, records: &[&[u8]]) -> Result<(), JournalError> {
        if self.offline {
            return Err(JournalError::Offline);
        }
        if self.staged.is_some() {
            return Err(JournalError::AlreadyStaged);
        }
        if records.is_empty() {
            return Err(JournalError::InvalidLength);
        }
        if records.len() > MAX_RECORDS - self.durable.len() {
            return Err(JournalError::Full);
        }
        if records
            .iter()
            .any(|record| record.is_empty() || record.len() > MAX_RECORD_BYTES)
        {
            return Err(JournalError::InvalidLength);
        }
        self.staged = Some(Staged::Batch(
            records.iter().map(|record| record.to_vec()).collect(),
        ));
        Ok(())
    }

    /// Commit the staged batch as one virtual operation and return the
    /// half-open range of durable indices. A single-record stage stays intact.
    pub fn commit_batch(&mut self) -> Result<std::ops::Range<usize>, JournalError> {
        if self.offline {
            return Err(JournalError::Offline);
        }
        match self.staged.take().ok_or(JournalError::NothingStaged)? {
            Staged::Batch(records) => {
                let start = self.durable.len();
                self.durable.extend(records);
                Ok(start..self.durable.len())
            }
            single @ Staged::Single(_) => {
                self.staged = Some(single);
                Err(JournalError::WrongCommitKind)
            }
        }
    }

    pub fn crash(&mut self) {
        self.staged = None;
        self.offline = true;
    }

    /// Model a crash after only a proper prefix of a staged single record
    /// reached backing storage. No durable record or append index is produced.
    /// The prefix length is synthetic evidence; this does not model a disk.
    pub fn crash_during_single_append(&mut self, written: usize) -> Result<(), JournalError> {
        if self.offline {
            return Err(JournalError::Offline);
        }
        let record = match self.staged.as_ref() {
            None => return Err(JournalError::NothingStaged),
            Some(Staged::Batch(_)) => return Err(JournalError::WrongCommitKind),
            Some(Staged::Single(record)) => record,
        };
        if written == 0 || written >= record.len() {
            return Err(JournalError::InvalidLength);
        }
        self.torn_prefix_bytes = written;
        self.crash();
        Ok(())
    }

    pub fn reopen(&mut self) {
        let _ = self.reopen_with_repair();
    }

    /// Reopen at the durable prefix and report discarded partial bytes once.
    pub fn reopen_with_repair(&mut self) -> usize {
        self.offline = false;
        std::mem::take(&mut self.torn_prefix_bytes)
    }

    pub fn committed(&self) -> Result<&[Vec<u8>], JournalError> {
        if self.offline {
            return Err(JournalError::Offline);
        }
        Ok(&self.durable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crash_hides_uncommitted_bytes_and_preserves_an_independent_peer() {
        let mut local = VirtualJournal::default();
        let mut other = VirtualJournal::default();
        local.stage(b"first").unwrap();
        assert_eq!(local.commit(), Ok(0));
        local.stage(b"unfinished").unwrap();
        other.stage(b"other peer").unwrap();
        assert_eq!(local.committed().unwrap(), &[b"first".to_vec()]);
        local.crash();
        local.crash();
        assert_eq!(local.committed(), Err(JournalError::Offline));
        assert_eq!(local.stage(b"offline"), Err(JournalError::Offline));
        assert_eq!(local.commit(), Err(JournalError::Offline));
        assert_eq!(other.commit(), Ok(0));

        local.reopen();
        assert_eq!(local.commit(), Err(JournalError::NothingStaged));
        assert_eq!(local.committed().unwrap(), &[b"first".to_vec()]);
        local.stage(b"replacement").unwrap();
        assert_eq!(local.commit(), Ok(1));
        local.crash();
        local.reopen();
        assert_eq!(
            local.committed().unwrap(),
            &[b"first".to_vec(), b"replacement".to_vec()]
        );
        assert_eq!(other.committed().unwrap(), &[b"other peer".to_vec()]);
    }

    #[test]
    fn reopening_discards_the_partial_tail_without_advancing_the_record_index() {
        let mut journal = VirtualJournal::default();
        journal.stage(b"durable").unwrap();
        assert_eq!(journal.commit(), Ok(0));
        journal.stage(b"pending").unwrap();
        assert_eq!(journal.crash_during_single_append(3), Ok(()));
        assert_eq!(journal.committed(), Err(JournalError::Offline));
        assert_eq!(journal.commit(), Err(JournalError::Offline));
        journal.crash();
        assert_eq!(journal.reopen_with_repair(), 3);
        assert_eq!(journal.reopen_with_repair(), 0);
        assert_eq!(journal.committed().unwrap(), &[b"durable".to_vec()]);
        assert_eq!(journal.commit(), Err(JournalError::NothingStaged));
        journal.stage(b"retry").unwrap();
        assert_eq!(journal.commit(), Ok(1));
        assert_eq!(
            journal.committed().unwrap(),
            &[b"durable".to_vec(), b"retry".to_vec()]
        );
    }

    #[test]
    fn invalid_torn_prefix_or_batch_leaves_the_stage_intact() {
        let mut journal = VirtualJournal::default();
        assert_eq!(
            journal.crash_during_single_append(1),
            Err(JournalError::NothingStaged)
        );
        journal.stage(b"pair").unwrap();
        assert_eq!(
            journal.crash_during_single_append(0),
            Err(JournalError::InvalidLength)
        );
        assert_eq!(
            journal.crash_during_single_append(4),
            Err(JournalError::InvalidLength)
        );
        assert_eq!(journal.commit(), Ok(0));
        journal.stage_batch(&[b"next", b"last"]).unwrap();
        assert_eq!(
            journal.crash_during_single_append(1),
            Err(JournalError::WrongCommitKind)
        );
        assert_eq!(journal.commit_batch(), Ok(1..3));
        journal.crash();
        assert_eq!(journal.reopen_with_repair(), 0);
    }

    #[test]
    fn batch_is_invisible_until_atomic_commit_and_dropped_on_crash() {
        let mut journal = VirtualJournal::default();
        journal.stage(b"baseline").unwrap();
        assert_eq!(journal.commit_batch(), Err(JournalError::WrongCommitKind));
        assert_eq!(journal.commit(), Ok(0));

        let batch: &[&[u8]] = &[b"one", b"two"];
        journal.stage_batch(batch).unwrap();
        assert_eq!(journal.commit(), Err(JournalError::WrongCommitKind));
        assert_eq!(journal.committed().unwrap(), &[b"baseline".to_vec()]);
        journal.crash();
        assert_eq!(journal.commit_batch(), Err(JournalError::Offline));
        journal.reopen();
        assert_eq!(journal.commit_batch(), Err(JournalError::NothingStaged));
        assert_eq!(journal.committed().unwrap(), &[b"baseline".to_vec()]);

        journal.stage_batch(batch).unwrap();
        assert_eq!(journal.commit_batch(), Ok(1..3));
        journal.crash();
        journal.reopen();
        assert_eq!(
            journal.committed().unwrap(),
            &[b"baseline".to_vec(), b"one".to_vec(), b"two".to_vec()]
        );
    }

    #[test]
    fn batch_rejects_invalid_records_and_overflow_without_partial_append() {
        let mut journal = VirtualJournal::default();
        assert_eq!(
            journal.stage_batch(&[b"valid", b""]),
            Err(JournalError::InvalidLength)
        );
        assert_eq!(journal.commit_batch(), Err(JournalError::NothingStaged));
        for i in 0..MAX_RECORDS - 1 {
            journal.stage(&[i as u8]).unwrap();
            assert_eq!(journal.commit(), Ok(i));
        }
        assert_eq!(
            journal.stage_batch(&[b"one", b"too many"]),
            Err(JournalError::Full)
        );
        assert_eq!(journal.committed().unwrap().len(), MAX_RECORDS - 1);
        journal.stage_batch(&[b"last"]).unwrap();
        assert_eq!(journal.commit_batch(), Ok(MAX_RECORDS - 1..MAX_RECORDS));
    }

    #[test]
    fn bounds_refuse_without_replacing_a_valid_stage_or_durable_prefix() {
        let mut journal = VirtualJournal::default();
        assert_eq!(journal.stage(&[]), Err(JournalError::InvalidLength));
        assert_eq!(
            journal.stage(&[0; MAX_RECORD_BYTES + 1]),
            Err(JournalError::InvalidLength)
        );
        journal.stage(&[42; MAX_RECORD_BYTES]).unwrap();
        assert_eq!(journal.stage(b"another"), Err(JournalError::AlreadyStaged));
        assert_eq!(journal.commit(), Ok(0));
        for i in 1..MAX_RECORDS {
            journal.stage(&[i as u8]).unwrap();
            assert_eq!(journal.commit(), Ok(i));
        }
        assert_eq!(journal.stage(b"overflow"), Err(JournalError::Full));
        assert_eq!(journal.commit(), Err(JournalError::NothingStaged));
        journal.crash();
        journal.reopen();
        let records = journal.committed().unwrap();
        assert_eq!(records.len(), MAX_RECORDS);
        assert_eq!(records[0], vec![42; MAX_RECORD_BYTES]);
        assert_eq!(records[MAX_RECORDS - 1], vec![(MAX_RECORDS - 1) as u8]);
    }
}
