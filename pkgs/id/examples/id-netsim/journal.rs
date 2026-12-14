//! Bounded virtual journal storage for repeatable crash/reopen fixtures.
//! A commit atomically moves one staged entry into the durable prefix. This
//! model neither touches disk nor predicts a particular filesystem's behavior.

const MAX_RECORD_BYTES: usize = 4096;
const MAX_RECORDS: usize = 128;

#[derive(Debug, Eq, PartialEq)]
pub enum JournalError {
    InvalidLength,
    Full,
    AlreadyStaged,
    NothingStaged,
    Offline,
}

#[derive(Default)]
pub struct VirtualJournal {
    durable: Vec<Vec<u8>>,
    staged: Option<Vec<u8>>,
    offline: bool,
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
        self.staged = Some(bytes.to_vec());
        Ok(())
    }

    /// Returns the zero-based durable index only after the committed append.
    pub fn commit(&mut self) -> Result<usize, JournalError> {
        if self.offline {
            return Err(JournalError::Offline);
        }
        let bytes = self.staged.take().ok_or(JournalError::NothingStaged)?;
        let index = self.durable.len();
        self.durable.push(bytes);
        Ok(index)
    }

    pub fn crash(&mut self) {
        self.staged = None;
        self.offline = true;
    }

    pub fn reopen(&mut self) {
        self.offline = false;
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
