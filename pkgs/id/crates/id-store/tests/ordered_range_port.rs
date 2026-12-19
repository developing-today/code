//! Two real, local backend witnesses for half-open binary ordered ranges.
//! This is not a production storage port or a process-crash durability test.

#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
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
    redb_range(read, LOWER, UPPER)
}

fn redb_range(read: &ReadTransaction, lower: &[u8], upper: &[u8]) -> Rows {
    let table = read.open_table(TABLE).unwrap();
    table.range(lower..upper).unwrap().map(|row| {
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
    sqlite_range(connection, LOWER, UPPER)
}

fn sqlite_range(connection: &Connection, lower: &[u8], upper: &[u8]) -> Rows {
    let mut statement = connection
        .prepare("SELECT key, value FROM range_witness WHERE key >= ?1 AND key < ?2 ORDER BY key")
        .unwrap();
    statement.query_map(params![lower, upper], |row| Ok((row.get(0)?, row.get(1)?)))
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

fn await_parent_stop(ready: &std::path::Path) -> ! {
    std::fs::write(ready, b"ready").unwrap();
    // The child exits even if a runner interrupts its parent.
    std::thread::sleep(std::time::Duration::from_secs(20));
    panic!("fixture parent did not stop the child");
}

#[test]
#[ignore = "subprocess entry point; run by ordered_range_recovers_after_writer_process_stop"]
fn ordered_range_fixture_writer() {
    let path = std::path::PathBuf::from(std::env::var_os("ID_RANGE_FIXTURE_DB").unwrap());
    let ready = std::path::PathBuf::from(std::env::var_os("ID_RANGE_FIXTURE_READY").unwrap());
    let commit = std::env::var("ID_RANGE_FIXTURE_COMMIT").unwrap() == "yes";
    match std::env::var("ID_RANGE_FIXTURE_BACKEND").unwrap().as_str() {
        "redb" => {
            let db = Database::open(&path).unwrap();
            let tx = db.begin_write().unwrap();
            {
                let mut table = tx.open_table(TABLE).unwrap();
                table.insert(LOWER, 9).unwrap();
                table.insert(b"ay".as_slice(), 4).unwrap();
            }
            if commit {
                tx.commit().unwrap();
            }
            await_parent_stop(&ready);
        }
        "sqlite" => {
            let mut db = Connection::open(&path).unwrap();
            let tx = db.transaction().unwrap();
            tx.execute("UPDATE range_witness SET value = 9 WHERE key = ?1", [LOWER]).unwrap();
            tx.execute("INSERT INTO range_witness VALUES (?1, 4)", [b"ay".as_slice()]).unwrap();
            if commit {
                tx.commit().unwrap();
            }
            await_parent_stop(&ready);
        }
        invalid => panic!("unexpected fixture backend {invalid}"),
    }
}

#[test]
fn ordered_range_recovers_after_writer_process_stop() {
    use std::process::Command;
    use std::time::{Duration, Instant};

    for backend in ["redb", "sqlite"] {
        for committed in [false, true] {
            let scratch = tempfile::tempdir().unwrap();
            let path = scratch.path().join("range-db");
            let ready = scratch.path().join("writer-ready");
            if backend == "redb" {
                let db = Database::create(&path).unwrap();
                let seed = db.begin_write().unwrap();
                {
                    let mut table = seed.open_table(TABLE).unwrap();
                    for (key, value) in BASE {
                        table.insert(*key, *value).unwrap();
                    }
                }
                seed.commit().unwrap();
            } else {
                let db = Connection::open(&path).unwrap();
                let mode: String = db.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0)).unwrap();
                assert_eq!(mode, "wal");
                db.execute_batch("CREATE TABLE range_witness (key BLOB PRIMARY KEY, value INTEGER NOT NULL)").unwrap();
                for (key, value) in BASE {
                    db.execute("INSERT INTO range_witness VALUES (?1, ?2)", params![*key, *value]).unwrap();
                }
            }

            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "ordered_range_fixture_writer"])
                .env("ID_RANGE_FIXTURE_DB", &path)
                .env("ID_RANGE_FIXTURE_READY", &ready)
                .env("ID_RANGE_FIXTURE_COMMIT", if committed { "yes" } else { "no" })
                .env("ID_RANGE_FIXTURE_BACKEND", backend)
                .spawn().unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            let published = loop {
                if std::fs::read(&ready).is_ok_and(|bytes| bytes == b"ready") {
                    break true;
                }
                if child.try_wait().unwrap().is_some() || Instant::now() >= until {
                    break false;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            let _ = child.kill();
            let status = child.wait().unwrap();
            assert!(published && !status.success(), "{backend}: fixture child must stop after readiness");

            let observed = if backend == "redb" {
                let db = Database::open(&path).unwrap();
                redb_rows(&db.begin_read().unwrap())
            } else {
                sqlite_rows(&Connection::open(&path).unwrap())
            };
            let want = if committed {
                expected(&[(b"a", 9), (b"a\0", 2), (b"ab", 3), (b"ay", 4)])
            } else {
                expected(&[(b"a", 1), (b"a\0", 2), (b"ab", 3)])
            };
            assert_eq!(observed, want, "{backend}: commit returned = {committed}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn generated_binary_ranges_match_a_sorted_model(
        extra in proptest::collection::vec((proptest::collection::vec(any::<u8>(), 0..5), -40i64..40), 0..24),
        left in proptest::collection::vec(any::<u8>(), 0..5),
        right in proptest::collection::vec(any::<u8>(), 0..5),
    ) {
        let mut writes = expected(BASE);
        writes.extend([(b"a".to_vec(), 19), (vec![], -1), (vec![255, 0], 20)]);
        writes.extend(extra);
        let scratch = tempfile::tempdir().unwrap();
        let redb = Database::create(scratch.path().join("range-prop.redb")).unwrap();
        let redb_tx = redb.begin_write().unwrap();
        let mut sqlite = Connection::open_in_memory().unwrap();
        sqlite.execute_batch("CREATE TABLE range_witness (key BLOB PRIMARY KEY, value INTEGER NOT NULL)").unwrap();
        let sqlite_tx = sqlite.transaction().unwrap();
        {
            let mut table = redb_tx.open_table(TABLE).unwrap();
            for (key, value) in &writes {
                table.insert(key.as_slice(), *value).unwrap();
                sqlite_tx.execute(
                    "INSERT INTO range_witness VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![key, value],
                ).unwrap();
            }
        }
        redb_tx.commit().unwrap();
        sqlite_tx.commit().unwrap();
        let snapshot = redb.begin_read().unwrap();
        let model: std::collections::BTreeMap<_, _> = writes.iter().cloned().collect();
        let (lower, upper) = if left <= right { (left, right) } else { (right, left) };
        for (lo, hi) in [
            (lower.as_slice(), upper.as_slice()),
            (b"".as_slice(), b"\xff".as_slice()),
            (b"a".as_slice(), b"b".as_slice()),
            (b"a\0".as_slice(), b"a\0".as_slice()),
        ] {
            let expected: Rows = model.iter()
                .filter(|(key, _)| key.as_slice() >= lo && key.as_slice() < hi)
                .map(|(key, value)| (key.clone(), *value))
                .collect();
            prop_assert_eq!(redb_range(&snapshot, lo, hi), expected.clone());
            prop_assert_eq!(sqlite_range(&sqlite, lo, hi), expected);
        }
    }
}
