#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::native_handoff::{
    HandoffFrame, MAX_HANDOFF_FRAME_BYTES, NativeHandoffPeer, NativeLink, NativeListener,
    native_socket_path,
};

#[test]
fn native_handoff_socket_path_and_peer_init() {
    assert_eq!(MAX_HANDOFF_FRAME_BYTES, 64 * 1024 * 1024);
    let path = native_socket_path("b81-test");
    assert!(path.to_string_lossy().contains("b81-test"));

    let peer = NativeHandoffPeer::new("holder-a");
    assert_eq!(peer.holder, "holder-a");
    assert!(peer.core().is_none());
}

#[test]
fn native_listener_and_link_exchange_ping_pong_frames() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("handoff.sock");
    let listener = NativeListener::bind(&sock).unwrap();

    let client_handle = std::thread::spawn(move || {
        let mut client = NativeLink::connect(&sock).unwrap();
        client.send(&HandoffFrame::Ping).unwrap();
        client.recv().unwrap()
    });

    let mut server = listener.accept().unwrap();
    assert_eq!(server.recv().unwrap(), HandoffFrame::Ping);
    server.send(&HandoffFrame::Pong).unwrap();

    let reply = client_handle.join().unwrap();
    assert_eq!(reply, HandoffFrame::Pong);
}
