#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use id_worlds::host::HostLifecycle;
use id_worlds::host_control::ControlRequest;
use id_worlds::node_control::NodeControl;
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_hub::WorldHub;
use id_worlds::world_session::WorldService;

#[tokio::test]
async fn node_control_handles_list_and_refuses_unknown_inspect() {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(HostLifecycle::open(dir.path()).unwrap());
    let core = WorldCore::new("main", WorldLimits::default()).unwrap();
    let handle = WorldHandle::spawn(core);
    let hub = WorldHub::single(WorldService::new(handle, None));
    let ctrl = NodeControl::new(hub, host, None);

    assert_eq!(ctrl.root(), dir.path());

    let list_resp = ctrl.handle(ControlRequest::List).await;
    assert!(list_resp.ok);
    assert!(list_resp.body.is_some());

    let inspect_resp = ctrl
        .handle(ControlRequest::Inspect {
            world: "no-such-world".to_owned(),
        })
        .await;
    assert!(!inspect_resp.ok);
    assert!(inspect_resp.error.is_some());
}
