//! Serving fixtures for the tier-local hydration and keyword paths (#34290).

use std::path::Path;

use atlas_core::shards::{Tier, content_store_name, keyword_store_name};
use rusqlite::Connection;

/// Copy only the selected chunks, their parent rows and their FTS entries.
/// The scan shards still hold the vectors. No content store carries vectors
/// or FTS, and no tier receives another tier's rows.
pub fn write_tier(db: &Path, dir: &Path, tier: Tier, ids: &[i64]) {
    let content = dir.join(format!("{}.db", content_store_name(tier)));
    let keyword = dir.join(format!("{}.db", keyword_store_name(tier)));
    let con = Connection::open(&content).expect("open content fixture");
    con.execute("ATTACH DATABASE ?1 AS fixture", [db.to_str().unwrap()])
        .expect("attach fixture corpus");
    con.execute_batch("CREATE TEMP TABLE selected (id INTEGER PRIMARY KEY);")
        .unwrap();
    for id in ids {
        con.execute("INSERT INTO selected VALUES (?1)", [id])
            .unwrap();
    }
    con.execute_batch(
        "CREATE TABLE chunks AS
             SELECT * FROM fixture.chunks WHERE id IN (SELECT id FROM selected);
         CREATE TABLE messages AS
             SELECT * FROM fixture.messages WHERE id IN (SELECT message_id FROM chunks);
         CREATE TABLE sessions AS
             SELECT * FROM fixture.sessions WHERE id IN (SELECT session_id FROM messages);
         CREATE TABLE session_labels AS
             SELECT * FROM fixture.session_labels WHERE session_id IN (SELECT id FROM sessions);",
    )
    .expect("populate content fixture");
    let count: i64 = con
        .query_row("SELECT count(*) FROM chunks", [], |row| row.get(0))
        .unwrap();
    let expected = i64::try_from(ids.len()).expect("bounded test fixture");
    assert_eq!(count, expected, "fixture missing a planted chunk");
    drop(con);

    std::fs::copy(content, &keyword).expect("seed keyword fixture");
    Connection::open(keyword)
        .unwrap()
        .execute_batch(
            "CREATE VIRTUAL TABLE chunks_fts USING fts5(text, content='chunks', content_rowid='id');
             INSERT INTO chunks_fts(chunks_fts) VALUES ('rebuild');",
        )
        .expect("index tier keywords");
}
