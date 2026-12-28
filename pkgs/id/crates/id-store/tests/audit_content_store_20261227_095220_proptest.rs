//! Complementary property-based audit tests for `id_store::content_store`
//! (`pkgs/id/crates/id-store/src/content_store.rs`, Refs #10244, #9120, #4405).
//!
//! Focuses on invariants not covered by `audit_215101_content_store_proptest.rs`:
//! - Async `ingest_stream` round-trips, idempotence, truncation, overlong
//!   rejection, digest mismatch, and resource limits.
//! - Pre-read zero-I/O gating for `Unstorable` (`profile_mismatch`),
//!   `UnsupportedProfile` (`unsupported_profile`), and `ResourceLimit`
//!   (`resource_limit`) across `contains`, `get`, `read_range`, `ingest`,
//!   and `ingest_stream`.
//! - Bounded overlong consumption: adversarial streams read at most
//!   `declared_len + 1` bytes before returning `Overlong`.
//! - Transparent `io::ErrorKind::Interrupted` retry and non-retryable I/O
//!   error handling (`Io`) for both sync `ingest` and async `ingest_stream`.
//! - `BackendMismatch` and `Backend` failure propagation, absent `read_range`
//!   (`Ok(None)`), and `ContentStoreError::class()` / `Display` / `Error`.

use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::io::{self, Cursor, Read};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use futures_lite::future::block_on;
use id_core::id_shape::{ContentId, HashProfile, IdShapeError, ParsePolicy};
use id_store::content_id::raw_content_id;
use id_store::content_store::{
    BlobBackend, ContentStore, ContentStoreConfig, ContentStoreError, DEFAULT_MAX_OBJECT_BYTES,
};
use iroh_blobs::Hash;
use proptest::prelude::*;
use tokio::io::{AsyncRead, ReadBuf};

#[derive(Default, Debug)]
struct CountingMemBackend {
    blobs: Mutex<BTreeMap<Hash, Vec<u8>>>,
    has_calls: AtomicUsize,
    read_calls: AtomicUsize,
    commit_calls: AtomicUsize,
    override_commit_hash: Mutex<Option<Hash>>,
    fail_all: Mutex<bool>,
}

impl CountingMemBackend {
    fn total_calls(&self) -> usize {
        self.has_calls.load(Ordering::SeqCst)
            + self.read_calls.load(Ordering::SeqCst)
            + self.commit_calls.load(Ordering::SeqCst)
    }

    fn set_override_commit_hash(&self, hash: Option<Hash>) {
        let mut guard = self
            .override_commit_hash
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = hash;
    }

    fn set_fail_all(&self, fail: bool) {
        let mut guard = self
            .fail_all
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *guard = fail;
    }

    fn is_failing(&self) -> bool {
        *self
            .fail_all
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl BlobBackend for CountingMemBackend {
    async fn has(&self, hash: Hash) -> Result<bool, anyhow::Error> {
        self.has_calls.fetch_add(1, Ordering::SeqCst);
        if self.is_failing() {
            return Err(anyhow::anyhow!("injected backend has failure"));
        }
        let guard = self.blobs.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(guard.contains_key(&hash))
    }

    async fn read(&self, hash: Hash) -> Result<Option<Vec<u8>>, anyhow::Error> {
        self.read_calls.fetch_add(1, Ordering::SeqCst);
        if self.is_failing() {
            return Err(anyhow::anyhow!("injected backend read failure"));
        }
        let guard = self.blobs.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(guard.get(&hash).cloned())
    }

    async fn commit(&self, bytes: Vec<u8>) -> Result<Hash, anyhow::Error> {
        self.commit_calls.fetch_add(1, Ordering::SeqCst);
        if self.is_failing() {
            return Err(anyhow::anyhow!("injected backend commit failure"));
        }
        let real_hash = Hash::new(&bytes);
        let override_hash = *self
            .override_commit_hash
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(bad_hash) = override_hash {
            return Ok(bad_hash);
        }
        let mut guard = self.blobs.lock().unwrap_or_else(PoisonError::into_inner);
        guard.insert(real_hash, bytes);
        Ok(real_hash)
    }
}

/// Reader that counts total bytes yielded and optionally injects `Interrupted`
/// or a fatal `BrokenPipe` error at a configured step.
struct CountingFaultReader {
    data: Vec<u8>,
    pos: usize,
    chunk_step: usize,
    bytes_read: Arc<AtomicU64>,
    interrupt_every: usize,
    calls: usize,
    fail_after_bytes: Option<usize>,
}

impl CountingFaultReader {
    fn new(
        data: Vec<u8>,
        chunk_step: usize,
        bytes_read: Arc<AtomicU64>,
        interrupt_every: usize,
        fail_after_bytes: Option<usize>,
    ) -> Self {
        Self {
            data,
            pos: 0,
            chunk_step: chunk_step.max(1),
            bytes_read,
            interrupt_every,
            calls: 0,
            fail_after_bytes,
        }
    }

    fn step_read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.calls = self.calls.saturating_add(1);
        if self.interrupt_every > 0 && self.calls % self.interrupt_every == 0 {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "injected EINTR",
            ));
        }
        if let Some(limit) = self.fail_after_bytes
            && self.pos >= limit
        {
            return Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "injected stream failure",
            ));
        }
        if self.pos >= self.data.len() || buf.is_empty() {
            return Ok(0);
        }
        let remaining = self.data.len() - self.pos;
        let to_copy = remaining.min(buf.len()).min(self.chunk_step);
        buf[..to_copy].copy_from_slice(&self.data[self.pos..self.pos + to_copy]);
        self.pos += to_copy;
        self.bytes_read
            .fetch_add(to_copy as u64, Ordering::SeqCst);
        Ok(to_copy)
    }
}

impl Read for CountingFaultReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.step_read(buf)
    }
}

impl AsyncRead for CountingFaultReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut scratch = vec![0u8; buf.remaining().min(self.chunk_step)];
        match self.step_read(&mut scratch) {
            Ok(n) => {
                buf.put_slice(&scratch[..n]);
                Poll::Ready(Ok(()))
            }
            Err(err) => Poll::Ready(Err(err)),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Async `ingest_stream` round-trips, is idempotent on repeat ingest,
    /// retries `EINTR` transparently, and rejects truncated/overlong/corrupt
    /// digests without committing.
    #[test]
    fn ingest_stream_roundtrip_eintr_retry_and_rejections(
        payload in prop::collection::vec(any::<u8>(), 1..=2048),
        chunk_step in 1usize..=64,
        flip_idx in any::<usize>(),
    ) {
        let store = ContentStore::new(CountingMemBackend::default(), ContentStoreConfig::default());
        let id = raw_content_id(&payload);
        let len = payload.len() as u64;

        block_on(async {
            let absent_range = store
                .read_range(&id, 0, len)
                .await
                .map_err(|err| TestCaseError::fail(format!("read_range absent failed: {err}")))?;
            prop_assert!(absent_range.is_none());

            // Truncated async stream never commits.
            let trunc_err = match store
                .ingest_stream(&id, len + 1, Cursor::new(payload.clone()))
                .await
            {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected Truncated error")),
            };
            prop_assert_eq!(trunc_err.class(), "truncated");
            prop_assert!(matches!(
                trunc_err,
                ContentStoreError::Truncated { declared, received }
                if declared == len + 1 && received == len
            ), "expected the asserted condition to hold");

            // Digest mismatch over async stream never commits.
            let mut bad = payload.clone();
            let idx = flip_idx % bad.len();
            bad[idx] ^= 0xAA;
            let mismatch_err = match store.ingest_stream(&id, len, Cursor::new(bad)).await {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected DigestMismatch error")),
            };
            prop_assert_eq!(mismatch_err.class(), "digest_mismatch");
            let present = store
                .contains(&id)
                .await
                .map_err(|err| TestCaseError::fail(format!("contains failed: {err}")))?;
            prop_assert!(!present);

            // Async ingest with periodic EINTR succeeds and commits once.
            let counter = Arc::new(AtomicU64::new(0));
            let reader = CountingFaultReader::new(
                payload.clone(),
                chunk_step,
                Arc::clone(&counter),
                3,
                None,
            );
            let first = store
                .ingest_stream(&id, len, reader)
                .await
                .map_err(|err| TestCaseError::fail(format!("ingest_stream failed: {err}")))?;
            prop_assert_eq!(first.id, id);
            prop_assert_eq!(first.bytes, len);
            prop_assert!(first.newly_stored);
            prop_assert_eq!(counter.load(Ordering::SeqCst), len);

            // Repeat async ingest verifies stream and reports newly_stored == false.
            let second = store
                .ingest_stream(&id, len, Cursor::new(payload.clone()))
                .await
                .map_err(|err| TestCaseError::fail(format!("repeat ingest_stream failed: {err}")))?;
            prop_assert!(!second.newly_stored);

            let got = store
                .get(&id)
                .await
                .map_err(|err| TestCaseError::fail(format!("get failed: {err}")))?;
            prop_assert_eq!(got, Some(payload));
            Ok(())
        })?;
    }

    /// Adversarial overlong streams cause both `ingest` and `ingest_stream` to
    /// read at most `declared_len + 1` bytes before returning `Overlong`.
    #[test]
    fn overlong_stream_reads_at_most_declared_plus_one_bytes(
        declared_len in 0u64..=1024,
        extra in 1usize..=512,
        chunk_step in 1usize..=128,
    ) {
        let store = ContentStore::new(CountingMemBackend::default(), ContentStoreConfig::default());
        let total = usize::try_from(declared_len)
            .unwrap_or(0)
            .saturating_add(extra);
        let data = vec![0x5Au8; total];
        let id = raw_content_id(&data[..usize::try_from(declared_len).unwrap_or(0)]);

        block_on(async {
            let sync_counter = Arc::new(AtomicU64::new(0));
            let sync_reader = CountingFaultReader::new(
                data.clone(),
                chunk_step,
                Arc::clone(&sync_counter),
                0,
                None,
            );
            let sync_err = match store.ingest(&id, declared_len, sync_reader).await {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected sync Overlong")),
            };
            prop_assert_eq!(sync_err.class(), "overlong");
            prop_assert!(matches!(
                sync_err,
                ContentStoreError::Overlong { declared } if declared == declared_len
            ), "expected the asserted condition to hold");
            prop_assert!(sync_counter.load(Ordering::SeqCst) <= declared_len.saturating_add(1));

            let async_counter = Arc::new(AtomicU64::new(0));
            let async_reader = CountingFaultReader::new(
                data,
                chunk_step,
                Arc::clone(&async_counter),
                0,
                None,
            );
            let async_err = match store.ingest_stream(&id, declared_len, async_reader).await {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected async Overlong")),
            };
            prop_assert_eq!(async_err.class(), "overlong");
            prop_assert!(async_counter.load(Ordering::SeqCst) <= declared_len.saturating_add(1));
            prop_assert_eq!(store.backend().commit_calls.load(Ordering::SeqCst), 0);
            Ok(())
        })?;
    }

    /// Pre-read gating rejects unstorable profiles, disallowed policies, and
    /// over-limit lengths with zero bytes read and zero backend calls.
    #[test]
    fn pre_read_gating_rejects_without_reading_or_calling_backend(
        digest in any::<[u8; 32]>(),
        max_bytes in 0u64..=1024,
        over_by in 1u64..=256,
    ) {
        let non_iroh_id = ContentId::new(HashProfile::AtlasChunkSha256Utf8, digest);
        let iroh_id = ContentId::new(HashProfile::RawBlake3_256, digest);

        block_on(async {
            // 1. Unstorable profile (AtlasChunkSha256Utf8) fails before backend/reader.
            let store = ContentStore::new(CountingMemBackend::default(), ContentStoreConfig::default());
            let counter = Arc::new(AtomicU64::new(0));
            prop_assert_eq!(
                store.contains(&non_iroh_id).await.err().map(|e| e.class()),
                Some("profile_mismatch")
            );
            prop_assert_eq!(
                store.get(&non_iroh_id).await.err().map(|e| e.class()),
                Some("profile_mismatch")
            );
            prop_assert_eq!(
                store.read_range(&non_iroh_id, 0, 10).await.err().map(|e| e.class()),
                Some("profile_mismatch")
            );
            let r1 = CountingFaultReader::new(vec![1, 2, 3], 1, Arc::clone(&counter), 0, None);
            prop_assert_eq!(
                store.ingest(&non_iroh_id, 3, r1).await.err().map(|e| e.class()),
                Some("profile_mismatch")
            );
            let r2 = CountingFaultReader::new(vec![1, 2, 3], 1, Arc::clone(&counter), 0, None);
            prop_assert_eq!(
                store.ingest_stream(&non_iroh_id, 3, r2).await.err().map(|e| e.class()),
                Some("profile_mismatch")
            );
            prop_assert_eq!(counter.load(Ordering::SeqCst), 0);
            prop_assert_eq!(store.backend().total_calls(), 0);

            // 2. Policy excluding RawBlake3_256 fails with unsupported_profile.
            let restricted = ContentStore::new(
                CountingMemBackend::default(),
                ContentStoreConfig {
                    policy: ParsePolicy::only(HashProfile::AtlasChunkSha256Utf8),
                    max_object_bytes: DEFAULT_MAX_OBJECT_BYTES,
                },
            );
            prop_assert_eq!(
                restricted.contains(&iroh_id).await.err().map(|e| e.class()),
                Some("unsupported_profile")
            );
            let r3 = CountingFaultReader::new(vec![1, 2, 3], 1, Arc::clone(&counter), 0, None);
            prop_assert_eq!(
                restricted.ingest_stream(&iroh_id, 3, r3).await.err().map(|e| e.class()),
                Some("unsupported_profile")
            );
            prop_assert_eq!(counter.load(Ordering::SeqCst), 0);
            prop_assert_eq!(restricted.backend().total_calls(), 0);

            // 3. declared_len > max_object_bytes fails before reading or calling backend.
            let capped = ContentStore::new(
                CountingMemBackend::default(),
                ContentStoreConfig {
                    policy: ParsePolicy::ALL,
                    max_object_bytes: max_bytes,
                },
            );
            let declared_len = max_bytes.saturating_add(over_by);
            let r4 = CountingFaultReader::new(vec![9u8; 8], 1, Arc::clone(&counter), 0, None);
            prop_assert_eq!(
                capped.ingest(&iroh_id, declared_len, r4).await.err().map(|e| e.class()),
                Some("resource_limit")
            );
            let r5 = CountingFaultReader::new(vec![9u8; 8], 1, Arc::clone(&counter), 0, None);
            prop_assert_eq!(
                capped.ingest_stream(&iroh_id, declared_len, r5).await.err().map(|e| e.class()),
                Some("resource_limit")
            );
            prop_assert_eq!(counter.load(Ordering::SeqCst), 0);
            prop_assert_eq!(capped.backend().total_calls(), 0);
            Ok(())
        })?;
    }

    /// Fatal stream I/O errors return `ContentStoreError::Io` without committing,
    /// while sync `EINTR` is transparently retried.
    #[test]
    fn io_faults_reject_without_committing_and_sync_eintr_retries(
        payload in prop::collection::vec(any::<u8>(), 2..=512),
    ) {
        let store = ContentStore::new(CountingMemBackend::default(), ContentStoreConfig::default());
        let id = raw_content_id(&payload);
        let len = payload.len() as u64;
        let fail_at = payload.len() / 2;

        block_on(async {
            let counter = Arc::new(AtomicU64::new(0));
            let failing_sync = CountingFaultReader::new(
                payload.clone(),
                1,
                Arc::clone(&counter),
                0,
                Some(fail_at),
            );
            let err_sync = match store.ingest(&id, len, failing_sync).await {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected sync Io error")),
            };
            prop_assert_eq!(err_sync.class(), "io");

            let failing_async = CountingFaultReader::new(
                payload.clone(),
                1,
                Arc::clone(&counter),
                0,
                Some(fail_at),
            );
            let err_async = match store.ingest_stream(&id, len, failing_async).await {
                Err(err) => err,
                Ok(_) => return Err(TestCaseError::fail("expected async Io error")),
            };
            prop_assert_eq!(err_async.class(), "io");
            prop_assert_eq!(store.backend().commit_calls.load(Ordering::SeqCst), 0);

            // Sync EINTR retry succeeds cleanly.
            let eintr_sync = CountingFaultReader::new(
                payload.clone(),
                7,
                Arc::clone(&counter),
                2,
                None,
            );
            let ingested = store
                .ingest(&id, len, eintr_sync)
                .await
                .map_err(|err| TestCaseError::fail(format!("sync EINTR ingest failed: {err}")))?;
            prop_assert!(ingested.newly_stored);
            Ok(())
        })?;
    }
}

#[test]
fn backend_mismatch_backend_errors_and_error_display_classes() -> Result<(), String> {
    let payload = b"backend-mismatch-payload".to_vec();
    let id = raw_content_id(&payload);
    let len = payload.len() as u64;

    block_on(async {
        let store = ContentStore::new(CountingMemBackend::default(), ContentStoreConfig::default());
        assert_eq!(store.config(), ContentStoreConfig::default());

        // BackendMismatch when commit returns a different hash.
        let wrong_hash = Hash::new(b"different-bytes");
        store.backend().set_override_commit_hash(Some(wrong_hash));
        let mismatch = match store.ingest(&id, len, payload.as_slice()).await {
            Err(err) => err,
            Ok(_) => return Err("expected BackendMismatch".to_owned()),
        };
        assert_eq!(mismatch.class(), "backend_mismatch");
        assert!(format!("{mismatch}").contains(&wrong_hash.to_string()));
        let as_err: &dyn StdError = &mismatch;
        assert!(as_err.source().is_none());

        // Backend error propagation across contains/get/read_range/ingest/ingest_stream.
        store.backend().set_override_commit_hash(None);
        store.backend().set_fail_all(true);
        for res_class in [
            store.contains(&id).await.err().map(|e| e.class()),
            store.get(&id).await.err().map(|e| e.class()),
            store.read_range(&id, 0, len).await.err().map(|e| e.class()),
            store
                .ingest(&id, len, payload.as_slice())
                .await
                .err()
                .map(|e| e.class()),
            store
                .ingest_stream(&id, len, Cursor::new(payload.clone()))
                .await
                .err()
                .map(|e| e.class()),
        ] {
            assert_eq!(res_class, Some("backend"));
        }

        // Verify malformed fallback class on Rejected(_).
        let malformed = ContentStoreError::Rejected(IdShapeError::Malformed { detail: "synthetic".to_owned() });
        assert_eq!(malformed.class(), "malformed");
        assert!(!format!("{malformed}").is_empty());

        Ok(())
    })
}
