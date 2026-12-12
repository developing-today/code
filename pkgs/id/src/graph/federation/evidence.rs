//! Replicate the closure of returned descriptor IDs, never the search scope.
//! The caller verifies the responder, signed answer and projected rows first.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;

use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use tempfile::NamedTempFile;

use id_core::portable_graph::{MAGIC, Objects, digest, header, inventory, query};

use crate::graph::{GraphStore, pack};

const MAX_PACK: usize = 2 << 20;
const MAX_ENCODED: usize = MAX_PACK.div_ceil(3) * 4;

fn roots(rows: &[Value]) -> Result<Vec<String>> {
    let mut ids = BTreeSet::new();
    for row in rows {
        let fields = row.as_object().context("expected an ID projection")?;
        ensure!(!fields.is_empty(), "empty ID projection");
        for value in fields.values() {
            let id = value.as_str().context("expected a projected ID")?;
            digest(id)?;
            ids.insert(id);
            ensure!(ids.len() <= 50_000, "too many result IDs");
        }
    }
    Ok(ids.into_iter().map(str::to_owned).collect())
}

// Count each content hash once, including zero-length sources. No payload
// file is read until the entire framed response is known to fit.
fn bounded_size(objects: &Objects, content: bool) -> Result<usize> {
    let mut size = header(objects, content)?.len();
    if content {
        for bytes in inventory(objects)?.into_values() {
            size = size
                .checked_add(usize::try_from(bytes)?)
                .context("pack size overflow")?;
        }
    }
    ensure!(
        size <= MAX_PACK,
        "result pack exceeds 2 MiB, narrow the query or use graph offer"
    );
    Ok(size)
}

pub(super) fn export_scoped(
    store: &GraphStore,
    rows: &[Value],
    content: bool,
    allowed: &BTreeSet<String>,
) -> Result<Value> {
    if rows.is_empty() {
        return Ok(Value::Null);
    }
    let objects = store.select(&roots(rows)?, false, false, &[])?;
    for obj in objects.values() {
        if obj["kind"] == "link" {
            ensure!(
                obj["relation"]
                    .as_str()
                    .is_some_and(|r| allowed.contains(r)),
                "pack contains an unapproved relation"
            );
        }
    }
    let expected = bounded_size(&objects, content)?;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("result.idpack");
    store.pack(&path, &objects, content)?;
    let bytes = fs::read(path)?;
    ensure!(bytes.len() == expected, "unexpected graph pack size");
    Ok(Value::String(STANDARD.encode(bytes)))
}

pub(super) fn import(
    store: &mut GraphStore,
    rows: &[Value],
    content: bool,
    evidence: &Value,
) -> Result<usize> {
    if rows.is_empty() {
        ensure!(evidence.is_null(), "unexpected pack for empty results");
        return Ok(0);
    }
    let text = evidence.as_str().context("missing result pack")?;
    ensure!(text.len() <= MAX_ENCODED, "oversized encoded result pack");
    let bytes = STANDARD.decode(text)?;
    ensure!(bytes.len() <= MAX_PACK, "oversized result pack");
    // Refuse inflated header lengths before asking the shared pack reader
    // to allocate its header buffer. Both versions use the same framing.
    let end = MAGIC.len() + 4;
    let length = bytes
        .get(MAGIC.len()..end)
        .context("truncated graph header")?;
    let declared = usize::try_from(u32::from_be_bytes(length.try_into()?))?;
    ensure!(declared <= bytes.len() - end, "truncated graph manifest");
    let (objects, full) = pack::manifest(&bytes)?;
    ensure!(full == content, "unexpected result pack mode");
    ensure!(
        bounded_size(&objects, full)? == bytes.len(),
        "invalid result pack length"
    );
    let selected = query::select(&objects, &roots(rows)?, false, false, &[])?;
    ensure!(
        selected == objects,
        "result pack includes unrequested descriptors"
    );
    let pin = pack::pin(&selected)?;
    let mut file = NamedTempFile::new()?;
    file.write_all(&bytes)?;
    file.flush()?;
    // Native unpack rechecks the pin, stages and hashes every payload, then
    // commits the descriptors and cache entries in one store transaction.
    store.unpack(file.path(), Some(&pin), full)
}

#[cfg(test)]
mod tests {
    use super::*;
    use id_core::portable_graph::{cid, file, link};
    use serde_json::json;

    fn export(store: &GraphStore, rows: &[Value], content: bool) -> Result<Value> {
        export_scoped(
            store,
            rows,
            content,
            &BTreeSet::from(["related".to_owned()]),
        )
    }

    #[test]
    fn test_link_closure_and_verified_hydration() -> Result<()> {
        // Oracle: a link requires both endpoints but no sibling file alias.
        let dir = tempfile::tempdir()?;
        let mut source = GraphStore::open(&dir.path().join("source"), 4096)?;
        let mut replica = GraphStore::open(&dir.path().join("replica"), 0)?;
        let bytes = dir.path().join("sample");
        fs::write(&bytes, b"same source")?;
        let a = source.add(&bytes, "a", &[], "text")?;
        let b = source.add(&bytes, "b", &[], "text")?;
        let sibling = source.add(&bytes, "private", &[], "text")?;
        let edge = source.insert(link(&a, "related", &b, "", false)?)?;
        let hidden = source.insert(link(&a, "other", &b, "", false)?)?;
        let nested = source.insert(link(&a, "related", &hidden, "", false)?)?;
        for full in [false, true] {
            assert!(export(&source, &[json!({"edge":nested})], full).is_err());
        }
        let rows = [json!({"edge":edge})];
        let refs = export(&source, &rows, false)?;
        let full = export(&source, &rows, true)?;
        assert!(import(&mut replica, &rows, false, &full).is_err());
        assert!(import(&mut replica, &rows, true, &refs).is_err());
        let extra = export(&source, &[json!({"edge":edge, "extra":sibling})], false)?;
        assert!(import(&mut replica, &rows, false, &extra).is_err());
        assert!(import(&mut replica, &[], false, &refs).is_err());
        assert_eq!(import(&mut replica, &[], false, &Value::Null)?, 0);

        // Oracle: a single altered payload byte must prevent every write.
        let mut corrupt = STANDARD.decode(full.as_str().context("expected pack")?)?;
        *corrupt.last_mut().context("empty pack")? ^= 1;
        let corrupt = Value::String(STANDARD.encode(corrupt));
        assert!(import(&mut replica, &rows, true, &corrupt).is_err());
        assert!(replica.snapshot()?.is_empty());
        assert_eq!(import(&mut replica, &rows, false, &refs)?, 3);
        let objects = replica.snapshot()?;
        assert!(!objects.contains_key(&sibling));
        assert_eq!(replica.missing(&objects)?, [cid(b"same source")]);
        assert_eq!(import(&mut replica, &rows, true, &full)?, 3);
        assert!(replica.missing(&objects)?.is_empty());
        assert_eq!(objects, replica.snapshot()?);
        Ok(())
    }

    #[test]
    fn test_large_reference_needs_no_local_content() -> Result<()> {
        // Oracle: the header fits, while its declared payload alone consumes
        // the entire allowance. Full export must stop before opening it.
        let dir = tempfile::tempdir()?;
        let mut db = GraphStore::open(dir.path(), 0)?;
        let id = db.insert(file(
            &cid(b"large"),
            MAX_PACK as u64,
            "large",
            &[],
            "bytes",
        )?)?;
        let rows = [json!({"file":id})];
        assert!(export(&db, &rows, false)?.is_string());
        let err = export(&db, &rows, true)
            .err()
            .context("unexpected full pack")?;
        assert!(err.to_string().contains("2 MiB"));
        Ok(())
    }
}
