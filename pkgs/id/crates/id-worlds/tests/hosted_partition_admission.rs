//! Hosted catalog/storage agreement and refusal rollback (#3898).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{fs, path::PathBuf, sync::Arc};

use id_worlds::{
    host::{HostFile, HostLifecycle, WorldRecord},
    host_opener::HostedOpener,
    world_hub::{OpenFuture, WorldOpener},
};
use tempfile::tempdir;

struct JournalOpener {
    root: PathBuf,
    partition: Option<&'static str>,
}

impl WorldOpener for JournalOpener {
    fn open<'a>(&'a self, name: &'a str, create: bool) -> OpenFuture<'a> {
        Box::pin(async move {
            if create && !self.exists(name) {
                let dir = self.root.join(name);
                fs::create_dir_all(&dir)?;
                fs::write(dir.join("journal.jsonl"), "")?;
                if let Some(partition) = self.partition {
                    fs::write(
                        dir.join("journal.jsonl.partition.json"),
                        serde_json::json!({"version":1,"world_id":name,"jurisdiction":partition})
                            .to_string(),
                    )?;
                }
            }
            let (service, _) = id_worlds::host::open_in_root(&self.root, name).await?;
            Ok(Some(service))
        })
    }

    fn exists(&self, name: &str) -> bool {
        self.root.join(name).join("journal.jsonl").is_file()
    }

    fn list(&self) -> Vec<String> {
        vec![]
    }
    fn durable(&self) -> bool {
        true
    }

    fn partition(&self) -> Option<&str> {
        self.partition
    }
}

/// Oracle: catalog, configured storage and immutable journal labels must all
/// agree (including unassigned). A failed open restores the complete catalog.
#[tokio::test]
async fn test_hosted_wake_and_create_follow_three_way_equality_model() {
    for catalog in [None, Some("eu"), Some("us")] {
        for storage in [None, Some("eu"), Some("us")] {
            for journal in [None, Some("eu"), Some("us")] {
                for create in [false, true] {
                    let root = tempdir().unwrap();
                    let dir = root.path().join("arena");
                    fs::create_dir(&dir).unwrap();
                    fs::write(dir.join("journal.jsonl"), "").unwrap();
                    if let Some(label) = journal {
                        fs::write(dir.join("journal.jsonl.partition.json"),
                            serde_json::json!({"version":1,"world_id":"arena","jurisdiction":label}).to_string()).unwrap();
                    }
                    let mut file = HostFile::empty(root.path());
                    file.worlds.insert("arena".into(), WorldRecord::default());
                    if let Some(label) = catalog {
                        file.bind_jurisdiction("arena", label).unwrap();
                    }
                    file.save(root.path()).unwrap();
                    let before = fs::read(HostFile::path_for(root.path())).unwrap();
                    let host = Arc::new(HostLifecycle::open(root.path()).unwrap());
                    let opener = HostedOpener::new(
                        JournalOpener {
                            root: root.path().into(),
                            partition: storage,
                        },
                        host.clone(),
                    );
                    let result = opener.open("arena", create).await;
                    let allowed = catalog == storage && catalog == journal;
                    assert_eq!(
                        result.is_ok(),
                        allowed,
                        "catalog={catalog:?}, storage={storage:?}, journal={journal:?}, create={create}"
                    );
                    if let Ok(Some(service)) = result {
                        service.world().shutdown().await.unwrap();
                    }
                    if !allowed {
                        assert_eq!(host.snapshot(), file);
                        assert_eq!(fs::read(HostFile::path_for(root.path())).unwrap(), before);
                        assert_eq!(fs::read(dir.join("journal.jsonl")).unwrap(), b"");
                        assert!(!dir.join("directory.jsonl").exists());
                    }
                }
            }
        }
    }
}

/// Oracle: a genuinely new world records the explicit storage partition in
/// the catalog before journal creation; replay observes the same binding.
#[tokio::test]
async fn test_hosted_new_create_persists_partition_in_catalog_and_journal() {
    for storage in [None, Some("eu")] {
        let root = tempdir().unwrap();
        HostFile::empty(root.path()).save(root.path()).unwrap();
        let host = Arc::new(HostLifecycle::open(root.path()).unwrap());
        let opener = HostedOpener::new(
            JournalOpener {
                root: root.path().into(),
                partition: storage,
            },
            host.clone(),
        );
        let service = opener.open("arena", true).await.unwrap().unwrap();
        service.world().shutdown().await.unwrap();
        assert_eq!(host.snapshot().worlds["arena"].jurisdiction(), storage);
        assert_eq!(
            HostFile::load(root.path()).unwrap().worlds["arena"].jurisdiction(),
            storage
        );
        let replay = match storage {
            Some(partition) => {
                id_worlds::world_store::open_world_in_partition(
                    &root.path().join("arena"),
                    "arena",
                    partition,
                    Default::default(),
                    Default::default(),
                    None,
                    |handle| id_worlds::world_session::WorldService::new(handle, None),
                )
                .await
                .unwrap()
                .0
            }
            None => {
                id_worlds::host::open_in_root(root.path(), "arena")
                    .await
                    .unwrap()
                    .0
            }
        };
        replay.world().shutdown().await.unwrap();
    }
}

/// Oracle: creation uses only the opener's explicit configured partition;
/// failed opens remove the provisional record, while successful creates bind it.
#[tokio::test]
async fn test_hosted_new_create_binds_configured_partition_and_rolls_back_refusal() {
    for storage in [None, Some("eu"), Some("us")] {
        for journal in [None, Some("eu"), Some("us")] {
            let root = tempdir().unwrap();
            let dir = root.path().join("arena");
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("journal.jsonl"), "").unwrap();
            if let Some(label) = journal {
                fs::write(
                    dir.join("journal.jsonl.partition.json"),
                    serde_json::json!({"version":1,"world_id":"arena","jurisdiction":label})
                        .to_string(),
                )
                .unwrap();
            }
            HostFile::empty(root.path()).save(root.path()).unwrap();
            let host = Arc::new(HostLifecycle::open(root.path()).unwrap());
            let original = host.snapshot();
            let opener = HostedOpener::new(
                JournalOpener {
                    root: root.path().into(),
                    partition: storage,
                },
                host.clone(),
            );
            let result = opener.open("arena", true).await;
            assert_eq!(
                result.is_ok(),
                storage == journal,
                "storage={storage:?}, journal={journal:?}"
            );
            if let Ok(Some(service)) = result {
                service.world().shutdown().await.unwrap();
                assert_eq!(host.snapshot().worlds["arena"].jurisdiction(), storage);
                assert_eq!(
                    HostFile::load(root.path()).unwrap().worlds["arena"].jurisdiction(),
                    storage
                );
            } else {
                assert_eq!(host.snapshot(), original);
                assert_eq!(HostFile::load(root.path()).unwrap(), original);
                assert_eq!(fs::read(dir.join("journal.jsonl")).unwrap(), b"");
            }
        }
    }
}
