#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::surface_host::{EVENT_HOST_REFUSED, SurfaceHost};
use id_caps::work_surfaces::{SurfaceActor, SurfaceId, WorkSurfaces};

#[test]
fn surface_host_serializes_writes_and_recovers_inner_surfaces() {
    assert!(!EVENT_HOST_REFUSED.is_empty());
    let host = SurfaceHost::new(WorkSurfaces::new("world-host"));
    assert!(host.serializes());

    let event_count = host.read(|s| s.events().len());
    assert_eq!(event_count, 0);

    let inner = host.into_surfaces();
    assert!(inner.events().is_empty());
}

#[test]
fn host_write_executes_closure_and_returns_value() {
    let host = SurfaceHost::new(WorkSurfaces::new("world-host-2"));
    let owner = SurfaceActor::Owner {
        label: "owner-1".to_owned(),
    };
    let surface = SurfaceId::Document("notes".to_owned());
    let res = host.write(&owner, &surface, 100, |_surfaces| Ok(42u32));
    assert_eq!(res.unwrap(), 42);
}

#[test]
fn host_read_supports_multiple_sequential_inspections() {
    let host = SurfaceHost::new(WorkSurfaces::new("world-host-3"));
    let first = host.read(|s| s.events().len());
    let second = host.read(|s| s.events().len());
    assert_eq!(first, 0);
    assert_eq!(second, 0);
}
