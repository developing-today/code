#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use id_store::event_rows::{EventWriteTransaction, RowRead, RowWrite, with_write_transaction};
use id_store::store_traits::StoreError;

#[derive(Default)]
struct State {
    committed: bool,
    aborted: bool,
}

struct MockTxn {
    state: Arc<Mutex<State>>,
}

impl RowRead for MockTxn {
    fn get(&mut self, _table: &'static str, _key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }

    fn multi_values(
        &mut self,
        _table: &'static str,
        _key: &[u8],
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        Ok(Vec::new())
    }

    fn scan_page(
        &mut self,
        _table: &'static str,
        _after_key: Option<&[u8]>,
        _limit: usize,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, StoreError> {
        Ok(Vec::new())
    }
}

impl RowWrite for MockTxn {
    fn put(&mut self, _table: &'static str, _key: &[u8], _value: &[u8]) -> Result<(), StoreError> {
        Ok(())
    }

    fn multi_put(
        &mut self,
        _table: &'static str,
        _key: &[u8],
        _value: &[u8],
    ) -> Result<(), StoreError> {
        Ok(())
    }

    fn remove(&mut self, _table: &'static str, _key: &[u8]) -> Result<(), StoreError> {
        Ok(())
    }

    fn multi_remove(
        &mut self,
        _table: &'static str,
        _key: &[u8],
        _value: &[u8],
    ) -> Result<(), StoreError> {
        Ok(())
    }
}

impl EventWriteTransaction for MockTxn {
    fn commit(self) -> Result<(), StoreError> {
        self.state.lock().unwrap().committed = true;
        Ok(())
    }

    fn abort(self) -> Result<(), StoreError> {
        self.state.lock().unwrap().aborted = true;
        Ok(())
    }
}

#[test]
fn with_write_transaction_commits_when_changed_and_aborts_when_unchanged() {
    let s1 = Arc::new(Mutex::new(State::default()));
    let (val, changed) =
        with_write_transaction(MockTxn { state: Arc::clone(&s1) }, |_tx| Ok((42u32, true)))
            .unwrap();
    assert_eq!(val, 42);
    assert!(changed);
    assert!(s1.lock().unwrap().committed);
    assert!(!s1.lock().unwrap().aborted);

    let s2 = Arc::new(Mutex::new(State::default()));
    let (val2, changed2) =
        with_write_transaction(MockTxn { state: Arc::clone(&s2) }, |_tx| Ok((7u32, false)))
            .unwrap();
    assert_eq!(val2, 7);
    assert!(!changed2);
    assert!(!s2.lock().unwrap().committed);
    assert!(s2.lock().unwrap().aborted);
}
