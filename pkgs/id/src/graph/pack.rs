//! Portable graph-pack exchange. Request and reply pins bind the descriptors
//! independently of the receiving device's cache layout.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use tempfile::NamedTempFile;

use id_core::json_unique::parse_json_without_duplicate_keys;
use id_core::portable_graph::{
    MAGIC, MAGIC_V2, MAX_HEADER, Objects, cid, digest, header, inventory, reference_pack,
};

use super::GraphStore;

/// Stable content ID of the canonical reference pack, including its framing.
pub fn pin(objects: &Objects) -> Result<String> {
    Ok(cid(&reference_pack(objects)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    objects: Objects,
    full: bool,
}

fn open_pack(path: &Path) -> Result<(File, Manifest)> {
    ensure!(path.is_file(), "expected a regular graph pack file");
    let mut src = File::open(path)?;
    let manifest = read_manifest(&mut src)?;
    Ok((src, manifest))
}

fn read_manifest(src: &mut impl Read) -> Result<Manifest> {
    let mut magic = [0; MAGIC.len()];
    src.read_exact(&mut magic)?;
    ensure!(
        magic.as_slice() == MAGIC || magic.as_slice() == MAGIC_V2,
        "unknown graph pack"
    );
    let mut encoded = [0; 4];
    src.read_exact(&mut encoded)?;
    let length = usize::try_from(u32::from_be_bytes(encoded))?;
    ensure!((1..=MAX_HEADER).contains(&length), "bad graph header size");

    let mut bytes = Vec::with_capacity(magic.len() + encoded.len() + length);
    bytes.extend_from_slice(&magic);
    bytes.extend_from_slice(&encoded);
    let start = bytes.len();
    bytes.resize(start + length, 0);
    src.read_exact(&mut bytes[start..])?;
    let value = parse_json_without_duplicate_keys(std::str::from_utf8(&bytes[start..])?)?;
    let manifest: Manifest = serde_json::from_value(value)?;
    // Regenerating the entire prefix checks version, canonical JSON, closure,
    // identity, payload sizes and the aggregate full-pack budget.
    ensure!(
        header(&manifest.objects, manifest.full)? == bytes,
        "noncanonical graph pack or incorrect version"
    );
    Ok(manifest)
}

/// Parse a complete in-memory reference inventory using the file format's checks.
pub(super) fn reference(mut bytes: &[u8]) -> Result<Objects> {
    let manifest = read_manifest(&mut bytes)?;
    ensure!(
        !manifest.full && bytes.is_empty(),
        "expected a reference-only inventory"
    );
    Ok(manifest.objects)
}

fn check_end(src: &mut File) -> Result<()> {
    ensure!(src.read(&mut [0])? == 0, "trailing data in graph pack");
    Ok(())
}

/// Inspect a reference pack without changing the local collection.
pub fn read_reference(path: &Path) -> Result<Objects> {
    let (mut src, manifest) = open_pack(path)?;
    ensure!(!manifest.full, "expected a reference-only pack");
    check_end(&mut src)?;
    Ok(manifest.objects)
}

impl GraphStore {
    /// Publish only a completed pack. Stream one payload per distinct hash.
    pub fn pack(&self, path: &Path, objects: &Objects, full: bool) -> Result<()> {
        let prefix = header(objects, full)?;
        let parent = path.parent().context("expected an output file")?;
        let mut out = NamedTempFile::new_in(parent)?;
        out.write_all(&prefix)?;
        if full {
            for (hash, size) in inventory(objects)? {
                self.write_content(&hash, size, out.as_file_mut())?;
            }
        }
        out.flush()?;
        out.persist_noclobber(path)
            .context("could not create new graph pack")?;
        Ok(())
    }

    /// Verify every descriptor and payload before merging. A scoped repair
    /// must include the exact file IDs requested, even for shared hashes.
    pub fn unpack(
        &mut self,
        path: &Path,
        expect_pin: Option<&str>,
        require_full: bool,
    ) -> Result<usize> {
        if let Some(expected) = expect_pin {
            digest(expected)?;
        }
        let (mut src, Manifest { objects, full }) = open_pack(path)?;
        if let Some(expected) = expect_pin {
            ensure!(pin(&objects)? == expected, "unexpected graph pack pin");
        }
        ensure!(!require_full || full, "expected a full response pack");
        let mut staged = BTreeMap::new();
        if full {
            for (hash, size) in inventory(&objects)? {
                let (_, file) = self.stage(&mut src, size, Some(&hash))?;
                // Close each file now. The temporary path owns cleanup until
                // merge so a pack of small payloads cannot exhaust handles.
                staged.insert(hash, file.into_temp_path());
            }
        }
        check_end(&mut src)?;
        self.merge(&objects, staged)?;
        Ok(objects.len())
    }

    /// Rehash local content so a broken cache is repairable like a cache miss.
    pub fn missing(&self, objects: &Objects) -> Result<Vec<String>> {
        let mut missing = Vec::new();
        for (hash, size) in inventory(objects)? {
            if self.needs_content(&hash, size)? {
                missing.push(hash);
            }
        }
        Ok(missing)
    }

    pub(super) fn needs_content(&self, hash: &str, size: u64) -> Result<bool> {
        if let Err(error) = self.write_content(hash, size, &mut io::sink()) {
            if let Some(cause) = error.downcast_ref::<io::Error>() {
                if !matches!(
                    cause.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::UnexpectedEof
                ) {
                    return Err(error);
                }
            }
            if let Some(cause) = error.downcast_ref::<rusqlite::Error>() {
                if !matches!(cause, rusqlite::Error::QueryReturnedNoRows) {
                    return Err(error);
                }
            }
            return Ok(true);
        }
        Ok(false)
    }
}

fn checked_hashes<'a>(hashes: impl Iterator<Item = &'a str>) -> Result<BTreeSet<&'a str>> {
    let mut wanted = BTreeSet::new();
    for hash in hashes {
        digest(hash)?;
        ensure!(wanted.len() < 50_000, "too many requested hashes");
        ensure!(wanted.insert(hash), "duplicate requested hash");
    }
    Ok(wanted)
}

fn files(objects: &Objects, hashes: &BTreeSet<&str>) -> Result<Objects> {
    let sizes = inventory(objects)?;
    ensure!(
        hashes.iter().all(|hash| sizes.contains_key(*hash)),
        "out-of-scope hash"
    );
    // Only aliases already present in the selection may enter the response.
    Ok(objects
        .iter()
        .filter(|(_, obj)| obj["hash"].as_str().is_some_and(|h| hashes.contains(h)))
        .map(|(id, obj)| (id.clone(), obj.clone()))
        .collect())
}

/// Commit to the exact file descriptors expected back before sending a request.
pub fn request(objects: &Objects, hashes: &[String]) -> Result<Value> {
    let wanted = checked_hashes(hashes.iter().map(String::as_str))?;
    let reply = files(objects, &wanted)?;
    Ok(json!({
        "pin": pin(objects)?,
        "hashes": hashes,
        "reply_pin": pin(&reply)?,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request<'a> {
    pin: &'a str,
    hashes: Vec<&'a str>,
    reply_pin: &'a str,
}

fn checked_request(value: &Value) -> Result<(Request<'_>, BTreeSet<&str>)> {
    let request = Request::deserialize(value)?;
    digest(request.pin)?;
    digest(request.reply_pin)?;
    let wanted = checked_hashes(request.hashes.iter().copied())?;
    Ok((request, wanted))
}

/// Validate the receiver's own saved request and return the expected pack pin.
pub fn reply_pin(value: &Value) -> Result<&str> {
    Ok(checked_request(value)?.0.reply_pin)
}

/// Narrow a local selection according to a scoped request before reading bytes.
pub fn requested(objects: &Objects, value: &Value) -> Result<Objects> {
    let (request, wanted) = checked_request(value)?;
    ensure!(request.pin == pin(objects)?, "request selection changed");
    let reply = files(objects, &wanted)?;
    ensure!(
        request.reply_pin == pin(&reply)?,
        "requested response disagrees with selected file IDs"
    );
    Ok(reply)
}

/// Decode and validate the canonical header before checking result scope.
/// The caller still checks framing and verifies payloads through unpack.
pub(super) fn manifest(mut bytes: &[u8]) -> Result<(Objects, bool)> {
    let manifest = read_manifest(&mut bytes)?;
    Ok((manifest.objects, manifest.full))
}
