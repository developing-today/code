#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

//! Property-based audit tests for `id_store::content_store`.
//!
//! Producer batch: `id-store-audit-content-store-20261225-174711-v1` (Refs #4405).

use std::collections::BTreeMap;
use std::future::Future;
use std::io::{self, Read};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_lite::StreamExt as _;
use id_core::id_shape::{ContentId, HashProfile, ParsePolicy};
use id_store::content_id::{raw_content_id, to_iroh_hash};
use id_store::content_store::{
    BlobBackend, ContentStore, ContentStoreConfig, ContentStoreError, DEFAULT_MAX_OBJECT_BYTES,
    Ingested,
};
use iroh_blobs::Hash;
use proptest::prelude::*;

fn block_on<F: Future>(fut: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build current-thread tokio runtime")
        .block_on(fut)
}

#[derive(Debug, Default)]
struct AuditMemoryBackend {
    blobs: Mutex<BTreeMap<Hash, Vec<u8>>>,
    has_calls: AtomicUsize,
    read_calls: AtomicUsize,
    commit_calls: AtomicUsize,
    fail_with: Option<String>,
    wrong_commit_hash: Option<Hash>,
    corrupt_read: bool,
}

impl AuditMemoryBackend {
    fn total_calls(&self) -> usize {
        self.has_calls.load(Ordering::SeqCst)
            + self.read_calls.load(Ordering::SeqCst)
            + self.commit_calls.load(Ordering::SeqCst)
    }

    fn commit_count(&self) -> usize {
        self.commit_calls.load(Ordering::SeqCst)
    }
}

impl BlobBackend for AuditMemoryBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        self.has_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(msg) = &self.fail_with {
            return Err(anyhow::anyhow!("{msg}"));
        }
        let guard = self.blobs.lock().expect("lock blobs");
        Ok(guard.contains_key(&hash))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.read_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(msg) = &self.fail_with {
            return Err(anyhow::anyhow!("{msg}"));
        }
        let guard = self.blobs.lock().expect("lock blobs");
        let Some(mut bytes) = guard.get(&hash).cloned() else {
            return Ok(None);
        };
        if self.corrupt_read {
            if let Some(first) = bytes.first_mut() {
                *first ^= 0xff;
            } else {
                bytes.push(0x01);
            }
        }
        Ok(Some(bytes))
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        self.commit_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(msg) = &self.fail_with {
            return Err(anyhow::anyhow!("{msg}"));
        }
        let hash = Hash::new(&bytes);
        let mut guard = self.blobs.lock().expect("lock blobs");
        guard.insert(hash, bytes);
        Ok(self.wrong_commit_hash.unwrap_or(hash))
    }
}

struct FlakyReader<'a> {
    data: &'a [u8],
    pos: usize,
    inject_interrupted: bool,
    fail_after_first: bool,
    interrupted_once: bool,
}

impl Read for FlakyReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.inject_interrupted && !self.interrupted_once {
            self.interrupted_once = true;
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "simulated EINTR",
            ));
        }
        if self.fail_after_first && self.pos > 0 {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "simulated mid-stream IO failure",
            ));
        }
        if self.pos >= self.data.len() {
            return Ok(0);
        }
        let remaining = &self.data[self.pos..];
        let to_copy = remaining.len().min(buf.len()).min(17);
        buf[..to_copy].copy_from_slice(&remaining[..to_copy]);
        self.pos += to_copy;
        Ok(to_copy)
    }
}

proptest! {
    #[test]
    fn prop_sync_and_async_ingest_roundtrip_and_idempotency(
        payload_a in proptest::collection::vec(any::<u8>(), 0..=2048),
        payload_b in proptest::collection::vec(any::<u8>(), 0..=2048),
    ) {
        block_on(async move {
            let store = ContentStore::new(AuditMemoryBackend::default(), ContentStoreConfig::default());
            let id_a = raw_content_id(&payload_a);
            let len_a = u64::try_from(payload_a.len()).expect("len fits u64");

            assert!(!store.contains(&id_a).await.expect("contains before ingest"));
            assert_eq!(store.get(&id_a).await.expect("get before ingest"), None);

            // Sync ingest stores newly_stored = true.
            let first = store
                .ingest(&id_a, len_a, io::Cursor::new(&payload_a))
                .await
                .expect("first sync ingest");
            assert_eq!(
                first,
                Ingested {
                    id: id_a,
                    bytes: len_a,
                    newly_stored: true,
                }
            );
            assert!(store.contains(&id_a).await.expect("contains after ingest"));
            assert_eq!(
                store.get(&id_a).await.expect("get after ingest"),
                Some(payload_a.clone())
            );
            assert_eq!(store.backend().commit_count(), 1);

            // Re-ingesting the same content via async stream is idempotent and does not re-commit.
            let second = store
                .ingest_stream(&id_a, len_a, io::Cursor::new(&payload_a))
                .await
                .expect("idempotent async ingest");
            assert_eq!(
                second,
                Ingested {
                    id: id_a,
                    bytes: len_a,
                    newly_stored: false,
                }
            );
            assert_eq!(store.backend().commit_count(), 1);

            // Distinct payload_b via async ingest commits iff distinct from payload_a.
            let id_b = raw_content_id(&payload_b);
            let len_b = u64::try_from(payload_b.len()).expect("len fits u64");
            let res_b = store
                .ingest_stream(&id_b, len_b, io::Cursor::new(&payload_b))
                .await
                .expect("async ingest b");
            assert_eq!(res_b.newly_stored, id_b != id_a);
            assert_eq!(
                store.get(&id_b).await.expect("get b"),
                Some(payload_b)
            );
        });
    }

    #[test]
    fn prop_length_boundary_truncated_overlong_and_resource_limit_never_commit(
        payload in proptest::collection::vec(any::<u8>(), 1..=512),
        extra in proptest::collection::vec(any::<u8>(), 1..=64),
        cut_seed in any::<usize>(),
    ) {
        block_on(async move {
            let id = raw_content_id(&payload);
            let declared_len = u64::try_from(payload.len()).expect("len fits u64");

            // 1. Declared length over max_object_bytes fails before touching backend.
            let tight_cfg = ContentStoreConfig {
                policy: ParsePolicy::ALL,
                max_object_bytes: declared_len - 1,
            };
            let tight_store = ContentStore::new(AuditMemoryBackend::default(), tight_cfg);
            let err_sync = tight_store
                .ingest(&id, declared_len, io::Cursor::new(&payload))
                .await
                .err()
                .expect("sync resource limit error");
            assert_eq!(err_sync.class(), "resource_limit");
            let err_async = tight_store
                .ingest_stream(&id, declared_len, io::Cursor::new(&payload))
                .await
                .err()
                .expect("async resource limit error");
            assert_eq!(err_async.class(), "resource_limit");
            assert_eq!(tight_store.backend().total_calls(), 0);

            // 2. Truncated stream (sync & async) never commits.
            let store = ContentStore::new(AuditMemoryBackend::default(), ContentStoreConfig::default());
            let cut = cut_seed % payload.len();
            let short = &payload[..cut];
            let expected_received = u64::try_from(cut).expect("cut fits u64");

            let trunc_sync = store
                .ingest(&id, declared_len, io::Cursor::new(short))
                .await
                .err()
                .expect("sync truncated error");
            assert_eq!(trunc_sync.class(), "truncated");
            assert!(matches!(
                trunc_sync,
                ContentStoreError::Truncated { declared, received }
                    if declared == declared_len && received == expected_received
            ));

            let trunc_async = store
                .ingest_stream(&id, declared_len, io::Cursor::new(short))
                .await
                .err()
                .expect("async truncated error");
            assert_eq!(trunc_async.class(), "truncated");
            assert!(matches!(
                trunc_async,
                ContentStoreError::Truncated { declared, received }
                    if declared == declared_len && received == expected_received
            ));

            // 3. Overlong stream (sync & async) never commits.
            let mut long = payload.clone();
            long.extend_from_slice(&extra);

            let over_sync = store
                .ingest(&id, declared_len, io::Cursor::new(&long))
                .await
                .err()
                .expect("sync overlong error");
            assert_eq!(over_sync.class(), "overlong");
            assert!(matches!(
                over_sync,
                ContentStoreError::Overlong { declared } if declared == declared_len
            ));

            let over_async = store
                .ingest_stream(&id, declared_len, io::Cursor::new(&long))
                .await
                .err()
                .expect("async overlong error");
            assert_eq!(over_async.class(), "overlong");
            assert!(matches!(
                over_async,
                ContentStoreError::Overlong { declared } if declared == declared_len
            ));

            assert_eq!(store.backend().commit_count(), 0);
            assert!(!store.contains(&id).await.expect("contains after failures"));
        });
    }

    #[test]
    fn prop_digest_mismatch_never_commits_sync_or_async(
        payload in proptest::collection::vec(any::<u8>(), 1..=512),
        flip_seed in any::<usize>(),
        flip_mask in 1u8..=u8::MAX,
    ) {
        block_on(async move {
            let mut mutated = payload.clone();
            let idx = flip_seed % mutated.len();
            mutated[idx] ^= flip_mask;
            let wrong_id = raw_content_id(&mutated);
            let declared_len = u64::try_from(payload.len()).expect("len fits u64");

            let store = ContentStore::new(AuditMemoryBackend::default(), ContentStoreConfig::default());

            let err_sync = store
                .ingest(&wrong_id, declared_len, io::Cursor::new(&payload))
                .await
                .err()
                .expect("sync digest mismatch");
            assert_eq!(err_sync.class(), "digest_mismatch");

            let err_async = store
                .ingest_stream(&wrong_id, declared_len, io::Cursor::new(&payload))
                .await
                .err()
                .expect("async digest mismatch");
            assert_eq!(err_async.class(), "digest_mismatch");

            assert_eq!(store.backend().commit_count(), 0);
            assert!(!store.contains(&wrong_id).await.expect("contains wrong_id"));
        });
    }

    #[test]
    fn prop_profile_and_policy_rejection_before_backend(
        payload in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        block_on(async move {
            // The Atlas profile is defined over UTF-8 text
            // (id_shape.rs: `AtlasChunkSha256Utf8` rejects non-UTF-8
            // input in `ContentId::of_bytes`), so an atlas ID can only
            // be constructed from UTF-8 bytes. Normalise the arbitrary
            // payload to valid UTF-8 before constructing any IDs.
            let payload: Vec<u8> = String::from_utf8_lossy(&payload).into_owned().into_bytes();
            let declared_len = u64::try_from(payload.len()).expect("len fits u64");

            // 1. Non-Iroh profile ID is unstorable across all operations without backend calls.
            let atlas_id = ContentId::of_bytes(HashProfile::AtlasChunkSha256Utf8, &payload)
                .expect("construct atlas content id");
            let store = ContentStore::new(AuditMemoryBackend::default(), ContentStoreConfig::default());

            assert_eq!(
                store.contains(&atlas_id).await.err().expect("contains unstorable").class(),
                "profile_mismatch"
            );
            assert_eq!(
                store.get(&atlas_id).await.err().expect("get unstorable").class(),
                "profile_mismatch"
            );
            assert_eq!(
                store.read_range(&atlas_id, 0, declared_len).await.err().expect("read_range unstorable").class(),
                "profile_mismatch"
            );
            assert_eq!(
                store.ingest(&atlas_id, declared_len, io::Cursor::new(&payload)).await.err().expect("ingest unstorable").class(),
                "profile_mismatch"
            );
            assert_eq!(
                store.ingest_stream(&atlas_id, declared_len, io::Cursor::new(&payload)).await.err().expect("ingest_stream unstorable").class(),
                "profile_mismatch"
            );
            assert_eq!(store.backend().total_calls(), 0);

            // 2. Policy excluding raw-blake3-256 rejects valid Iroh IDs before backend calls.
            let raw_id = raw_content_id(&payload);
            let restricted = ContentStore::new(
                AuditMemoryBackend::default(),
                ContentStoreConfig {
                    policy: ParsePolicy::only(HashProfile::AtlasChunkSha256Utf8),
                    max_object_bytes: DEFAULT_MAX_OBJECT_BYTES,
                },
            );
            assert_eq!(
                restricted.contains(&raw_id).await.err().expect("contains unsupported").class(),
                "unsupported_profile"
            );
            assert_eq!(
                restricted.get(&raw_id).await.err().expect("get unsupported").class(),
                "unsupported_profile"
            );
            assert_eq!(
                restricted.read_range(&raw_id, 0, declared_len).await.err().expect("read_range unsupported").class(),
                "unsupported_profile"
            );
            assert_eq!(
                restricted.ingest(&raw_id, declared_len, io::Cursor::new(&payload)).await.err().expect("ingest unsupported").class(),
                "unsupported_profile"
            );
            assert_eq!(
                restricted.ingest_stream(&raw_id, declared_len, io::Cursor::new(&payload)).await.err().expect("ingest_stream unsupported").class(),
                "unsupported_profile"
            );
            assert_eq!(restricted.backend().total_calls(), 0);
        });
    }

    #[test]
    fn prop_default_read_range_clipping_and_empty_windows(
        payload in proptest::collection::vec(any::<u8>(), 0..=1024),
        start in prop_oneof![0u64..=1200, Just(u64::MAX)],
        end_exclusive in prop_oneof![0u64..=1200, Just(u64::MAX)],
    ) {
        block_on(async move {
            let store = ContentStore::new(AuditMemoryBackend::default(), ContentStoreConfig::default());
            let id = raw_content_id(&payload);
            let len = u64::try_from(payload.len()).expect("len fits u64");

            // Absent object yields Ok(None).
            assert!(
                store
                    .read_range(&id, start, end_exclusive)
                    .await
                    .expect("absent read_range")
                    .is_none()
            );

            store
                .ingest(&id, len, io::Cursor::new(&payload))
                .await
                .expect("ingest payload");

            let mut stream = store
                .read_range(&id, start, end_exclusive)
                .await
                .expect("present read_range")
                .expect("stream exists");
            let mut collected = Vec::new();
            while let Some(chunk) = stream.next().await {
                collected.extend_from_slice(&chunk.expect("chunk ok"));
            }

            let expected: &[u8] = if start >= end_exclusive || start >= len {
                &[]
            } else {
                let s = usize::try_from(start).expect("start fits usize");
                let e = usize::try_from(end_exclusive.min(len)).expect("end fits usize");
                &payload[s..e]
            };
            assert_eq!(collected.as_slice(), expected);
        });
    }

    #[test]
    fn prop_backend_mismatch_corrupt_read_and_io_error_classes(
        payload in proptest::collection::vec(any::<u8>(), 2..=256),
    ) {
        block_on(async move {
            let id = raw_content_id(&payload);
            let len = u64::try_from(payload.len()).expect("len fits u64");
            let expected_hash = to_iroh_hash(&id).expect("valid iroh hash");

            // 1. Interrupted reader retries and succeeds.
            let ok_store = ContentStore::new(AuditMemoryBackend::default(), ContentStoreConfig::default());
            let flaky_ok = FlakyReader {
                data: &payload,
                pos: 0,
                inject_interrupted: true,
                fail_after_first: false,
                interrupted_once: false,
            };
            let ingested = ok_store
                .ingest(&id, len, flaky_ok)
                .await
                .expect("EINTR retries and succeeds");
            assert!(ingested.newly_stored);

            // 2. Non-Interrupted IO error fails with class "io" and never commits.
            let io_store = ContentStore::new(AuditMemoryBackend::default(), ContentStoreConfig::default());
            let flaky_err = FlakyReader {
                data: &payload,
                pos: 0,
                inject_interrupted: false,
                fail_after_first: true,
                interrupted_once: false,
            };
            let io_err = io_store
                .ingest(&id, len, flaky_err)
                .await
                .err()
                .expect("mid-stream IO error");
            assert_eq!(io_err.class(), "io");
            assert_eq!(io_store.backend().commit_count(), 0);

            // 3. Backend returning a mismatched hash fails with BackendMismatch.
            let mut alt_payload = payload.clone();
            alt_payload[0] ^= 0xff;
            let wrong_hash = Hash::new(&alt_payload);
            let mismatch_backend = AuditMemoryBackend {
                wrong_commit_hash: Some(wrong_hash),
                ..AuditMemoryBackend::default()
            };
            let mismatch_store = ContentStore::new(mismatch_backend, ContentStoreConfig::default());
            let mismatch_err = mismatch_store
                .ingest(&id, len, io::Cursor::new(&payload))
                .await
                .err()
                .expect("backend mismatch error");
            assert_eq!(mismatch_err.class(), "backend_mismatch");
            assert!(matches!(
                mismatch_err,
                ContentStoreError::BackendMismatch { expected, stored }
                    if expected == expected_hash && stored == wrong_hash
            ));

            // 4. Corrupt backend bytes fail get() with Corrupt.
            let corrupt_backend = AuditMemoryBackend {
                corrupt_read: true,
                ..AuditMemoryBackend::default()
            };
            let corrupt_store = ContentStore::new(corrupt_backend, ContentStoreConfig::default());
            corrupt_store
                .ingest(&id, len, io::Cursor::new(&payload))
                .await
                .expect("ingest before corrupt read");
            let corrupt_err = corrupt_store
                .get(&id)
                .await
                .err()
                .expect("corrupt read detected");
            assert_eq!(corrupt_err.class(), "corrupt");
            assert!(matches!(corrupt_err, ContentStoreError::Corrupt));

            // 5. Backend failure maps to class "backend" across operations.
            let failing_backend = AuditMemoryBackend {
                fail_with: Some("backend offline".to_owned()),
                ..AuditMemoryBackend::default()
            };
            let failing_store = ContentStore::new(failing_backend, ContentStoreConfig::default());
            assert_eq!(
                failing_store.contains(&id).await.err().expect("contains backend err").class(),
                "backend"
            );
            assert_eq!(
                failing_store.get(&id).await.err().expect("get backend err").class(),
                "backend"
            );
            assert_eq!(
                failing_store.read_range(&id, 0, len).await.err().expect("read_range backend err").class(),
                "backend"
            );
            assert_eq!(
                failing_store.ingest(&id, len, io::Cursor::new(&payload)).await.err().expect("ingest backend err").class(),
                "backend"
            );
        });
    }
}
