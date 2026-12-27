//! Portable ID graph descriptors and graph-pack bytes, without storage or network access.
//!
//! This module deliberately uses the `portable_graph.rs` +
//! `portable_graph/` layout (the current Rust idiom for a module with
//! submodules) rather than moving the file to
//! `portable_graph/mod.rs`: the rename is pure churn across every
//! path reference and gains no clarity.
#![allow(clippy::self_named_module_files)]
//!
//! IDs are ordinary raw content IDs of canonical UTF-8 JSON. A file's bytes
//! have a separate ID, so moving them between inline and bucket storage
//! changes neither its descriptor nor any link referring to it.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::content_id::raw_content_id;

mod expr;
pub mod names;
pub mod path;
pub mod plan;
pub mod query;
pub mod syntax;
mod view;

/// Descriptors indexed by the content ID of their canonical JSON.
pub type Objects = BTreeMap<String, Value>;

/// Canonical profile prefix for both descriptors and payloads.
pub const PREFIX: &str = "content/raw-blake3-256.";
/// File and directed-link pack signature.
pub const MAGIC: &[u8] = b"id.graph-pack/v1\n";
/// Pack signature when assertions or shared undirected links are present.
pub const MAGIC_V2: &[u8] = b"id.graph-pack/v2\n";
/// Maximum encoded manifest length, excluding the signature and length field.
pub const MAX_HEADER: usize = 8 << 20;
/// Maximum file size in bytes: the largest integer every implementation reads
/// exactly (JavaScript's `Number.MAX_SAFE_INTEGER`).
///
/// A reference can describe a
/// file of any such size; a full pack still carries at most [`MAX_PACK`].
pub const MAX_PAYLOAD: u64 = (1 << 53) - 1;
/// Maximum total bytes of distinct payloads in a full pack.
pub const MAX_PACK: u64 = 4 << 30;

/// Encode the descriptor JSON domain with sorted keys, including nested maps.
pub fn canonical(value: &Value) -> Result<Vec<u8>> {
    // Feature unification may enable serde_json's preserve_order in some hosts.
    let mut sorted = value.clone();
    sorted.sort_all_objects();
    Ok(serde_json::to_vec(&sorted)?)
}

/// Content address of the exact supplied bytes using ID's native profile.
#[must_use]
pub fn cid(bytes: &[u8]) -> String {
    raw_content_id(bytes).to_string()
}

/// Extract the lower-case hex digest, refusing legacy and alternate profiles.
pub fn digest(id: &str) -> Result<&str> {
    id.strip_prefix(PREFIX)
        .filter(|hex| {
            hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
        .context("expected a canonical raw BLAKE3 ID")
}

fn label(text: &str, limit: usize, exact: bool) -> Result<()> {
    // Python str.strip also treats the four ASCII separators as whitespace.
    let trimmed = text.trim_matches(|c: char| c.is_whitespace() || ('\x1c'..='\x1f').contains(&c));
    ensure!(
        text.len() <= limit && !trimmed.is_empty() && (!exact || trimmed == text),
        "invalid or oversized graph label"
    );
    Ok(())
}

fn text<'a>(obj: &'a Value, key: &str) -> Result<&'a str> {
    obj[key]
        .as_str()
        .with_context(|| format!("expected a string for {key}"))
}

fn check_file(obj: &Value) -> Result<()> {
    digest(text(obj, "hash")?)?;
    ensure!(
        obj["size"].as_u64().is_some_and(|n| n <= MAX_PAYLOAD),
        "bad file size"
    );
    ensure!(
        matches!(text(obj, "format")?, "bytes" | "text" | "json" | "record"),
        "unknown file format"
    );
    label(text(obj, "label")?, 1024, false)?;
    let sources = obj["sources"].as_array().context("expected sources")?;
    ensure!(sources.len() <= 64, "too many sources");
    let mut previous = None;
    for source in sources {
        let next = source.as_str().context("expected a source string")?;
        label(next, 1024, true)?;
        ensure!(previous < Some(next), "noncanonical sources");
        previous = Some(next);
    }
    Ok(())
}

/// Validate exact wire fields and scalar types, returning the descriptor ID.
/// Use [inventory] to check references against a particular collection.
pub fn validate(obj: &Value) -> Result<String> {
    let fields = obj.as_object().context("expected a descriptor")?;
    match text(obj, "kind")? {
        "file" if fields.len() == 6 => check_file(obj)?,
        "link" => {
            let from = text(obj, "from")?;
            let to = text(obj, "to")?;
            digest(from)?;
            digest(to)?;
            label(text(obj, "relation")?, 128, true)?;
            let note = text(obj, "note")?;
            if !note.is_empty() {
                label(note, 4096, false)?;
            }
            if let Some(flag) = fields.get("undirected") {
                ensure!(
                    fields.len() == 6 && flag.as_bool() == Some(true) && from <= to,
                    "expected canonical undirected endpoints"
                );
            } else {
                ensure!(fields.len() == 5, "bad directed link fields");
            }
        }
        "property" if fields.len() == 4 => {
            digest(text(obj, "subject")?)?;
            label(text(obj, "key")?, 128, true)?;
            let value = &obj["value"];
            ensure!(
                value.is_boolean()
                    || value
                        .as_i64()
                        .is_some_and(|n| n.unsigned_abs() < (1_u64 << 53))
                    || value.as_str().is_some_and(|s| s.len() <= 4096),
                "expected boolean, safe integer or string up to 4096 bytes"
            );
        }
        _ => bail!("unknown descriptor or unexpected fields"),
    }
    Ok(cid(&canonical(obj)?))
}

/// Construct a file reference with sorted, unique source locators.
pub fn file(hash: &str, size: u64, label: &str, sources: &[String], format: &str) -> Result<Value> {
    ensure!(sources.len() <= 64, "too many sources");
    let mut sources = sources.to_vec();
    sources.sort_unstable();
    sources.dedup();
    let obj = json!({
        "kind": "file", "hash": hash, "size": size,
        "label": label, "sources": sources, "format": format
    });
    validate(&obj)?;
    Ok(obj)
}

/// Construct a directed or symmetric link. Either endpoint can itself be a link.
pub fn link(from: &str, relation: &str, to: &str, note: &str, undirected: bool) -> Result<Value> {
    let (from, to) = if undirected && from > to {
        (to, from)
    } else {
        (from, to)
    };
    let mut obj = json!({
        "kind": "link", "from": from, "relation": relation, "to": to, "note": note
    });
    if undirected {
        obj["undirected"] = Value::Bool(true);
    }
    validate(&obj)?;
    Ok(obj)
}

/// Attach a separately addressable assertion without changing its subject.
pub fn property(subject: &str, key: &str, value: &Value) -> Result<Value> {
    let obj = json!({"kind": "property", "subject": subject, "key": key, "value": value});
    validate(&obj)?;
    Ok(obj)
}

/// Verify descriptor IDs and closure, returning each file hash and size once.
pub fn inventory(objects: &Objects) -> Result<BTreeMap<String, u64>> {
    let mut sizes = BTreeMap::new();
    for (id, obj) in objects {
        ensure!(validate(obj)? == *id, "descriptor digest mismatch");
        match text(obj, "kind")? {
            "file" => {
                let size = obj["size"].as_u64().context("bad file size")?;
                let known = sizes.entry(text(obj, "hash")?.to_owned()).or_insert(size);
                ensure!(*known == size, "inconsistent content sizes");
            }
            "property" => ensure!(
                objects.contains_key(text(obj, "subject")?),
                "unresolved property subject"
            ),
            _ => ensure!(
                objects.contains_key(text(obj, "from")?) && objects.contains_key(text(obj, "to")?),
                "unresolved link"
            ),
        }
    }
    Ok(sizes)
}

/// Encode a verified pack header including the signature and big-endian length.
/// A full header must be followed by the payloads in [inventory] order.
pub fn header(objects: &Objects, full: bool) -> Result<Vec<u8>> {
    let sizes = inventory(objects)?;
    if full {
        let mut remaining = MAX_PACK;
        for size in sizes.values() {
            remaining = remaining
                .checked_sub(*size)
                .context("pack limit exceeded")?;
        }
    }
    let extended = objects
        .values()
        .any(|o| o["kind"] == "property" || o.get("undirected").is_some());
    let mut bytes = if extended { MAGIC_V2 } else { MAGIC }.to_vec();
    let offset = bytes.len();
    bytes.extend_from_slice(&[0; 4]);
    // Stream one validated descriptor at a time to bound additional memory.
    bytes.extend_from_slice(br#"{"full":"#);
    serde_json::to_writer(&mut bytes, &full)?;
    bytes.extend_from_slice(br#","objects":{"#);
    for (index, (key, obj)) in objects.iter().enumerate() {
        if index != 0 {
            bytes.push(b',');
        }
        serde_json::to_writer(&mut bytes, key)?;
        bytes.push(b':');
        bytes.extend_from_slice(&canonical(obj)?);
        ensure!(
            bytes.len() - offset - 4 <= MAX_HEADER,
            "pack header too large"
        );
    }
    bytes.extend_from_slice(b"}}");
    let length = bytes.len() - offset - 4;
    ensure!(length <= MAX_HEADER, "pack header too large");
    bytes[offset..offset + 4].copy_from_slice(&u32::try_from(length)?.to_be_bytes());
    Ok(bytes)
}

/// Canonical reference-only pack. Its [cid] is the selection pin on every device.
pub fn reference_pack(objects: &Objects) -> Result<Vec<u8>> {
    header(objects, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_bytes_and_id_profile() -> Result<()> {
        // Oracle: Python's sorted, compact, non-ASCII-escaping descriptor JSON
        // plus the BLAKE3 empty-input vector and the literal v1 wire header.
        let obj = json!({"z": [{"é": true, "a": "\0\n"}], "a": 42});
        assert_eq!(
            canonical(&obj)?,
            r#"{"a":42,"z":[{"a":"\u0000\n","é":true}]}"#.as_bytes()
        );
        let empty = cid(b"");
        assert_eq!(
            digest(&empty)?,
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
        assert!(digest(&empty.to_uppercase()).is_err());
        assert_eq!(
            reference_pack(&Objects::new())?,
            b"id.graph-pack/v1\n\x00\x00\x00\x1b{\"full\":false,\"objects\":{}}"
        );
        Ok(())
    }

    #[test]
    fn aliases_and_links_to_links() -> Result<()> {
        // Oracle: one payload, independent file IDs, two directed facts, one
        // symmetric fact, then a link to links and an assertion on that link.
        let hash = cid(b"x");
        let a = file(&hash, 1, "one", &[], "text")?;
        let b = file(
            &hash,
            1,
            "two",
            &["z".into(), "a".into(), "a".into()],
            "text",
        )?;
        assert_eq!(b["sources"], json!(["a", "z"]));
        let (x, y) = (validate(&a)?, validate(&b)?);
        let forward = link(&x, "r", &y, "", false)?;
        let backward = link(&y, "r", &x, "", false)?;
        assert_ne!(forward, backward);
        let mut objects = Objects::from([(x.clone(), a), (y.clone(), b)]);
        let edge = validate(&forward)?;
        objects.insert(edge.clone(), forward);
        objects.insert(validate(&backward)?, backward);
        assert!(reference_pack(&objects)?.starts_with(MAGIC));
        let shared = link(&x, "r", &y, "", true)?;
        assert_eq!(shared, link(&y, "r", &x, "", true)?);
        let shared_id = validate(&shared)?;
        objects.insert(shared_id.clone(), shared);
        assert!(reference_pack(&objects)?.starts_with(MAGIC_V2));
        let proof = link(&edge, "supports", &shared_id, "source", false)?;
        let proof_id = validate(&proof)?;
        let rating = property(&proof_id, "confidence", &json!(95))?;
        objects.insert(validate(&rating)?, rating);
        assert!(inventory(&objects).is_err());
        objects.insert(proof_id, proof);
        assert_eq!(inventory(&objects)?, BTreeMap::from([(hash.clone(), 1)]));
        for full in [false, true] {
            let packed = header(&objects, full)?;
            let raw = canonical(&json!({"objects": objects, "full": full}))?;
            let len = u32::try_from(raw.len())?.to_be_bytes();
            assert_eq!(packed, [MAGIC_V2, &len, raw.as_slice()].concat());
        }
        let conflict = file(&hash, 2, "different size", &[], "text")?;
        objects.insert(validate(&conflict)?, conflict);
        assert!(reference_pack(&objects).is_err());
        Ok(())
    }

    #[test]
    fn references_describe_files_up_to_the_safe_integer_limit() -> Result<()> {
        // Oracle: JavaScript's Number.MAX_SAFE_INTEGER, shared with
        // graph/pack.mjs and scripts/graph/collection.py.
        let hash = cid(b"x");
        for size in [(1 << 30) + 1, 5 << 30, MAX_PAYLOAD] {
            let large = file(&hash, size, "large", &[], "bytes")?;
            let objects = Objects::from([(validate(&large)?, large)]);
            assert_eq!(inventory(&objects)?, BTreeMap::from([(hash.clone(), size)]));
            assert!(reference_pack(&objects)?.starts_with(MAGIC));
            // A full pack, which carries the bytes, stays bounded by MAX_PACK.
            assert_eq!(header(&objects, true).is_err(), size > MAX_PACK);
        }
        let mut over = file(&hash, 1, "over", &[], "bytes")?;
        over["size"] = json!(MAX_PAYLOAD + 1);
        assert!(validate(&over).is_err());
        Ok(())
    }

    #[test]
    // Fixture bindings are named after the one-letter node labels they
    // create (x, y) and the values built from them; longer names would
    // obscure the fixture's shape.
    #[allow(clippy::many_single_char_names)]
    fn reject_noncanonical_wire_forms() -> Result<()> {
        // Oracle: mutate a single required field, type, ordering or bound.
        let x = cid(b"x");
        let y = cid(b"y");
        let mut f = file(&x, 1, "one", &[], "bytes")?;
        for sources in [json!(["b", "a"]), json!(["a", "a"]), json!([" a"])] {
            f["sources"] = sources;
            assert!(validate(&f).is_err());
        }
        let mut e = link(&x, "r", &y, "", true)?;
        let from = e["from"].take();
        let to = e["to"].take();
        e["from"] = to;
        e["to"] = from;
        assert!(validate(&e).is_err());
        e["undirected"] = json!(false);
        assert!(validate(&e).is_err());
        let mut p = property(&y, "k", &json!(false))?;
        p["extra"] = Value::Null;
        assert!(validate(&p).is_err());
        for value in [json!(null), json!(1.0), json!(1_u64 << 53), json!([1])] {
            assert!(property(&y, "k", &value).is_err());
        }
        assert!(property(&y, "\x1ck", &json!("")).is_err());
        assert!(property(&y, &"é".repeat(65), &json!(true)).is_err());
        assert!(property(&y, &"é".repeat(64), &json!(true)).is_ok());
        Ok(())
    }
}
