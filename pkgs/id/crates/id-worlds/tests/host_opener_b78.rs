//! Integration contract tests for `id_worlds::host_opener` (Batch 78, Refs #10192).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::sync::Arc;

use id_worlds::host::HostLifecycle;
use id_worlds::host_opener::HostedOpener;
use id_worlds::world_hub::{OpenFuture, WorldOpener};
use tempfile::tempdir;

#[derive(Debug)]
struct EmptyOpener;

impl WorldOpener for EmptyOpener {
    fn open<'a>(&'a self, _name: &'a str, _create: bool) -> OpenFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    fn exists(&self, _name: &str) -> bool {
        false
    }

    fn list(&self) -> Vec<String> {
        Vec::new()
    }

    fn durable(&self) -> bool {
        false
    }
}

#[tokio::test]
async fn hosted_opener_delegates_and_rejects_unknown_world_without_create() {
    let dir = tempdir().unwrap();
    let host = Arc::new(HostLifecycle::open(dir.path()).unwrap());
    let opener = HostedOpener::new(EmptyOpener, Arc::clone(&host));

    assert!(format!("{opener:?}").contains("HostedOpener"));
    assert!(Arc::ptr_eq(opener.host(), &host));
    assert!(!opener.exists("missing-world"));
    assert!(opener.list().is_empty());

    let opened = opener.open("missing-world", false).await.unwrap();
    assert!(opened.is_none());
}
