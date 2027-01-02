//! Offline-replay verification tests for [`id_core::schema_version_reader`]
//! (Refs #3447, IDEA-0507).
//!
//! Covers defensive offline-replay invariants for [`read_resource`],
//! [`UnresolvedResource`], [`UnresolvedSet`], [`SchemaSupport`], and
//! [`RetryHint`]: exact opaque-byte and BLAKE3 digest preservation, boundary
//! and `u64::MAX` version classification, strict namespace isolation,
//! idempotent retention across repeated keeps and no-op retries, multi-stage
//! incremental resolution across namespaces, and shifted-window retention.

use std::error::Error;
use std::ops::RangeInclusive;

use id_core::schema_version_reader::{
    ReadOutcome, RetryHint, SchemaSupport, UnresolvedResource, UnresolvedSet, read_resource,
};

type TestResult = Result<(), Box<dyn Error>>;

fn support(namespace: &str, versions: RangeInclusive<u64>) -> SchemaSupport {
    SchemaSupport {
        namespace: namespace.to_owned(),
        versions,
    }
}

fn expect_unresolved(outcome: ReadOutcome) -> Result<UnresolvedResource, Box<dyn Error>> {
    match outcome {
        ReadOutcome::Unresolved(resource) => Ok(resource),
        ReadOutcome::Resolved { version } => {
            Err(format!("expected Unresolved, got Resolved({version})").into())
        }
    }
}

#[test]
fn offline_replay_preserves_exact_opaque_bytes_and_blake3_digest_for_future_versions() -> TestResult
{
    let host = support("notes", 1..=3);
    let payloads: [&[u8]; 2] = [b"\x00\xff\xfe\xa1future-cbor\x00payload", b""];

    for (idx, payload) in payloads.iter().enumerate() {
        let version = 4_u64 + u64::try_from(idx)?;
        let resource = expect_unresolved(read_resource("notes", version, payload, &host))?;
        assert_eq!(resource.namespace(), "notes");
        assert_eq!(resource.version(), version);
        assert_eq!(resource.original(), *payload);
        assert_eq!(resource.reencode().as_slice(), *payload);
        assert_eq!(resource.digest(), blake3::hash(payload).as_bytes());
        assert_eq!(
            resource.retry(),
            RetryHint::NewerHost {
                needs: version,
                reads_up_to: 3,
            }
        );
    }
    Ok(())
}

#[test]
fn offline_replay_classifies_boundary_and_u64_max_versions_accurately() -> TestResult {
    let host = support("notes", 2..=5);

    assert_eq!(
        read_resource("notes", 2, b"v2", &host),
        ReadOutcome::Resolved { version: 2 }
    );
    assert_eq!(
        read_resource("notes", 5, b"v5", &host),
        ReadOutcome::Resolved { version: 5 }
    );

    for old_version in [0_u64, 1_u64] {
        let res = expect_unresolved(read_resource("notes", old_version, b"old", &host))?;
        assert_eq!(
            res.retry(),
            RetryHint::Migration {
                from: old_version,
                oldest_read: 2,
            }
        );
    }

    for future_version in [6_u64, u64::MAX] {
        let res = expect_unresolved(read_resource("notes", future_version, b"new", &host))?;
        assert_eq!(
            res.retry(),
            RetryHint::NewerHost {
                needs: future_version,
                reads_up_to: 5,
            }
        );
    }
    Ok(())
}

#[test]
fn offline_replay_isolates_foreign_and_case_mismatched_namespaces() -> TestResult {
    let host = support("notes", 1..=10);

    for foreign_ns in ["Notes", "NOTES", "notes ", " notes", "", "chat"] {
        let res = expect_unresolved(read_resource(foreign_ns, 3, b"payload", &host))?;
        assert_eq!(res.namespace(), foreign_ns);
        assert_eq!(res.version(), 3);
        assert_eq!(
            res.retry(),
            RetryHint::NewerHost {
                needs: 3,
                reads_up_to: 0,
            }
        );
    }
    Ok(())
}

#[test]
fn offline_replay_unresolved_set_is_idempotent_across_repeated_keeps_and_empty_retries()
-> TestResult {
    let host = support("notes", 1..=3);
    let mut set = UnresolvedSet::new();
    assert!(set.is_empty());

    for _ in 0..4 {
        let res = expect_unresolved(read_resource("notes", 7, b"future-record", &host))?;
        set.keep(res);
    }
    assert_eq!(set.len(), 1);
    assert!(!set.is_empty());

    assert!(set.retry(&host).is_empty());
    assert_eq!(set.len(), 1);

    assert!(set.retry(&support("other", 1..=100)).is_empty());
    assert_eq!(set.len(), 1);

    let resolved = set.retry(&support("notes", 1..=7));
    assert_eq!(resolved, vec![(7, b"future-record".to_vec())]);
    assert!(set.is_empty());
    Ok(())
}

#[test]
fn offline_replay_multi_stage_retry_resolves_incrementally_and_preserves_foreign_entries()
-> TestResult {
    let notes_v1 = support("notes", 1..=3);
    let mut set = UnresolvedSet::new();

    for (ns, ver, bytes) in [
        ("notes", 4_u64, b"n4".as_slice()),
        ("notes", 6_u64, b"n6".as_slice()),
        ("notes", 9_u64, b"n9".as_slice()),
        ("tasks", 2_u64, b"t2".as_slice()),
    ] {
        set.keep(expect_unresolved(read_resource(ns, ver, bytes, &notes_v1))?);
    }
    assert_eq!(set.len(), 4);

    let mut stage1 = set.retry(&support("notes", 1..=6));
    stage1.sort();
    assert_eq!(stage1, vec![(4, b"n4".to_vec()), (6, b"n6".to_vec())]);
    assert_eq!(set.len(), 2);

    let stage2 = set.retry(&support("tasks", 1..=2));
    assert_eq!(stage2, vec![(2, b"t2".to_vec())]);
    assert_eq!(set.len(), 1);

    let stage3 = set.retry(&support("notes", 1..=9));
    assert_eq!(stage3, vec![(9, b"n9".to_vec())]);
    assert!(set.is_empty());
    Ok(())
}

#[test]
fn offline_replay_retains_entries_across_shifted_support_windows_until_covered() -> TestResult {
    let initial = support("notes", 3..=5);
    let mut set = UnresolvedSet::new();

    let older = expect_unresolved(read_resource("notes", 2, b"legacy-v2", &initial))?;
    assert_eq!(
        older.retry(),
        RetryHint::Migration {
            from: 2,
            oldest_read: 3,
        }
    );
    let newer = expect_unresolved(read_resource("notes", 7, b"future-v7", &initial))?;
    assert_eq!(
        newer.retry(),
        RetryHint::NewerHost {
            needs: 7,
            reads_up_to: 5,
        }
    );

    set.keep(older);
    set.keep(newer);
    assert_eq!(set.len(), 2);

    // Shifted window covers neither v2 nor v7; nothing may be dropped.
    assert!(set.retry(&support("notes", 4..=6)).is_empty());
    assert_eq!(set.len(), 2);

    // Widening downward resolves v2 while preserving v7.
    assert_eq!(
        set.retry(&support("notes", 2..=6)),
        vec![(2, b"legacy-v2".to_vec())]
    );
    assert_eq!(set.len(), 1);

    // Widening upward resolves v7.
    assert_eq!(
        set.retry(&support("notes", 2..=7)),
        vec![(7, b"future-v7".to_vec())]
    );
    assert!(set.is_empty());
    Ok(())
}
