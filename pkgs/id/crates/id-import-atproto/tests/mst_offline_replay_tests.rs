//! Defensive offline-replay integration tests for `id_import_atproto::mst`.
//!
//! Covers multi-layer MST deterministic replay and lookup consistency, mixed-layer
//! and inverted-subtree layer rejection, prefix-compression overflow/negative/UTF-8
//! rejection, duplicate/descending key and cross-subtree ordering checks, lookup
//! max-depth enforcement on chained empty nodes, incomplete proofs and corrupted
//! DAG-CBOR blocks, malformed node structures, and multi-byte UTF-8 prefix splits.
//!
//! Refs #13787, #3447

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_import_atproto::cbor::Value;
use id_import_atproto::cid::Cid;
use id_import_atproto::error::Error;
use id_import_atproto::mst::{collect_records, key_depth, lookup};

struct TestBuilder {
    blocks: BTreeMap<Cid, Vec<u8>>,
}

impl TestBuilder {
    fn new() -> Self {
        Self {
            blocks: BTreeMap::new(),
        }
    }

    fn store_value(&mut self, value: &Value) -> Cid {
        let bytes = value.encode_canonical().unwrap();
        let cid = Cid::for_bytes(&bytes);
        self.blocks.insert(cid, bytes);
        cid
    }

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
                ("p".to_string(), Value::Int(i64::try_from(prefix).unwrap())),
                (
                    "k".to_string(),
                    Value::Bytes(key.as_bytes()[prefix..].to_vec()),
                ),
                ("v".to_string(), Value::Link(*value)),
                ("t".to_string(), right.map_or(Value::Null, Value::Link)),
            ]));
            prev = key.clone();
        }
        self.store_value(&Value::Map(vec![
            ("l".to_string(), left.map_or(Value::Null, Value::Link)),
            ("e".to_string(), Value::Array(encoded)),
        ]))
    }

    fn build(&mut self, records: &[(String, Cid)]) -> Cid {
        fn build_level(b: &mut TestBuilder, records: &[(String, Cid)]) -> Option<Cid> {
            if records.is_empty() {
                return None;
            }
            let max_depth = records.iter().map(|(k, _)| key_depth(k)).max().unwrap();
            let root_entries: Vec<&(String, Cid)> = records
                .iter()
                .filter(|(k, _)| key_depth(k) == max_depth)
                .collect();
            let mut left_records: Vec<(String, Cid)> = Vec::new();
            let mut right_groups: Vec<Vec<(String, Cid)>> = vec![Vec::new(); root_entries.len()];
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
        build_level(self, records).unwrap_or_else(|| self.node(None, &[]))
    }
}

fn find_keys_at_depth(tag: &str, depth: u32, count: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut idx = 0u32;
    while out.len() < count {
        let key = format!("app.bsky.feed.post/{tag}{idx}");
        if key_depth(&key) == depth {
            out.push(key);
        }
        idx += 1;
    }
    out
}

#[test]
fn offline_replay_multi_layer_mst_collect_and_lookup_are_deterministic_and_consistent() {
    let mut keys = find_keys_at_depth("r0_", 0, 3);
    keys.extend(find_keys_at_depth("r1_", 1, 2));
    keys.extend(find_keys_at_depth("r2_", 2, 1));
    keys.sort();
    let records: Vec<(String, Cid)> = keys
        .iter()
        .map(|k| (k.clone(), Cid::for_bytes(k.as_bytes())))
        .collect();

    let mut builder = TestBuilder::new();
    let root = builder.build(&records);
    let blocks = builder.blocks;
    let get = |cid: Cid| blocks.get(&cid).map(Vec::as_slice);

    let first = collect_records(&get, root).unwrap();
    let second = collect_records(&get, root).unwrap();
    assert_eq!(first, second);
    assert_eq!(first.len(), records.len());

    for (key, cid) in &records {
        assert_eq!(first.get(key), Some(cid));
        assert_eq!(lookup(&get, root, key).unwrap(), Some(*cid));
        assert_eq!(lookup(&get, root, &format!("{key}_missing")).unwrap(), None);
    }
}

#[test]
fn offline_replay_mixed_layer_node_and_inverted_subtree_layer_fail_closed() {
    let k0 = find_keys_at_depth("mix0_", 0, 1).pop().unwrap();
    let k1 = find_keys_at_depth("mix1_", 1, 1).pop().unwrap();
    let mut ordered = vec![k0, k1];
    ordered.sort();

    let mut builder = TestBuilder::new();
    let mixed_root = builder.node(
        None,
        &[
            (ordered[0].clone(), Cid::for_bytes(b"v0"), None),
            (ordered[1].clone(), Cid::for_bytes(b"v1"), None),
        ],
    );
    let blocks = builder.blocks;
    let get = |cid: Cid| blocks.get(&cid).map(Vec::as_slice);
    assert!(matches!(
        collect_records(&get, mixed_root),
        Err(Error::Mst(_))
    ));
    assert!(matches!(
        lookup(&get, mixed_root, &ordered[0]),
        Err(Error::Mst(_))
    ));

    // Subtree at same depth as parent (depth 1 under depth 1) must fail closed.
    let mut d1_keys = find_keys_at_depth("inv_", 1, 2);
    d1_keys.sort();
    let mut inv_builder = TestBuilder::new();
    let child = inv_builder.node(None, &[(d1_keys[0].clone(), Cid::for_bytes(b"c"), None)]);
    let parent = inv_builder.node(
        Some(child),
        &[(d1_keys[1].clone(), Cid::for_bytes(b"p"), None)],
    );
    let inv_blocks = inv_builder.blocks;
    let get_inv = |cid: Cid| inv_blocks.get(&cid).map(Vec::as_slice);
    assert!(matches!(
        collect_records(&get_inv, parent),
        Err(Error::Mst(_))
    ));
    assert!(matches!(
        lookup(&get_inv, parent, &d1_keys[0]),
        Err(Error::Mst(_))
    ));
}

#[test]
fn offline_replay_prefix_overflow_negative_prefix_and_invalid_utf8_key_fail_closed() {
    let val_cid = Cid::for_bytes(b"record");
    let make_single_entry_node = |p: i64, k: Vec<u8>| -> (Cid, BTreeMap<Cid, Vec<u8>>) {
        let mut b = TestBuilder::new();
        let root = b.store_value(&Value::Map(vec![
            ("l".to_string(), Value::Null),
            (
                "e".to_string(),
                Value::Array(vec![Value::Map(vec![
                    ("p".to_string(), Value::Int(p)),
                    ("k".to_string(), Value::Bytes(k)),
                    ("v".to_string(), Value::Link(val_cid)),
                    ("t".to_string(), Value::Null),
                ])]),
            ),
        ]));
        (root, b.blocks)
    };

    // Prefix length 1 on the very first entry (prev_key.len() == 0) overflows.
    let (r_over, b_over) = make_single_entry_node(1, b"abc".to_vec());
    let g_over = |cid: Cid| b_over.get(&cid).map(Vec::as_slice);
    assert!(matches!(
        collect_records(&g_over, r_over),
        Err(Error::Mst(_))
    ));
    assert!(matches!(lookup(&g_over, r_over, "abc"), Err(Error::Mst(_))));

    // Negative prefix length fails closed.
    let (r_neg, b_neg) = make_single_entry_node(-1, b"abc".to_vec());
    let g_neg = |cid: Cid| b_neg.get(&cid).map(Vec::as_slice);
    assert!(matches!(collect_records(&g_neg, r_neg), Err(Error::Mst(_))));
    assert!(matches!(lookup(&g_neg, r_neg, "abc"), Err(Error::Mst(_))));

    // Non-UTF-8 key bytes fail closed.
    let (r_utf8, b_utf8) = make_single_entry_node(0, vec![0xFF, 0xFE]);
    let g_utf8 = |cid: Cid| b_utf8.get(&cid).map(Vec::as_slice);
    assert!(matches!(
        collect_records(&g_utf8, r_utf8),
        Err(Error::Mst(_))
    ));
    assert!(matches!(lookup(&g_utf8, r_utf8, "a"), Err(Error::Mst(_))));
}

#[test]
fn offline_replay_duplicate_and_cross_subtree_out_of_order_keys() {
    let k0 = find_keys_at_depth("dup_", 0, 1).pop().unwrap();
    let mut dup_builder = TestBuilder::new();
    let dup_root = dup_builder.node(
        None,
        &[
            (k0.clone(), Cid::for_bytes(b"1"), None),
            (k0.clone(), Cid::for_bytes(b"2"), None),
        ],
    );
    let dup_blocks = dup_builder.blocks;
    let get_dup = |cid: Cid| dup_blocks.get(&cid).map(Vec::as_slice);
    assert!(matches!(
        collect_records(&get_dup, dup_root),
        Err(Error::Mst(_))
    ));
    assert!(matches!(
        lookup(&get_dup, dup_root, &k0),
        Err(Error::Mst(_))
    ));

    // Cross-subtree violation: a depth-0 key greater than the depth-1 root key
    // is placed illegally into the root's LEFT subtree.
    let root_key = find_keys_at_depth("a_root_", 1, 1).pop().unwrap();
    let misplaced_child_key = find_keys_at_depth("z_child_", 0, 1).pop().unwrap();
    assert!(misplaced_child_key > root_key);

    let mut bad_builder = TestBuilder::new();
    let bad_left = bad_builder.node(None, &[(misplaced_child_key, Cid::for_bytes(b"bad"), None)]);
    let bad_root = bad_builder.node(Some(bad_left), &[(root_key, Cid::for_bytes(b"ok"), None)]);
    let bad_blocks = bad_builder.blocks;
    let get_bad = |cid: Cid| bad_blocks.get(&cid).map(Vec::as_slice);
    assert!(matches!(
        collect_records(&get_bad, bad_root),
        Err(Error::Mst(_))
    ));
}

#[test]
fn offline_replay_lookup_enforces_max_path_depth_on_chained_empty_nodes() {
    let mut builder = TestBuilder::new();
    let mut cur = builder.node(None, &[]);
    // Chain 131 empty nodes (> MAX_LOOKUP_NODES = 130) via left pointers.
    for _ in 0..131 {
        cur = builder.node(Some(cur), &[]);
    }
    let blocks = builder.blocks;
    let get = |cid: Cid| blocks.get(&cid).map(Vec::as_slice);

    let err = lookup(&get, cur, "app.bsky.feed.post/probe").unwrap_err();
    match err {
        Error::Mst(msg) => assert!(msg.contains("130"), "unexpected error message: {msg}"),
        other => panic!("expected Error::Mst, got {other}"),
    }
}

#[test]
fn offline_replay_incomplete_proof_and_corrupted_cbor_block_fail_closed() {
    let child_key = find_keys_at_depth("a_leaf_", 0, 1).pop().unwrap();
    let root_key = find_keys_at_depth("z_root_", 1, 1).pop().unwrap();
    assert!(child_key < root_key);

    let mut builder = TestBuilder::new();
    let child_cid = builder.node(None, &[(child_key.clone(), Cid::for_bytes(b"leaf"), None)]);
    let root_cid = builder.node(
        Some(child_cid),
        &[(root_key.clone(), Cid::for_bytes(b"root"), None)],
    );

    // Drop child block: root key lookup still succeeds, but child key must error (not None).
    let mut incomplete = builder.blocks.clone();
    incomplete.remove(&child_cid);
    let get_inc = |cid: Cid| incomplete.get(&cid).map(Vec::as_slice);
    assert!(lookup(&get_inc, root_cid, &root_key).unwrap().is_some());
    assert!(matches!(
        lookup(&get_inc, root_cid, &child_key),
        Err(Error::Mst(_))
    ));
    assert!(matches!(
        collect_records(&get_inc, root_cid),
        Err(Error::Mst(_))
    ));

    // Replace child block with truncated/invalid DAG-CBOR bytes.
    let mut corrupt = builder.blocks;
    corrupt.insert(child_cid, vec![0xBF, 0x61, 0x65]);
    let get_corrupt = |cid: Cid| corrupt.get(&cid).map(Vec::as_slice);
    assert!(matches!(
        lookup(&get_corrupt, root_cid, &child_key),
        Err(Error::Mst(_))
    ));
    assert!(matches!(
        collect_records(&get_corrupt, root_cid),
        Err(Error::Mst(_))
    ));
}

#[test]
fn offline_replay_malformed_node_structure_fails_closed() {
    let mut b1 = TestBuilder::new();
    let no_e = b1.store_value(&Value::Map(vec![("l".to_string(), Value::Null)]));
    let g1 = |cid: Cid| b1.blocks.get(&cid).map(Vec::as_slice);
    assert!(matches!(collect_records(&g1, no_e), Err(Error::Mst(_))));
    assert!(matches!(lookup(&g1, no_e, "a"), Err(Error::Mst(_))));

    let mut b2 = TestBuilder::new();
    let bad_e = b2.store_value(&Value::Map(vec![
        ("l".to_string(), Value::Null),
        ("e".to_string(), Value::Int(7)),
    ]));
    let g2 = |cid: Cid| b2.blocks.get(&cid).map(Vec::as_slice);
    assert!(matches!(collect_records(&g2, bad_e), Err(Error::Mst(_))));
    assert!(matches!(lookup(&g2, bad_e, "a"), Err(Error::Mst(_))));

    let mut b3 = TestBuilder::new();
    let bad_left = b3.store_value(&Value::Map(vec![
        ("l".to_string(), Value::Int(99)),
        ("e".to_string(), Value::Array(Vec::new())),
    ]));
    let g3 = |cid: Cid| b3.blocks.get(&cid).map(Vec::as_slice);
    assert!(matches!(collect_records(&g3, bad_left), Err(Error::Mst(_))));
    assert!(matches!(lookup(&g3, bad_left, "a"), Err(Error::Mst(_))));
}

#[test]
fn offline_replay_multibyte_utf8_prefix_split_and_key_depth_determinism() {
    // Find two keys with multi-byte UTF-8 characters sharing a partial byte prefix
    // (0xE2, 0x9C) at depth 0 so prefix compression splits mid-codepoint.
    let mut k_a = None;
    let mut k_b = None;
    for i in 0..200u32 {
        let a = format!("app.bsky.feed.post/u{i}_\u{2700}");
        let b = format!("app.bsky.feed.post/u{i}_\u{2701}");
        if key_depth(&a) == 0 && key_depth(&b) == 0 {
            k_a = Some(a);
            k_b = Some(b);
            break;
        }
    }
    let ka = k_a.unwrap();
    let kb = k_b.unwrap();
    assert_eq!(key_depth(&ka), key_depth(&ka));
    assert_eq!(key_depth(&kb), key_depth(&kb));
    assert!(ka < kb);

    let ca = Cid::for_bytes(ka.as_bytes());
    let cb = Cid::for_bytes(kb.as_bytes());
    let mut builder = TestBuilder::new();
    let root = builder.node(None, &[(ka.clone(), ca, None), (kb.clone(), cb, None)]);
    let blocks = builder.blocks;
    let get = |cid: Cid| blocks.get(&cid).map(Vec::as_slice);

    let collected = collect_records(&get, root).unwrap();
    assert_eq!(collected.get(&ka), Some(&ca));
    assert_eq!(collected.get(&kb), Some(&cb));
    assert_eq!(lookup(&get, root, &ka).unwrap(), Some(ca));
    assert_eq!(lookup(&get, root, &kb).unwrap(), Some(cb));
}
