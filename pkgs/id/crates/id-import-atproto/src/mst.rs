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

/// Reconstruct a node's full keys by prefix expansion (compression is
/// relative to the previous key *within this node*), checking that they
/// strictly ascend. Keys are assembled as bytes: a shared byte prefix can
/// end inside a multi-byte UTF-8 character, so string slicing is not safe
/// here.
fn expand_keys(raw_entries: &[RawEntry]) -> Result<Vec<String>> {
    let mut keys: Vec<String> = Vec::with_capacity(raw_entries.len());
    let mut prev_key: Vec<u8> = Vec::new();
    for entry in raw_entries {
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
        if let Some(last) = keys.last() {
            if key <= *last {
                return Err(Error::Mst(format!(
                    "MST keys out of order: {key:?} follows {last:?}"
                )));
            }
        }
        prev_key = key.as_bytes().to_vec();
        keys.push(key);
    }
    Ok(keys)
}

/// The layer shared by a node's entries, checked to be uniform and
/// strictly below `parent_depth`, the layer of the node that pointed
/// here. `None` for a node with no entries.
fn node_layer(keys: &[String], parent_depth: Option<u32>) -> Result<Option<u32>> {
    let Some(first) = keys.first() else {
        return Ok(None);
    };
    let depth = key_depth(first);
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
    Ok(Some(depth))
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

        let keys = expand_keys(&raw_entries)?;
        let node_depth = node_layer(&keys, parent_depth)?;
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

/// The most nodes a [`lookup`] descends through. Layers strictly fall
/// along a path and a key's layer is at most 128 (256 hash bits, two per
/// layer), so a longer path cannot belong to a well-formed tree.
const MAX_LOOKUP_NODES: usize = 130;

/// Find the record CID filed under `key` in the MST rooted at `root`, or
/// `None` when the tree proves the key absent.
///
/// Only the nodes on the path from the root to the key's position are
/// read, so `get_block` needs just those blocks — the proof a firehose
/// commit's CAR slice carries for each op. Every node on the path is
/// checked as [`collect_records`] checks it: keys rebuilt by prefix
/// expansion and strictly ascending, one layer per node, each subtree's
/// layer strictly below its parent's.
///
/// # Errors
/// Returns [`Error::Mst`] when a node on the path is missing from the
/// blocks given (the proof is incomplete), is malformed, or breaks the
/// layer rules.
pub fn lookup<'a>(
    get_block: &'a dyn Fn(Cid) -> Option<&'a [u8]>,
    root: Cid,
    key: &str,
) -> Result<Option<Cid>> {
    let mut next = Some(root);
    let mut ceiling: Option<u32> = None;
    let mut visited = 0usize;
    while let Some(node_cid) = next {
        visited += 1;
        if visited > MAX_LOOKUP_NODES {
            return Err(Error::Mst(format!(
                "MST path to {key:?} is longer than {MAX_LOOKUP_NODES} nodes"
            )));
        }
        let bytes = get_block(node_cid).ok_or_else(|| {
            Error::Mst(format!(
                "MST node {node_cid} on the path to {key:?} is missing from the proof"
            ))
        })?;
        let value = Value::decode_exact(bytes)
            .map_err(|e| Error::Mst(format!("MST node {node_cid} is not valid DAG-CBOR: {e}")))?;
        let (left, raw_entries) = parse_node(&value)?;
        let keys = expand_keys(&raw_entries)?;
        ceiling = node_layer(&keys, ceiling)?.or(ceiling);
        next = left;
        for (entry, entry_key) in raw_entries.iter().zip(&keys) {
            match entry_key.as_str().cmp(key) {
                std::cmp::Ordering::Less => next = entry.right,
                std::cmp::Ordering::Equal => return Ok(Some(entry.value)),
                std::cmp::Ordering::Greater => break,
            }
        }
    }
    Ok(None)
}

/// Spec-built MST fixtures shared by this crate's tests.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub(crate) mod fixtures {
    use std::collections::BTreeMap;

    use super::key_depth;
    use crate::cbor::Value;
    use crate::cid::Cid;

    /// A tiny MST builder for fixtures: inserts keys into layers per the
    /// fanout rule and links nodes bottom-up. This is a test oracle, not
    /// the code under test — it builds trees the way the spec describes,
    /// independently of the walker.
    pub(crate) struct Builder {
        pub(crate) blocks: BTreeMap<Cid, Vec<u8>>,
    }

    impl Builder {
        pub(crate) fn new() -> Self {
            Self {
                blocks: BTreeMap::new(),
            }
        }

        pub(crate) fn store(&mut self, value: &Value) -> Cid {
            let bytes = value.encode_canonical().unwrap();
            let cid = Cid::for_bytes(&bytes);
            self.blocks.insert(cid, bytes);
            cid
        }

        /// Build a node value from (key, record) pairs all at one layer,
        /// with prefix compression relative to the previous key.
        pub(crate) fn node(
            &mut self,
            left: Option<Cid>,
            entries: &[(String, Cid, Option<Cid>)],
        ) -> Cid {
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
                    ("t".to_string(), right.map_or(Value::Null, Value::Link)),
                ]));
                prev = key.clone();
            }
            self.store(&Value::Map(vec![
                ("l".to_string(), left.map_or(Value::Null, Value::Link)),
                ("e".to_string(), Value::Array(encoded)),
            ]))
        }

        /// Build a valid tree over the given records: group keys by
        /// layer, highest layer as root, lower layers as subtrees hung
        /// off the correct positions. Keys are few, so placement is:
        /// root holds the max-layer keys; everything below the first
        /// root key goes to its left subtree, between keys into right
        /// subtrees, recursively.
        pub(crate) fn build(&mut self, records: &[(String, Cid)]) -> Cid {
            fn build_level(b: &mut Builder, records: &[(String, Cid)]) -> Option<Cid> {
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
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    use super::fixtures::Builder;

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

    fn mixed_records() -> Vec<(String, Cid)> {
        let mut keys: Vec<String> = find_keys_at_depth("a", 0, 3);
        keys.extend(find_keys_at_depth("b", 1, 3));
        keys.extend(find_keys_at_depth("c", 2, 2));
        keys.sort();
        keys.iter()
            .map(|k| (k.clone(), Cid::for_bytes(k.as_bytes())))
            .collect()
    }

    /// Oracle: a lookup of every inserted key finds its record CID, and
    /// keys that were never inserted — before, between and after the
    /// inserted ones — are proved absent. The tree is spec-built, so the
    /// expected answers come from the record list, not the lookup.
    #[test]
    fn lookup_finds_every_record_and_proves_absence() {
        let records = mixed_records();
        let mut builder = Builder::new();
        let root = builder.build(&records);
        let blocks = builder.blocks.clone();
        let get = |cid: Cid| blocks.get(&cid).map(Vec::as_slice);
        for (key, cid) in &records {
            assert_eq!(lookup(&get, root, key).unwrap(), Some(*cid), "{key}");
            for probe in [format!("{key}!"), format!("{key}~")] {
                assert_eq!(lookup(&get, root, &probe).unwrap(), None, "{probe}");
            }
        }
        for probe in ["", "a", "zzzz", "app.bsky.feed.post/"] {
            assert_eq!(lookup(&get, root, probe).unwrap(), None, "{probe}");
        }
        let mut empty = Builder::new();
        let empty_root = empty.build(&[]);
        let empty_blocks = empty.blocks.clone();
        assert_eq!(
            lookup(
                &|cid| empty_blocks.get(&cid).map(Vec::as_slice),
                empty_root,
                "x"
            )
            .unwrap(),
            None
        );
    }

    /// Oracle: a lookup reads only the nodes on the key's path. With
    /// every node except those on one key's path removed, that key is
    /// still found, while a key whose path needs a removed node fails as
    /// an incomplete proof rather than reporting absence.
    #[test]
    fn lookup_needs_only_the_path_and_refuses_an_incomplete_proof() {
        let records = mixed_records();
        let mut builder = Builder::new();
        let root = builder.build(&records);
        let blocks = builder.blocks.clone();
        // Record which nodes a lookup of each key touches. A key at the
        // root needs only the root, so some path is always partial when
        // the tree has more than one node.
        let mut saw_partial_path = false;
        for (key, cid) in &records {
            let touched = std::cell::RefCell::new(Vec::new());
            let get = |c: Cid| {
                touched.borrow_mut().push(c);
                blocks.get(&c).map(Vec::as_slice)
            };
            assert_eq!(lookup(&get, root, key).unwrap(), Some(*cid));
            let path: BTreeMap<Cid, Vec<u8>> = touched
                .borrow()
                .iter()
                .map(|c| (*c, blocks[c].clone()))
                .collect();
            saw_partial_path |= path.len() < blocks.len();
            assert_eq!(
                lookup(&|c| path.get(&c).map(Vec::as_slice), root, key).unwrap(),
                Some(*cid)
            );
            // A key elsewhere in the tree whose path leaves this one hits
            // a missing node: an error, never a false "absent".
            for (other, _) in &records {
                let result = lookup(&|c| path.get(&c).map(Vec::as_slice), root, other);
                match result {
                    Ok(found) => assert_eq!(
                        found,
                        Some(records.iter().find(|(k, _)| k == other).unwrap().1)
                    ),
                    Err(Error::Mst(message)) => assert!(message.contains("missing from the proof")),
                    Err(error) => panic!("unexpected error {error}"),
                }
            }
        }
        assert!(saw_partial_path || blocks.len() == 1);
    }

    /// Oracle: a node whose keys do not ascend is refused by the lookup
    /// as it is by the walk.
    #[test]
    fn lookup_refuses_out_of_order_keys() {
        let keys = find_keys_at_depth("f", 0, 2);
        let (low, high) = if keys[0] < keys[1] {
            (&keys[0], &keys[1])
        } else {
            (&keys[1], &keys[0])
        };
        let mut builder = Builder::new();
        let root = builder.node(
            None,
            &[
                (high.clone(), Cid::for_bytes(b"h"), None),
                (low.clone(), Cid::for_bytes(b"l"), None),
            ],
        );
        let blocks = builder.blocks.clone();
        let get = |cid: Cid| blocks.get(&cid).map(Vec::as_slice);
        assert!(matches!(lookup(&get, root, low), Err(Error::Mst(_))));
        assert!(collect_records(&get, root).is_err());
    }
}
