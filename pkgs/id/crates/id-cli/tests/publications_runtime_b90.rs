#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use anyhow::{Result, ensure};
use id_cli::publications::{Placement, Publication, Registry};
use id_cli::publications_runtime::{ListenerFactory, LiveListener, MountSink, PublicationManager};

struct FakeListener {
    addr: SocketAddr,
}

impl LiveListener for FakeListener {
    fn actual_addr(&self) -> SocketAddr {
        self.addr
    }

    fn close(self: Box<Self>) {}
}

struct FakeFactory;

impl ListenerFactory for FakeFactory {
    fn bind(&mut self, _world: &str, addr: SocketAddr) -> Result<Box<dyn LiveListener>> {
        let actual = if addr.port() == 0 {
            SocketAddr::new(addr.ip(), 41234)
        } else {
            addr
        };
        Ok(Box::new(FakeListener { addr: actual }))
    }
}

#[derive(Default, Clone)]
struct FakeMountSink {
    mounts: Arc<Mutex<BTreeMap<String, String>>>,
}

impl MountSink for FakeMountSink {
    fn has_explorer(&self) -> bool {
        true
    }

    fn mount(&mut self, world: &str, path: &str) -> Result<()> {
        self.mounts
            .lock()
            .unwrap()
            .insert(path.to_owned(), world.to_owned());
        Ok(())
    }

    fn unmount(&mut self, path: &str) -> Result<()> {
        let removed = self.mounts.lock().unwrap().remove(path);
        ensure!(removed.is_some(), "not mounted: {path}");
        Ok(())
    }
}

#[test]
fn publication_manager_publishes_lists_and_unpublishes_path_mount() {
    let dir = tempfile::tempdir().unwrap();
    let reg_path = dir.path().join("publications.json");
    let sink = FakeMountSink::default();
    let mut mgr = PublicationManager::new(
        Registry::default(),
        reg_path,
        Vec::new(),
        FakeFactory,
        sink.clone(),
    );
    assert!(mgr.list().is_empty());

    let pub_item = Publication {
        world: "arena".to_owned(),
        placement: Placement::PathMount {
            path: "/custom-arena".to_owned(),
        },
        acknowledge_shadow: false,
    };
    let warning = mgr.publish(pub_item.clone()).unwrap();
    assert!(warning.is_none());
    assert_eq!(mgr.list().len(), 1);
    assert_eq!(
        sink.mounts
            .lock()
            .unwrap()
            .get("/custom-arena")
            .map(String::as_str),
        Some("arena")
    );

    let removed = mgr.unpublish(&pub_item.placement).unwrap();
    assert_eq!(removed.world, "arena");
    assert!(mgr.list().is_empty());
    assert!(sink.mounts.lock().unwrap().is_empty());
}

#[test]
fn publication_manager_binds_listener_and_records_actual_addr() {
    let dir = tempfile::tempdir().unwrap();
    let reg_path = dir.path().join("publications.json");
    let mut mgr = PublicationManager::new(
        Registry::default(),
        reg_path,
        Vec::new(),
        FakeFactory,
        FakeMountSink::default(),
    );

    let placement = Placement::Listener {
        addr: "127.0.0.1:0".parse().unwrap(),
    };
    let pub_item = Publication {
        world: "lobby".to_owned(),
        placement: placement.clone(),
        acknowledge_shadow: false,
    };
    mgr.publish(pub_item).unwrap();
    let statuses = mgr.list();
    assert_eq!(statuses.len(), 1);
    assert_eq!(
        statuses[0].actual_addr,
        Some("127.0.0.1:41234".parse().unwrap())
    );
    mgr.unpublish(&placement).unwrap();
}

#[test]
fn publication_manager_restore_is_quiet_for_empty_registry() {
    let dir = tempfile::tempdir().unwrap();
    let reg_path = dir.path().join("publications.json");
    let mut mgr = PublicationManager::new(
        Registry::default(),
        reg_path,
        Vec::new(),
        FakeFactory,
        FakeMountSink::default(),
    );
    assert!(mgr.restore().unwrap().is_empty());
    assert!(mgr.list().is_empty());
}
