//! Merkle Search Tree reading and structural verification.
//!
//! The atproto MST (fanout 4) stores `collection/rkey` → record-CID
//! entries in DAG-CBOR nodes:
//!
//! ```text
//! node  = { l: <left subtree CID | null>, e: [entry, ...] }
//! entry = { p: <shared prefix length with previous key in this node>,
//!           k: <key suffix bytes>, v: <record CID>,
//!           t: <right subtree CID | null> }
//! ```
//!
//! A key's layer is `leading_zero_bits(sha256(key)) / 2`; all entries in
//! one node share a layer, and subtrees hold strictly lower layers. The
//! walk in this module reconstructs every key by prefix expansion and
//! checks the invariants a well-formed tree must satisfy — uniform layer
//! per node, subtree layers strictly below the node's, and keys strictly
//! increasing across the in-order traversal — so a CAR whose tree is
//! structurally wrong fails here even before record blocks are read.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::cbor::Value;
use crate::cid::Cid;
use crate::error::{Error, Result};

/// The layer (depth) of a key under the fanout-4 rule: leading zero bits
/// of the key's sha-256, halved (two bits per layer).
#[must_use]
pub fn key_depth(key: &str) -> u32 {
    let hash = Sha256::digest(key.as_bytes());
    let mut zeros: u32 = 0;
    for byte in hash {
        if byte == 0 {
            zeros += 8;
        } else {
            zeros += byte.leading_zeros();
            break;
        }
    }
    zeros / 2
}

struct RawEntry {
    prefix_len: usize,
    key_suffix: Vec<u8>,
    value: Cid,
    right: Option<Cid>,
}

fn parse_node(value: &Value) -> Result<(Option<Cid>, Vec<RawEntry>)> {
    let left = match value.get("l") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_link()
                .map_err(|e| Error::Mst(format!("bad MST left pointer: {e}")))?,
        ),
    };
    let entries_value = value
        .get("e")
        .ok_or_else(|| Error::Mst("MST node has no `e` entries".to_string()))?;
    let entries_array = match entries_value {
        Value::Array(items) => items,
        _ => return Err(Error::Mst("MST node `e` is not an array".to_string())),
    };
    let mut entries = Vec::with_capacity(entries_array.len());
    for entry in entries_array {
        let prefix = entry
            .get("p")
            .ok_or_else(|| Error::Mst("MST entry has no `p`".to_string()))?
            .as_int()
            .map_err(|e| Error::Mst(format!("bad MST entry `p`: {e}")))?;
        let prefix_len = usize::try_from(prefix)
            .map_err(|_| Error::Mst("MST entry `p` is negative".to_string()))?;
        let key_suffix = entry
            .get("k")
            .ok_or_else(|| Error::Mst("MST entry has no `k`".to_string()))?
            .as_bytes()
            .map_err(|e| Error::Mst(format!("bad MST entry `k`: {e}")))?
            .to_vec();
        let value_cid = entry
            .get("v")
            .ok_or_else(|| Error::Mst("MST entry has no `v`".to_string()))?
            .as_link()
            .map_err(|e| Error::Mst(format!("bad MST entry `v`: {e}")))?;
        let right = match entry.get("t") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_link()
                    .map_err(|e| Error::Mst(format!("bad MST entry `t`: {e}")))?,
            ),
        };
        entries.push(RawEntry {
            prefix_len,
            key_suffix,
            value: value_cid,
            right,
        });
    }
    Ok((left, entries))
}

struct Walker<'a> {
    get_block: &'a dyn Fn(Cid) -> Option<&'a [u8]>,
    records: BTreeMap<String, Cid>,
    last_key: Option<String>,
}

impl Walker<'_> {
    fn insert(&mut self, key: String, value: Cid) -> Result<()> {
        if let Some(last) = &self.last_key {
            if key <= *last {
                return Err(Error::Mst(format!(
                    "MST keys out of order: {key:?} follows {last:?}"
                )));
            }
        }
        self.last_key = Some(key.clone());
        self.records.insert(key, value);
        Ok(())
    }

    /// Walk one node. `parent_depth` is the layer of the node that
    /// pointed here; this node's entries must sit strictly below it.
    /// Returns this node's layer when it has entries.
    fn walk(&mut self, node_cid: Cid, parent_depth: Option<u32>) -> Result<Option<u32>> {
        let bytes = (self.get_block)(node_cid)
            .ok_or_else(|| Error::Mst(format!("MST node block {node_cid} missing")))?;
        let value = Value::decode_exact(bytes)
            .map_err(|e| Error::Mst(format!("MST node {node_cid} is not valid DAG-CBOR: {e}")))?;
        let (left, raw_entries) = parse_node(&value)?;

        // Reconstruct full keys by prefix expansion (compression is
        // relative to the previous key *within this node*). Keys are
        // assembled as bytes: a shared byte prefix can end inside a
        // multi-byte UTF-8 character, so string slicing is not safe here.
        let mut keys: Vec<String> = Vec::with_capacity(raw_entries.len());
        let mut prev_key: Vec<u8> = Vec::new();
        for entry in &raw_entries {
            if entry.prefix_len > prev_key.len() {
                return Err(Error::Mst(format!(
                    "MST entry prefix {} exceeds previous key length {}",
                    entry.prefix_len,
                    prev_key.len()
                )));
            }
            let mut key_bytes = prev_key[..entry.prefix_len].to_vec();
            key_bytes.extend_from_slice(&entry.key_suffix);
            let key = String::from_utf8(key_bytes)
                .map_err(|_| Error::Mst("MST entry key is not valid UTF-8".to_string()))?;
            prev_key = key.as_bytes().to_vec();
            keys.push(key);
        }

        // Uniform layer for the node's entries, strictly below the
        // parent node's layer.
        let node_depth = if keys.is_empty() {
            None
        } else {
            let depth = key_depth(&keys[0]);
            for key in &keys[1..] {
                if key_depth(key) != depth {
                    return Err(Error::Mst(format!(
                        "MST node mixes layers: {key:?} is not at layer {depth}"
                    )));
                }
            }
            if let Some(parent) = parent_depth {
                if depth >= parent {
                    return Err(Error::Mst(format!(
                        "MST subtree layer {depth} is not below parent layer {parent}"
                    )));
                }
            }
            Some(depth)
        };
        let subtree_ceiling = node_depth.or(parent_depth);

        if let Some(left_cid) = left {
            self.walk(left_cid, subtree_ceiling)?;
        }
        for (entry, key) in raw_entries.iter().zip(keys) {
            self.insert(key, entry.value)?;
            if let Some(right_cid) = entry.right {
                self.walk(right_cid, subtree_ceiling)?;
            }
        }
        Ok(node_depth)
    }
}

/// Collect every `collection/rkey` → record CID entry of the MST rooted
/// at `root`, verifying the tree's structural invariants on the way.
///
/// `get_block` resolves node CIDs to their DAG-CBOR bytes (typically a
/// CAR block map whose hashes the caller has already verified).
///
/// # Errors
/// Returns [`Error::Mst`] on missing blocks, malformed nodes, layer
/// violations, or out-of-order keys.
pub fn collect_records<'a>(
    get_block: &'a dyn Fn(Cid) -> Option<&'a [u8]>,
    root: Cid,
) -> Result<BTreeMap<String, Cid>> {
    let mut walker = Walker {
        get_block,
        records: BTreeMap::new(),
        last_key: None,
    };
    walker.walk(root, None)?;
    Ok(walker.records)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// A tiny MST builder for fixtures: inserts keys into layers per the
    /// fanout rule and links nodes bottom-up. This is a test oracle, not
    /// the code under test — it builds trees the way the spec describes,
    /// independently of the walker.
    struct Builder {
        blocks: BTreeMap<Cid, Vec<u8>>,
    }

    impl Builder {
        fn new() -> Self {
            Self {
                blocks: BTreeMap::new(),
            }
        }

        fn store(&mut self, value: &Value) -> Cid {
            let bytes = value.encode_canonical().unwrap();
            let cid = Cid::for_bytes(&bytes);
            self.blocks.insert(cid, bytes);
            cid
        }

        /// Build a node value from (key, record) pairs all at one layer,
        /// with prefix compression relative to the previous key.
        fn node(&mut self, left: Option<Cid>, entries: &[(String, Cid, Option<Cid>)]) -> Cid {
            let mut prev = String::new();
            let mut encoded = Vec::new();
            for (key, value, right) in entries {
                let mut prefix = 0usize;
                while prefix < prev.len()
                    && prefix < key.len()
                    && prev.as_bytes()[prefix] == key.as_bytes()[prefix]
                {
                    prefix += 1;
                }
                encoded.push(Value::Map(vec![
                    ("p".to_string(), Value::Int(prefix as i64)),
                    (
                        "k".to_string(),
                        Value::Bytes(key.as_bytes()[prefix..].to_vec()),
                    ),
                    ("v".to_string(), Value::Link(*value)),
                    (
                        "t".to_string(),
                        right.map_or(Value::Null, Value::Link),
                    ),
                ]));
                prev = key.clone();
            }
            self.store(&Value::Map(vec![
                (
                    "l".to_string(),
                    left.map_or(Value::Null, Value::Link),
                ),
                ("e".to_string(), Value::Array(encoded)),
            ]))
        }

        /// Build a valid tree over the given records: group keys by
        /// layer, highest layer as root, lower layers as subtrees hung
        /// off the correct positions. Keys are few, so placement is:
        /// root holds the max-layer keys; everything below the first
        /// root key goes to its left subtree, between keys into right
        /// subtrees, recursively.
        fn build(&mut self, records: &[(String, Cid)]) -> Cid {
            fn build_level(
                b: &mut Builder,
                records: &[(String, Cid)],
            ) -> Option<Cid> {
                if records.is_empty() {
                    return None;
                }
                let max_depth = records.iter().map(|(k, _)| key_depth(k)).max().unwrap();
                let root_entries: Vec<&(String, Cid)> = records
                    .iter()
                    .filter(|(k, _)| key_depth(k) == max_depth)
                    .collect();
                let mut left_records: Vec<(String, Cid)> = Vec::new();
                let mut right_groups: Vec<Vec<(String, Cid)>> =
                    vec![Vec::new(); root_entries.len()];
                for record in records {
                    if key_depth(&record.0) == max_depth {
                        continue;
                    }
                    let pos = root_entries
                        .iter()
                        .position(|(k, _)| record.0 < *k)
                        .unwrap_or(root_entries.len());
                    if pos == 0 {
                        left_records.push(record.clone());
                    } else {
                        right_groups[pos - 1].push(record.clone());
                    }
                }
                let left = build_level(b, &left_records);
                let mut entries = Vec::new();
                for (i, (key, value)) in root_entries.iter().enumerate() {
                    let right = build_level(b, &right_groups[i]);
                    entries.push((key.clone(), *value, right));
                }
                Some(b.node(left, &entries))
            }
            build_level(self, records).unwrap_or_else(|| {
                // Empty tree: a node with no entries.
                self.node(None, &[])
            })
        }
    }

    fn find_keys_at_depth(tag: &str, depth: u32, count: usize) -> Vec<String> {
        let mut out = Vec::new();
        let mut i = 0u32;
        while out.len() < count {
            let key = format!("app.bsky.feed.post/{tag}{i}");
            if key_depth(&key) == depth {
                out.push(key);
            }
            i += 1;
        }
        out
    }

    /// Oracle: the walk of a spec-built tree returns exactly the records
    /// that were inserted — keys reconstructed through prefix compression
    /// and layers alike.
    #[test]
    fn walk_collects_exactly_the_inserted_records() {
        // Mix layers: some depth-0 keys, and keys at depth >= 1 found by
        // search, so the tree has a root with subtrees.
        let mut keys: Vec<String> = find_keys_at_depth("a", 0, 2);
        keys.extend(find_keys_at_depth("b", 1, 2));
        keys.extend(find_keys_at_depth("c", 2, 1));
        keys.sort();
        let records: Vec<(String, Cid)> = keys
            .iter()
            .map(|k| (k.clone(), Cid::for_bytes(k.as_bytes())))
            .collect();
        let mut builder = Builder::new();
        let root = builder.build(&records);
        let blocks = builder.blocks.clone();
        let collected = collect_records(&|cid| blocks.get(&cid).map(Vec::as_slice), root).unwrap();
        let expected: BTreeMap<String, Cid> = records.into_iter().collect();
        assert_eq!(collected, expected);
    }

    /// Oracle: an empty tree (node with no entries) collects to an empty
    /// record set — a fresh repo is valid, not an error.
    #[test]
    fn empty_tree_collects_to_nothing() {
        let mut builder = Builder::new();
        let root = builder.build(&[]);
        let blocks = builder.blocks.clone();
        let collected = collect_records(&|cid| blocks.get(&cid).map(Vec::as_slice), root).unwrap();
        assert!(collected.is_empty());
    }

    /// Oracle: a node whose block is absent from the CAR fails the walk.
    #[test]
    fn missing_node_block_fails() {
        let mut builder = Builder::new();
        let root = builder.build(&[("app.bsky.feed.post/x".to_string(), Cid::for_bytes(b"r"))]);
        let empty: BTreeMap<Cid, Vec<u8>> = BTreeMap::new();
        assert!(collect_records(&|cid| empty.get(&cid).map(Vec::as_slice), root).is_err());
        let _ = builder;
    }

    /// Oracle: key_depth implements the fanout rule — sha256("") starts
    /// with 0xe3 (11100011), zero leading zero bits, so depth 0; a key
    /// found by search to have exactly 4 leading zero bits has depth 2.
    #[test]
    fn key_depth_matches_the_fanout_rule() {
        assert_eq!(key_depth(""), 0);
        let keys = find_keys_at_depth("d", 2, 1);
        assert_eq!(key_depth(&keys[0]), 2);
        let keys = find_keys_at_depth("e", 1, 1);
        assert_eq!(key_depth(&keys[0]), 1);
    }
}
