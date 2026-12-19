//! Two real, local backend witnesses for half-open binary ordered ranges.
//! This is not a production storage port or a process-crash durability test.

#![allow(clippy::unwrap_used)]

use redb::{Database, ReadTransaction, ReadableDatabase, ReadableTable, TableDefinition};
use rusqlite::{Connection, params};

const TABLE: TableDefinition<&[u8], i64> = TableDefinition::new("range_witness");
const BASE: &[(&[u8], i64)] = &[(b"ab", 3), (b"b", 5), (b"a", 1), (b"a\0", 2), (b"\xff", 6)];
const LOWER: &[u8] = b"a";
const UPPER: &[u8] = b"b";
type Rows = Vec<(Vec<u8>, i64)>;

fn expected(rows: &[(&[u8], i64)]) -> Rows {
    rows.iter().map(|(key, value)| (key.to_vec(), *value)).collect()
}

fn assert_range_history(before: Rows, snapshot: Rows, fresh: Rows, reopened: Rows) {
    let initial = expected(&[(b"a", 1), (b"a\0", 2), (b"ab", 3)]);
    let committed = expected(&[(b"a", 9), (b"a\0", 2), (b"ab", 3), (b"ay", 4)]);
    assert_eq!(before, initial, "range is byte-ordered and excludes the upper bound");
    assert_eq!(snapshot, initial, "an existing snapshot must not see a later commit");
    assert_eq!(fresh, committed, "a new reader must see the whole commit");
    assert_eq!(reopened, committed, "aborted insertion and update must not survive reopen");
}

fn redb_rows(read: &ReadTransaction) -> Rows {
    let table = read.open_table(TABLE).unwrap();
    table.range(LOWER..UPPER).unwrap().map(|row| {
        let (key, value) = row.unwrap();
        (key.value().to_vec(), value.value())
    }).collect()
}

#[test]
fn redb_ordered_range_preserves_snapshot_and_abort() {
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join("range.redb");
    let db = Database::create(&path).unwrap();
    let seed = db.begin_write().unwrap();
    {
        let mut table = seed.open_table(TABLE).unwrap();
        for (key, value) in BASE {
            table.insert(*key, *value).unwrap();
        }
    }
    seed.commit().unwrap();
    let reader = db.begin_read().unwrap();
    let before = redb_rows(&reader);

    let commit = db.begin_write().unwrap();
    {
        let mut table = commit.open_table(TABLE).unwrap();
        table.insert(LOWER, 9).unwrap();
        table.insert(b"ay".as_slice(), 4).unwrap();
    }
    commit.commit().unwrap();
    let snapshot = redb_rows(&reader);
    let fresh = redb_rows(&db.begin_read().unwrap());

    let abort = db.begin_write().unwrap();
    {
        let mut table = abort.open_table(TABLE).unwrap();
        table.insert(LOWER, 99).unwrap();
        table.insert(b"ax".as_slice(), 78).unwrap();
    }
    abort.abort().unwrap();
    drop(reader);
    drop(db);
    let reopened = Database::open(&path).unwrap();
    assert_range_history(before, snapshot, fresh, redb_rows(&reopened.begin_read().unwrap()));
}

fn sqlite_rows(connection: &Connection) -> Rows {
    let mut statement = connection
        .prepare("SELECT key, value FROM range_witness WHERE key >= ?1 AND key < ?2 ORDER BY key")
        .unwrap();
    statement.query_map(params![LOWER, UPPER], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap().collect::<Result<_, _>>().unwrap()
}

#[test]
fn sqlite_ordered_range_preserves_snapshot_and_abort() {
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join("range.sqlite");
    let mut writer = Connection::open(&path).unwrap();
    let mode: String = writer.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0)).unwrap();
    assert_eq!(mode, "wal");
    writer.execute_batch("CREATE TABLE range_witness (key BLOB PRIMARY KEY, value INTEGER NOT NULL)")
        .unwrap();
    let seed = writer.transaction().unwrap();
    for (key, value) in BASE {
        seed.execute("INSERT INTO range_witness VALUES (?1, ?2)", params![*key, *value]).unwrap();
    }
    seed.commit().unwrap();
    let mut reader = Connection::open(&path).unwrap();
    let read = reader.transaction().unwrap();
    let before = sqlite_rows(&read);

    let commit = writer.transaction().unwrap();
    commit.execute("UPDATE range_witness SET value = 9 WHERE key = ?1", [LOWER]).unwrap();
    commit.execute("INSERT INTO range_witness VALUES (?1, 4)", [b"ay".as_slice()]).unwrap();
    commit.commit().unwrap();
    let snapshot = sqlite_rows(&read);
    let fresh = sqlite_rows(&writer);

    let abort = writer.transaction().unwrap();
    abort.execute("UPDATE range_witness SET value = 99 WHERE key = ?1", [LOWER]).unwrap();
    abort.execute("INSERT INTO range_witness VALUES (?1, 78)", [b"ax".as_slice()]).unwrap();
    abort.rollback().unwrap();
    read.commit().unwrap();
    drop(reader);
    drop(writer);
    let reopened = Connection::open(&path).unwrap();
    assert_range_history(before, snapshot, fresh, sqlite_rows(&reopened));
}
