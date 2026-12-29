//! The #32483 wire format, including graph-file IDs for both manifest
//! levels. Keep documents in the authorized database, never a public cache.
use anyhow::{Context as _, Result, ensure};
use redb::{ReadTransaction, ReadableTable as _, TableDefinition, WriteTransaction};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{Rows, digest, graph};

const OBJECTS: TableDefinition<'static, &'static str, &'static [u8]> =
    TableDefinition::new("collab_snapshot_parts_v1");
const GROUP: &str = "id.chunk-group/v1";
const MANIFEST: &str = "id.chunk-manifest/v1";
const FANOUT: usize = 128;
const CDC: Chunker = Chunker {
    algorithm: Gear::V1,
    min: 16 << 10,
    avg: 64 << 10,
    max: 256 << 10,
};

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Chunker {
    algorithm: Gear,
    min: usize,
    avg: usize,
    max: usize,
}

#[derive(Serialize, Deserialize, PartialEq)]
enum Gear {
    #[serde(rename = "fastcdc-gear32-v1")]
    V1,
}

// Field order is part of the cross-runtime content hash.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    chunker: Chunker,
    hash: String,
    size: usize,
    count: usize,
    groups: Vec<(String, usize, usize)>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    schema: String,
    chunks: Vec<(String, usize)>,
}

const GEAR: [u32; 256] = {
    let mut table = [0; 256];
    let mut n = 0;
    let mut x = 0x9e37_79b9_u32;
    while n < table.len() {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        table[n] = x;
        n += 1;
    }
    table
};

fn boundary(data: &[u8]) -> Option<usize> {
    let mut fp = 0_u32;
    for (i, &b) in data.iter().enumerate().skip(CDC.min - 1) {
        fp = (fp << 1).wrapping_add(GEAR[usize::from(b)]);
        let len = i + 1;
        let mask = if len < CDC.avg { 0x1ffff } else { 0x7fff };
        if len == CDC.max || (fp & mask) == 0 {
            return Some(len);
        }
    }
    None
}

fn node_id(schema: &str, bytes: &[u8]) -> Result<String> {
    let file = serde_json::json!({
        "format":"json", "hash":digest(bytes), "kind":"file",
        "label":schema, "size":bytes.len(), "sources":[]
    });
    Ok(digest(&serde_json::to_vec(&file)?))
}

fn put(table: &mut Rows<'_>, key: &str, bytes: &[u8]) -> Result<()> {
    if let Some(existing) = table.get(key)? {
        ensure!(existing.value() == bytes, "conflicting snapshot part");
        return Ok(());
    }
    table.insert(key, bytes)?;
    Ok(())
}

fn node(table: &mut Rows<'_>, label: &str, value: &impl Serialize) -> Result<String> {
    let bytes = serde_json::to_vec(value)?;
    let key = node_id(label, &bytes)?;
    put(table, &key, &bytes)?;
    Ok(key)
}

pub(super) fn store(tx: &WriteTransaction, bytes: &[u8]) -> Result<Option<String>> {
    let mut table = tx.open_table(OBJECTS)?;
    let hash = digest(bytes);
    if bytes.len() <= CDC.max {
        put(&mut table, &hash, bytes)?;
        return Ok(None);
    }
    let mut manifest = Manifest {
        schema: MANIFEST.into(),
        chunker: CDC,
        hash,
        size: bytes.len(),
        count: 0,
        groups: vec![],
    };
    let mut rest = bytes;
    while !rest.is_empty() {
        let start = rest.len();
        let mut group = Group {
            schema: GROUP.into(),
            chunks: vec![],
        };
        while group.chunks.len() < FANOUT && !rest.is_empty() {
            let len = boundary(rest).unwrap_or(rest.len());
            let (chunk, next) = rest.split_at(len);
            let id = digest(chunk);
            put(&mut table, &id, chunk)?;
            group.chunks.push((id, len));
            rest = next;
        }
        let count = group.chunks.len();
        manifest.count += count;
        manifest
            .groups
            .push((node(&mut table, GROUP, &group)?, start - rest.len(), count));
    }
    Ok(Some(node(&mut table, MANIFEST, &manifest)?))
}

fn read_node<T: Serialize + DeserializeOwned>(
    parts: &impl redb::ReadableTable<&'static str, &'static [u8]>,
    label: &str,
    id: &str,
    limit: usize,
) -> Result<T> {
    ensure!(graph(id), "invalid snapshot node id");
    let row = parts.get(id)?.context("missing snapshot node")?;
    let data = row.value();
    ensure!(
        data.len() <= limit && node_id(label, data)? == id,
        "invalid snapshot node"
    );
    let parsed = serde_json::from_slice(data)?;
    ensure!(
        serde_json::to_vec(&parsed)? == data,
        "noncanonical snapshot node"
    );
    Ok(parsed)
}

pub(super) fn load(
    tx: &ReadTransaction,
    snapshot: &str,
    bytes: u64,
    manifest: Option<&str>,
) -> Result<Vec<u8>> {
    let parts = tx.open_table(OBJECTS)?;
    let size = usize::try_from(bytes)?;
    ensure!(graph(snapshot), "invalid snapshot id");
    let Some(id) = manifest else {
        let row = parts.get(snapshot)?.context("missing flat snapshot")?;
        ensure!(
            size <= CDC.max && row.value().len() == size && digest(row.value()) == snapshot,
            "invalid flat snapshot"
        );
        return Ok(row.value().to_vec());
    };
    let maximum = size.div_ceil(CDC.min);
    let bound = 512 + maximum.div_ceil(FANOUT) * 128;
    let root: Manifest = read_node(&parts, MANIFEST, id, bound)?;
    ensure!(
        root.schema == MANIFEST
            && root.chunker == CDC
            && root.hash == snapshot
            && root.size == size
            && size > CDC.max
            && root.count <= maximum
            && root.count >= size.div_ceil(CDC.max)
            && root.groups.len() == root.count.div_ceil(FANOUT),
        "invalid snapshot manifest"
    );
    let mut output = Vec::new();
    let mut remaining = root.count;
    for (group, length, count) in root.groups {
        ensure!(count == FANOUT.min(remaining), "invalid snapshot fanout");
        let list: Group = read_node(&parts, GROUP, &group, 64 + count * 112)?;
        ensure!(
            list.schema == GROUP && list.chunks.len() == count,
            "invalid snapshot group"
        );
        let start = output.len();
        for (chunk, len) in list.chunks {
            ensure!(
                graph(&chunk) && (1..=CDC.max).contains(&len) && len <= size - output.len(),
                "invalid snapshot chunk size"
            );
            let row = parts
                .get(chunk.as_str())?
                .context("missing snapshot chunk")?;
            let data = row.value();
            ensure!(
                data.len() == len && digest(data) == chunk,
                "invalid snapshot chunk"
            );
            match boundary(data) {
                Some(n) => ensure!(n == len, "skipped cut"),
                None => ensure!(remaining == 1, "early cut"),
            }
            output.extend_from_slice(data);
            remaining -= 1;
        }
        ensure!(output.len() - start == length, "wrong group length");
    }
    ensure!(
        remaining == 0 && output.len() == size && digest(&output) == snapshot,
        "wrong assembled snapshot"
    );
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use redb::{Database, ReadableDatabase as _};

    #[test]
    fn explorer_vectors_and_damaged_parts() -> Result<()> {
        // Independent pkgs/id-explorer/graph/chunks.mjs outputs, including
        // a 218-chunk case spanning two groups. Exact byte stream below.
        let tmp = tempfile::tempdir()?;
        let db = Database::create(tmp.path().join("snapshots"))?;
        for (size, expected) in [
            (
                262145,
                "fbe5304cb4663835403ad6caa2850d67e97f66db55e7e16a5f171f08d1558ae4",
            ),
            (
                16 << 20,
                "323c372b1d8a27ed41362c5ea7d4c4ae6581566f26db19872d81c939e4cd4301",
            ),
        ] {
            let mut x = 117_u32;
            let input: Vec<u8> = (0..size)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    x.to_le_bytes()[0]
                })
                .collect();
            let snapshot = digest(&input);
            let tx = db.begin_write()?;
            let id = store(&tx, &input)?.context("expected a manifest")?;
            assert_eq!(id, format!("{}{expected}", super::super::GRAPH));
            assert_eq!(store(&tx, &input)?.as_deref(), Some(id.as_str()));
            tx.commit()?;
            assert_eq!(
                load(&db.begin_read()?, &snapshot, input.len() as u64, Some(&id))?,
                input
            );
            assert!(load(&db.begin_read()?, &snapshot, 10, Some(&id)).is_err());
            let tx = db.begin_write()?;
            tx.open_table(OBJECTS)?.insert(id.as_str(), &b"{}"[..])?;
            tx.commit()?;
            assert!(load(&db.begin_read()?, &snapshot, input.len() as u64, Some(&id)).is_err());
        }
        Ok(())
    }
}
