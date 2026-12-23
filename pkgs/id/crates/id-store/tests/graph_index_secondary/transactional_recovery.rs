use super::*;

#[test]
fn value_conflict_rolls_back_atomically_and_caps_reject_oversized_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let idx = GraphIndex::open(dir.path().join("conflict.redb")).unwrap();
    let g = GRAPHS[0];

    let tt1 = TypeTimeEntry {
        graph: g,
        type_tag: b"note".to_vec(),
        created_or_seq: 10,
        subject_id: b"sub".to_vec(),
        key: AssertionKey {
            record: rec(1),
            index: 0,
        },
        summary_bytes: b"v1".to_vec(),
    };
    let w1 = WillowEntry {
        namespace_id: g,
        subspace_id: AUTHORS[0],
        path: b"/doc".to_vec(),
        timestamp: 10,
        record: rec(1),
        payload_digest: [1; 32],
        payload_len: 10,
        auth_ref: [2; 32],
    };
    let base_state = idx
        .rebuild_all(IndexBatch {
            type_time: vec![tt1.clone()],
            willow_3d: vec![w1.clone()],
            ..IndexBatch::default()
        })
        .unwrap();

    // Identical re-insert is an idempotent no-op
    assert_eq!(
        idx.append_type_time(vec![tt1.clone()]).unwrap(),
        base_state.type_time
    );
    assert_eq!(
        idx.append_willow_3d(vec![w1.clone()]).unwrap(),
        base_state.willow_3d
    );

    // Conflicting summary in append_batch (alongside a valid new author_seq row) MUST roll back ALL changes!
    let mut tt_conflict = tt1.clone();
    tt_conflict.summary_bytes = b"v2-different".to_vec();
    let err = idx
        .append_batch(IndexBatch {
            author_seq: vec![AuthorSeqEntry {
                graph: g,
                author_pk: AUTHORS[0],
                seq: 1,
                key: AssertionKey {
                    record: rec(9),
                    index: 0,
                },
            }],
            type_time: vec![tt_conflict.clone()],
            ..IndexBatch::default()
        })
        .unwrap_err();
    assert!(matches!(
        err,
        IndexError::Conflict {
            table: "type_time",
            ..
        }
    ));
    assert_eq!(err.class(), "index_conflict");
    assert_eq!(idx.verify_all().unwrap(), base_state);

    // Conflicting willow metadata also fails closed and rolls back
    let mut w_conflict = w1.clone();
    w_conflict.payload_len = 999;
    let err = idx.append_willow_3d(vec![w_conflict]).unwrap_err();
    assert!(matches!(
        err,
        IndexError::Conflict {
            table: "willow_3d",
            ..
        }
    ));
    assert_eq!(idx.verify_all().unwrap(), base_state);

    // Conflict within the same rebuild_all batch fails closed
    let err = idx
        .rebuild_all(IndexBatch {
            type_time: vec![tt1, tt_conflict],
            ..IndexBatch::default()
        })
        .unwrap_err();
    assert!(matches!(
        err,
        IndexError::Conflict {
            table: "type_time",
            ..
        }
    ));
    assert_eq!(idx.verify_all().unwrap(), base_state);

    // Input caps: exact max succeeds, max + 1 fails with ValueTooLarge
    let exact_tt = TypeTimeEntry {
        graph: g,
        type_tag: vec![b't'; MAX_TYPE_TAG_BYTES],
        created_or_seq: 20,
        subject_id: vec![b's'; MAX_SUMMARY_BYTES],
        key: AssertionKey {
            record: rec(2),
            index: 0,
        },
        summary_bytes: vec![b'v'; MAX_SUMMARY_BYTES],
    };
    idx.append_type_time(vec![exact_tt.clone()]).unwrap();
    let exact_w = WillowEntry {
        path: vec![b'p'; MAX_WILLOW_PATH_BYTES],
        record: rec(2),
        ..w1
    };
    idx.append_willow_3d(vec![exact_w.clone()]).unwrap();
    idx.verify_all().unwrap();

    for (field, bad_tt) in [
        (
            "type_tag",
            TypeTimeEntry {
                type_tag: vec![b't'; MAX_TYPE_TAG_BYTES + 1],
                ..exact_tt.clone()
            },
        ),
        (
            "subject_id",
            TypeTimeEntry {
                subject_id: vec![b's'; MAX_SUMMARY_BYTES + 1],
                ..exact_tt.clone()
            },
        ),
        (
            "summary_bytes",
            TypeTimeEntry {
                summary_bytes: vec![b'v'; MAX_SUMMARY_BYTES + 1],
                ..exact_tt
            },
        ),
    ] {
        let err = idx.append_type_time(vec![bad_tt]).unwrap_err();
        assert!(matches!(err, IndexError::ValueTooLarge { field: f, .. } if f == field));
        assert_eq!(err.class(), "value_too_large");
    }

    let err = idx
        .append_willow_3d(vec![WillowEntry {
            path: vec![b'p'; MAX_WILLOW_PATH_BYTES + 1],
            ..exact_w
        }])
        .unwrap_err();
    assert!(matches!(
        err,
        IndexError::ValueTooLarge {
            field: "willow_path",
            ..
        }
    ));
}

// ---------------------------------------------------------------------------
// 6. Willow prefix pruning, cold reopen persistence, and concurrency (#12011)
// ---------------------------------------------------------------------------

#[test]
fn willow_prefix_pruning_and_cold_reopen_preserve_integrity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prune.redb");
    let idx = GraphIndex::open(&path).unwrap();

    // Unbuilt DB rejects prune_willow_prefix with Unavailable("meta")
    assert_eq!(
        idx.prune_willow_prefix(GRAPHS[0], None, b"/chat", false, 100),
        Err(IndexError::Unavailable("meta"))
    );

    let mut entries = Vec::new();
    for (n_i, &ns) in GRAPHS.iter().enumerate() {
        for (s_i, &sub) in AUTHORS[..2].iter().enumerate() {
            for (p_i, p) in [b"/chat".as_slice(), b"/chat/1", b"/chat2"]
                .iter()
                .enumerate()
            {
                for &ts in &[10_u64, 50, 100] {
                    entries.push(WillowEntry {
                        namespace_id: ns,
                        subspace_id: sub,
                        path: p.to_vec(),
                        timestamp: ts,
                        record: rec(u8::try_from(n_i * 30 + s_i * 10 + p_i + 1).unwrap()),
                        payload_digest: [u8::try_from(ts).unwrap(); 32],
                        payload_len: ts,
                        auth_ref: [0xAB; 32],
                    });
                }
            }
        }
    }
    idx.rebuild_all(IndexBatch {
        willow_3d: entries,
        ..IndexBatch::default()
    })
    .unwrap();

    // before_timestamp == 0 prunes 0
    assert_eq!(
        idx.prune_willow_prefix(GRAPHS[0], None, b"/chat", false, 0)
            .unwrap(),
        0
    );

    // Prune exact "/chat" in (GRAPHS[0], AUTHORS[0]) before 50 -> only ts=10 removed (ts=50 kept!)
    assert_eq!(
        idx.prune_willow_prefix(GRAPHS[0], Some(AUTHORS[0]), b"/chat", true, 50)
            .unwrap(),
        1
    );
    idx.verify_all().unwrap();

    // Prune prefix "/chat/" across ALL subspaces of GRAPHS[0] before 100 -> ts=10 and ts=50 for 2 subspaces = 4 rows
    assert_eq!(
        idx.prune_willow_prefix(GRAPHS[0], None, b"/chat/", false, 100)
            .unwrap(),
        4
    );
    let state_before_close = idx.verify_all().unwrap();
    // "/chat2" and GRAPHS[1] completely untouched
    let chat2 = drain_willow_3d(
        &idx,
        &Willow3dQuery {
            namespace_id: GRAPHS[0],
            subspace_id: None,
            path_prefix: b"/chat2".to_vec(),
            exact_path: true,
            time_start: None,
            time_end: None,
            include_retracted: false,
        },
        10,
    );
    assert_eq!(chat2.len(), 6);
    let ns1_all = drain_willow_3d(
        &idx,
        &Willow3dQuery {
            namespace_id: GRAPHS[1],
            subspace_id: None,
            path_prefix: Vec::new(),
            exact_path: false,
            time_start: None,
            time_end: None,
            include_retracted: false,
        },
        100,
    );
    assert_eq!(ns1_all.len(), 18);

    // Cold reopen from disk
    drop(idx);
    let reopened = GraphIndex::open(&path).unwrap();
    assert_eq!(reopened.verify_all().unwrap(), state_before_close);
    let chat2_reopened = drain_willow_3d(
        &reopened,
        &Willow3dQuery {
            namespace_id: GRAPHS[0],
            subspace_id: None,
            path_prefix: b"/chat2".to_vec(),
            exact_path: true,
            time_start: None,
            time_end: None,
            include_retracted: false,
        },
        10,
    );
    assert_eq!(chat2_reopened, chat2);
}

#[test]
fn concurrent_append_batch_and_retract_match_serial_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let batch = generate_batch(0xC0DE_12011);
    let serial = GraphIndex::open(dir.path().join("serial.redb")).unwrap();
    let expected = serial.rebuild_all(batch.clone()).unwrap();

    let concurrent = GraphIndex::open(dir.path().join("conc.redb")).unwrap();
    concurrent.rebuild_all(IndexBatch::default()).unwrap();

    let threads = 8;
    let gate = std::sync::Barrier::new(threads);
    std::thread::scope(|scope| {
        for tid in 0..threads {
            let sub_batch = IndexBatch {
                triples: batch
                    .triples
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .cloned()
                    .collect(),
                type_time: batch
                    .type_time
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .cloned()
                    .collect(),
                author_seq: batch
                    .author_seq
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .copied()
                    .collect(),
                willow_3d: batch
                    .willow_3d
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .cloned()
                    .collect(),
                retractions: batch
                    .retractions
                    .iter()
                    .skip(tid)
                    .step_by(threads)
                    .copied()
                    .collect(),
            };
            let (idx, gate) = (&concurrent, &gate);
            scope.spawn(move || {
                gate.wait();
                idx.append_batch(sub_batch).unwrap();
            });
        }
    });

    assert_eq!(concurrent.verify_all().unwrap(), expected);
}

// ---------------------------------------------------------------------------
// 7. Full corruption, missing-table, value-bitflip, and schema-version traps
// ---------------------------------------------------------------------------
