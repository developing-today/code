//! Spec-derived test table for `id_core::schema_version_reader` (Refs #20793, #20785).

use id_core::schema_version_reader::{
    ReadOutcome, RetryHint, SchemaSupport, UnresolvedSet, read_resource,
};

fn support(namespace: &str, start: u64, end: u64) -> SchemaSupport {
    SchemaSupport {
        namespace: namespace.to_owned(),
        versions: start..=end,
    }
}

#[test]
fn schema_version_reader_outcome_and_hint_table() -> Result<(), String> {
    let sup = support("notes", 2, 5);

    for v in 2..=5 {
        assert_eq!(
            read_resource("notes", v, b"known", &sup),
            ReadOutcome::Resolved { version: v },
            "version {v} must resolve"
        );
    }

    let unresolved_cases: &[(&str, &str, u64, &[u8], RetryHint)] = &[
        (
            "dropped_v0",
            "notes",
            0,
            b"v0-bytes",
            RetryHint::Migration {
                from: 0,
                oldest_read: 2,
            },
        ),
        (
            "dropped_v1",
            "notes",
            1,
            b"v1-bytes",
            RetryHint::Migration {
                from: 1,
                oldest_read: 2,
            },
        ),
        (
            "future_v6",
            "notes",
            6,
            b"\x00\x01v6-payload",
            RetryHint::NewerHost {
                needs: 6,
                reads_up_to: 5,
            },
        ),
        (
            "foreign_namespace",
            "chat",
            2,
            b"foreign-payload",
            RetryHint::NewerHost {
                needs: 2,
                reads_up_to: 0,
            },
        ),
    ];

    for &(label, ns, version, payload, expected_hint) in unresolved_cases {
        match read_resource(ns, version, payload, &sup) {
            ReadOutcome::Unresolved(res) => {
                assert_eq!(res.namespace(), ns, "{label}: namespace");
                assert_eq!(res.version(), version, "{label}: version");
                assert_eq!(res.original(), payload, "{label}: original");
                assert_eq!(res.reencode(), payload.to_vec(), "{label}: reencode");
                assert_eq!(
                    res.digest(),
                    blake3::hash(payload).as_bytes(),
                    "{label}: blake3 digest"
                );
                assert_eq!(res.retry(), expected_hint, "{label}: retry hint");
            }
            ReadOutcome::Resolved { .. } => {
                return Err(format!("{label}: expected Unresolved"));
            }
        }
    }
    Ok(())
}

#[test]
fn schema_version_reader_unresolved_set_dedup_and_retry_table() -> Result<(), String> {
    let initial = support("notes", 1, 2);
    let mut set = UnresolvedSet::new();
    assert!(set.is_empty());
    assert_eq!(set.len(), 0);

    let items: &[(&str, u64, &[u8])] = &[
        ("notes", 3, b"payload-3"),
        ("notes", 4, b"payload-4"),
        ("notes", 7, b"payload-7"),
        ("notes", 3, b"payload-3"), // duplicate bytes
        ("chat", 1, b"payload-chat-1"),
    ];

    for &(ns, ver, bytes) in items {
        if let ReadOutcome::Unresolved(res) = read_resource(ns, ver, bytes, &initial) {
            set.keep(res);
        } else {
            return Err(format!("expected unresolved for {ns}@{ver}"));
        }
    }
    assert_eq!(set.len(), 4);
    assert!(!set.is_empty());

    let mut wave1 = set.retry(&support("notes", 1, 4));
    wave1.sort();
    assert_eq!(
        wave1,
        vec![(3, b"payload-3".to_vec()), (4, b"payload-4".to_vec())]
    );
    assert_eq!(set.len(), 2);

    // Retrying with the same support drops nothing.
    assert!(set.retry(&support("notes", 1, 4)).is_empty());
    assert_eq!(set.len(), 2);

    // Widening notes resolves v7 while chat remains held.
    let wave2 = set.retry(&support("notes", 1, 10));
    assert_eq!(wave2, vec![(7, b"payload-7".to_vec())]);
    assert_eq!(set.len(), 1);

    // Supporting chat resolves the last held item.
    let wave3 = set.retry(&support("chat", 1, 1));
    assert_eq!(wave3, vec![(1, b"payload-chat-1".to_vec())]);
    assert!(set.is_empty());
    Ok(())
}
