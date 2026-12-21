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

// A verified signature proves who sent the rows, not the rows' truth.
// Where the projection exposes an edge, the pack lets us check its type,
// relation, orientation and any known endpoints without trusting that claim.
fn check_links(request: &Value, rows: &[Value], objects: &Objects) -> Result<()> {
    for hop in request["match"].as_array().context("missing match")? {
        let edge = hop["edge"].as_str().context("missing edge")?;
        let from = hop["from"].as_str().context("missing from")?;
        let to = hop["to"].as_str().context("missing to")?;
        let direction = hop["direction"].as_str().unwrap_or("out");
        for row in rows {
            let Some(id) = row[edge].as_str() else {
                continue;
            };
            let obj = objects.get(id).context("projected edge missing")?;
            ensure!(
                obj["kind"] == "link" && obj["relation"] == hop["relation"],
                "projected edge contradicts relation"
            );
            let shared = obj["undirected"] == true;
            let matches = |var: &str, field: &str| {
                row.get(var)
                    .or_else(|| request["bind"].get(var))
                    .is_none_or(|v| v == &obj[field])
            };
            let forward = matches(from, "from") && matches(to, "to");
            let reverse = matches(to, "from") && matches(from, "to");
            ensure!(
                match direction {
                    "out" => !shared && forward,
                    "in" => !shared && reverse,
                    "either" => forward || reverse,
                    "undirected" => shared && (forward || reverse),
                    _ => false,
                },
                "projected edge contradicts direction or endpoints"
            );
        }
    }
    Ok(())
}

/// Structurally checked descriptor evidence. The bytes are still unhydrated;
/// this check does not prove source authorization, a causal cut, or ranking.
struct InspectedPack {
    descriptors: Objects,
    bytes: Vec<u8>,
    full: bool,
}

fn inspect_pack(
    request: &Value,
    rows: &[Value],
    content: bool,
    evidence: &Value,
) -> Result<Option<InspectedPack>> {
    if rows.is_empty() {
        ensure!(evidence.is_null(), "unexpected pack for empty results");
        return Ok(None);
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
    check_links(request, rows, &selected)?;
    Ok(Some(InspectedPack {
        descriptors: selected,
        bytes,
        full,
    }))
}

pub(super) fn import(
    request: &Value,
    store: &mut GraphStore,
    rows: &[Value],
    content: bool,
    evidence: &Value,
) -> Result<usize> {
    let Some(InspectedPack {
        descriptors,
        bytes,
        full,
    }) = inspect_pack(request, rows, content, evidence)?
    else {
        return Ok(0);
    };
    let pin = pack::pin(&descriptors)?;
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
        let request = crate::graph::syntax::parse("MATCH (a)-[edge:related]->(b) RETURN edge")?;
        let refs = export(&source, &rows, false)?;
        let wrong = crate::graph::syntax::parse("MATCH (a)-[edge:other]->(b) RETURN edge")?;
        assert!(import(&wrong, &mut replica, &rows, false, &refs).is_err());
        let wrong = crate::graph::syntax::parse("MATCH (a)-[edge:related]->(b) RETURN edge,a,b")?;
        let flipped = [json!({"a":b,"b":a,"edge":edge})];
        assert!(import(&wrong, &mut replica, &flipped, false, &refs).is_err());
        assert!(replica.snapshot()?.is_empty());
        let full = export(&source, &rows, true)?;
        assert!(import(&request, &mut replica, &rows, false, &full).is_err());
        assert!(import(&request, &mut replica, &rows, true, &refs).is_err());
        let extra = export(&source, &[json!({"edge":edge, "extra":sibling})], false)?;
        assert!(import(&request, &mut replica, &rows, false, &extra).is_err());
        assert!(import(&request, &mut replica, &[], false, &refs).is_err());
        assert_eq!(import(&request, &mut replica, &[], false, &Value::Null)?, 0);

        // Oracle: a single altered payload byte must prevent every write.
        let mut corrupt = STANDARD.decode(full.as_str().context("expected pack")?)?;
        *corrupt.last_mut().context("empty pack")? ^= 1;
        let corrupt = Value::String(STANDARD.encode(corrupt));
        assert!(import(&request, &mut replica, &rows, true, &corrupt).is_err());
        assert!(replica.snapshot()?.is_empty());
        assert_eq!(import(&request, &mut replica, &rows, false, &refs)?, 3);
        let objects = replica.snapshot()?;
        assert!(!objects.contains_key(&sibling));
        assert_eq!(replica.missing(&objects)?, [cid(b"same source")]);
        assert_eq!(import(&request, &mut replica, &rows, true, &full)?, 3);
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

    #[test]
    fn offline_citation_inspection_needs_no_source_store_or_payload() -> Result<()> {
        let (request, rows, evidence, first, second, edge, neighbor) = {
            let source_dir = tempfile::tempdir()?;
            let mut source = GraphStore::open(&source_dir.path().join("source"), 0)?;
            let first = source.insert(file(&cid(b"first"), 5, "first", &[], "text")?)?;
            let second = source.insert(file(&cid(b"second"), 6, "second", &[], "text")?)?;
            let neighbor = source.insert(file(&cid(b"near"), 4, "not selected", &[], "text")?)?;
            let edge = source.insert(link(&first, "related", &second, "", false)?)?;
            let request =
                crate::graph::syntax::parse("MATCH (a)-[edge:related]->(b) RETURN a,b,edge")?;
            let rows = [json!({"a":first,"b":second,"edge":edge})];
            let evidence = export(&source, &rows, false)?;
            (request, rows, evidence, first, second, edge, neighbor)
        };
        let pack = inspect_pack(&request, &rows, false, &evidence)?.context("missing citation")?;
        assert!(!pack.full);
        assert_eq!(pack.descriptors.len(), 3);
        assert!(pack.descriptors.contains_key(&first));
        assert!(pack.descriptors.contains_key(&second));
        assert!(!pack.descriptors.contains_key(&neighbor));
        let citation = pack
            .descriptors
            .get(&edge)
            .context("missing cited relation")?;
        assert_eq!(citation["relation"], "related");
        assert_eq!(citation["from"].as_str(), Some(first.as_str()));
        assert_eq!(citation["to"].as_str(), Some(second.as_str()));
        assert!(inspect_pack(&request, &[], false, &Value::Null)?.is_none());
        Ok(())
    }

    #[test]
    fn offline_citation_agrees_after_source_and_edge_bound_queries() -> Result<()> {
        let (checks, expected_ids, unrelated) = {
            let directory = tempfile::tempdir()?;
            let mut source = GraphStore::open(directory.path(), 0)?;
            let origin = source.insert(file(&cid(b"origin"), 6, "origin", &[], "text")?)?;
            let target = source.insert(file(&cid(b"target"), 6, "target", &[], "text")?)?;
            let unrelated = source.insert(file(&cid(b"other"), 5, "unrelated", &[], "text")?)?;
            let isolated = source.insert(file(&cid(b"isolated"), 8, "isolated", &[], "text")?)?;
            let citation = source.insert(link(&origin, "related", &target, "", false)?)?;
            let competing = source.insert(link(&unrelated, "related", &target, "", false)?)?;
            let mut checks = Vec::new();
            for binding in [
                json!({"a":origin}),
                json!({"edge":citation}),
                json!({"a":isolated}),
            ] {
                let request = json!({
                    "match": [{"from":"a","edge":"edge","to":"b","relation":"related"}],
                    "bind": binding,
                    "return": ["a","b","edge"]
                });
                let rows = source.query(&request)?;
                let rows = rows.as_array().context("expected ID projection")?.clone();
                let evidence = export(&source, &rows, false)?;
                checks.push((request, rows, evidence));
            }
            (
                checks,
                [origin, target, citation],
                [unrelated, isolated, competing],
            )
        };

        // The database has been dropped. Inspect only the exported
        // descriptors and projected rows from both actual queries.
        let mut packs = Vec::new();
        for (index, (request, rows, evidence)) in checks.into_iter().enumerate() {
            let checked = inspect_pack(&request, &rows, false, &evidence)?;
            if index == 2 {
                assert!(rows.is_empty());
                assert!(evidence.is_null());
                assert!(checked.is_none());
            } else {
                assert_eq!(
                    rows,
                    [json!({"a":expected_ids[0],"b":expected_ids[1],"edge":expected_ids[2]})]
                );
                let pack = checked.context("missing citation evidence")?;
                assert!(!pack.full);
                assert_eq!(pack.descriptors.len(), expected_ids.len());
                assert!(
                    expected_ids
                        .iter()
                        .all(|id| pack.descriptors.contains_key(id))
                );
                assert!(
                    unrelated
                        .iter()
                        .all(|id| !pack.descriptors.contains_key(id))
                );
                packs.push(pack.descriptors);
            }
        }
        assert_eq!(packs.len(), 2);
        assert_eq!(packs[0], packs[1]);
        Ok(())
    }
}
