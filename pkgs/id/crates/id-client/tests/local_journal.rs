//! Slice 3 of #7938: the client journal persists and reopens, syncs
//! through the existing range-sync seam, survives a refused session
//! and a full journal, reports its unsynchronized work, and never
//! shows a save as synchronized before a clean session.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use id_client::journal::{ClientJournal, JournalRoute, SyncState};
use id_events::event_store::sync::ALPN;
use id_events::event_sync::{EventSyncProtocol, open_gate};
use id_events::local_events::LocalEvents;
use iroh::endpoint::{RelayMode, presets};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr};
use p2panda_core::{Hash, SigningKey};
use tokio::sync::Mutex;

async fn endpoint() -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind()
        .await
        .unwrap()
}

fn loopback(ep: &Endpoint) -> EndpointAddr {
    EndpointAddr::from_parts(
        ep.id(),
        ep.bound_sockets().iter().map(|addr| {
            let ip = if addr.ip().is_unspecified() {
                Ipv4Addr::LOCALHOST.into()
            } else {
                addr.ip()
            };
            iroh::TransportAddr::Ip(SocketAddr::new(ip, addr.port()))
        }),
    )
}

fn world(dir: &std::path::Path) -> Arc<Mutex<LocalEvents>> {
    Arc::new(Mutex::new(
        LocalEvents::open(dir, SigningKey::from_bytes(&[9; 32])).unwrap(),
    ))
}

async fn wait_until_held(events: &Arc<Mutex<LocalEvents>>, id: Hash) {
    for _ in 0..1200 {
        if events.lock().await.history(id).is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{id} never arrived");
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_saved_event_survives_reopen_and_reads_as_saved_locally() {
    let dir = tempfile::tempdir().unwrap();
    let key = [1; 32];
    let id = {
        let journal = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
        let id = journal.save("text/plain", b"offline note").await.unwrap();
        assert!(journal.holds(id).await);
        assert_eq!(journal.state(id).await, SyncState::SavedLocally);
        id
    };
    let reopened = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
    assert!(
        reopened.holds(id).await,
        "the reopened journal lost the save"
    );
    assert_eq!(reopened.state(id).await, SyncState::SavedLocally);
}

#[test]
fn test_offline_journal_reopens_in_a_new_process_with_same_identity() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("journal");
    let record = root.path().join("committed-event");
    std::fs::create_dir(&dir).unwrap();
    let executable = std::env::current_exe().unwrap();
    for phase in ["save", "reopen"] {
        let status = std::process::Command::new(&executable)
            .args([
                "--ignored",
                "--exact",
                "process_restart_child_helper",
                "--nocapture",
            ])
            .env("ID_CLIENT_PROCESS_RESTART_DIR", &dir)
            .env("ID_CLIENT_PROCESS_RESTART_RECORD", &record)
            .env("ID_CLIENT_PROCESS_RESTART_PHASE", phase)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "child process phase {phase} failed: {status}"
        );
    }
    assert!(
        record.is_file(),
        "the save phase never recorded the committed event"
    );
}

/// Child entry point for the process-restart integration test above.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawned by test_offline_journal_reopens_in_a_new_process_with_same_identity"]
async fn process_restart_child_helper() {
    let dir = std::env::var("ID_CLIENT_PROCESS_RESTART_DIR")
        .expect("the parent test must pass the journal directory");
    let record = std::env::var("ID_CLIENT_PROCESS_RESTART_RECORD")
        .expect("the parent test must pass the committed-event record path");
    let phase = std::env::var("ID_CLIENT_PROCESS_RESTART_PHASE")
        .expect("the parent test must pass the phase");
    // Both child processes use the same fixture signing key; this test
    // does not claim to implement a platform key store.
    let journal = ClientJournal::open(
        std::path::Path::new(&dir),
        SigningKey::from_bytes(&[14; 32]),
    )
    .unwrap();
    match phase.as_str() {
        "save" => {
            let saved = journal
                .save("text/plain", b"committed before process exit")
                .await
                .unwrap();
            assert!(journal.holds(saved).await);
            assert_eq!(journal.unsynchronized().await.unwrap(), [saved]);
            // Hand the exact committed event to the next process; the
            // reopen phase compares against it instead of trusting the
            // store's sole entry to be the same event.
            std::fs::write(&record, saved.to_string()).unwrap();
        }
        "reopen" => {
            let committed: Hash = std::fs::read_to_string(&record).unwrap().parse().unwrap();
            let before = journal.unsynchronized().await.unwrap();
            assert_eq!(
                before,
                [committed],
                "the reopened process lost or replaced the committed event"
            );
            assert!(journal.holds(committed).await);
            assert_eq!(journal.state(committed).await, SyncState::SavedLocally);

            let after = journal
                .save("text/plain", b"offline edit after restart")
                .await
                .unwrap();
            assert_eq!(journal.unsynchronized().await.unwrap(), [committed, after]);
            assert!(journal.holds(after).await);
        }
        other => panic!("unknown process-restart test phase: {other}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_save_is_synchronized_only_after_a_clean_session() {
    let client_dir = tempfile::tempdir().unwrap();
    let world_dir = tempfile::tempdir().unwrap();
    let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[2; 32])).unwrap();
    let world = world(world_dir.path());
    let theirs = world
        .lock()
        .await
        .publish("text/plain", b"from the world", &[])
        .unwrap()
        .id;

    let mine = journal.save("text/plain", b"from the phone").await.unwrap();
    assert!(world.lock().await.history(mine).is_err());
    assert_eq!(journal.state(mine).await, SyncState::SavedLocally);

    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(world.clone()))
        .spawn();
    let client = endpoint().await;
    let report = journal
        .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
        .await
        .unwrap();

    assert!(report.clean, "no clean session: {report:?}");
    assert!(
        report.sessions >= 2,
        "a session that moved events confirmed itself"
    );
    assert!(report.sent >= 1 && report.received >= 1, "{report:?}");
    wait_until_held(&world, mine).await;
    assert!(
        journal.holds(theirs).await,
        "the world's event did not arrive"
    );
    assert_eq!(journal.state(mine).await, SyncState::Synchronized);

    // A save after the clean session is not covered by it.
    let later = journal.save("text/plain", b"after sync").await.unwrap();
    assert_eq!(journal.state(later).await, SyncState::SavedLocally);

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_refused_session_confirms_nothing_and_reconnect_recovers() {
    let client_dir = tempfile::tempdir().unwrap();
    let world_dir = tempfile::tempdir().unwrap();
    let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[3; 32])).unwrap();
    let world = world(world_dir.path());
    let mine = journal.save("text/plain", b"pending").await.unwrap();

    // The peer is up but serves no sync protocol: the session fails.
    let server = endpoint().await;
    let bare = Router::builder(server.clone()).spawn();
    let client = endpoint().await;
    let refused = journal
        .reconnect_sync(&client, loopback(&server), &open_gate(), 5)
        .await;
    assert!(
        refused.is_err(),
        "a peer with no sync protocol accepted a session"
    );
    assert_eq!(journal.state(mine).await, SyncState::SavedLocally);
    assert!(
        journal.holds(mine).await,
        "a failed session lost the local save"
    );
    bare.shutdown().await.unwrap();
    server.close().await;

    // The world comes back with the protocol; the same call recovers.
    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(world.clone()))
        .spawn();
    let report = journal
        .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
        .await
        .unwrap();
    assert!(report.clean, "{report:?}");
    wait_until_held(&world, mine).await;
    assert_eq!(journal.state(mine).await, SyncState::Synchronized);

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_full_journal_refuses_a_save_and_stays_readable() {
    let dir = tempfile::tempdir().unwrap();
    let key = [5; 32];
    let (first, second) = {
        let journal = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
        let first = journal.save("text/plain", b"kept one").await.unwrap();
        let second = journal.save("text/plain", b"kept two").await.unwrap();
        (first, second)
    };

    // Storage-full, injected as a zero budget: the store the open
    // itself created already meets it, so every save is refused.
    let full = ClientJournal::open_with_storage_budget(dir.path(), SigningKey::from_bytes(&key), 0)
        .unwrap();
    let refused = full.save("text/plain", b"never written").await;
    let error = refused.expect_err("a full journal accepted a save");
    assert!(
        error.to_string().contains("storage is full"),
        "the refusal does not name storage exhaustion: {error}"
    );

    // The last valid journal is intact and readable in the same
    // process, and the unsynchronized work is reported, not hidden.
    assert!(full.holds(first).await && full.holds(second).await);
    assert_eq!(full.unsynchronized().await.unwrap(), vec![first, second]);
    drop(full);

    // A reopen sees the same journal: both events, same report, and a
    // save succeeds again once storage has room.
    let reopened = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
    assert!(reopened.holds(first).await && reopened.holds(second).await);
    assert_eq!(
        reopened.unsynchronized().await.unwrap(),
        vec![first, second]
    );
    let third = reopened
        .save("text/plain", b"after recovery")
        .await
        .unwrap();
    assert_eq!(
        reopened.unsynchronized().await.unwrap(),
        vec![first, second, third]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn test_an_unreadable_journal_subtree_refuses_a_save_and_writes_nothing() {
    // A budget measurement that cannot inspect every path must refuse
    // the save before writing, not act on the partial count: an
    // unreadable subtree hides bytes, so a save accepted on the
    // visible count could push the journal past its budget.
    let dir = tempfile::tempdir().unwrap();
    let key = [11; 32];
    let kept = {
        let journal = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
        journal.save("text/plain", b"kept one").await.unwrap()
    };

    let budgeted =
        ClientJournal::open_with_storage_budget(dir.path(), SigningKey::from_bytes(&key), 1 << 40)
            .unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::write(locked.join("event"), b"hidden event").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();

        // Portable seam: a privileged runner (root) can still list a
        // mode-000 directory, so the failure cannot be reproduced
        // there; restore and skip instead of asserting a lie.
        if std::fs::read_dir(&locked).is_ok() {
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }
        let refused = budgeted.save("text/plain", b"never written").await;
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        let error = refused.expect_err("a save past an unreadable subtree was accepted");
        assert!(
            error.to_string().contains("cannot measure"),
            "the refusal does not name the failed measurement: {error}"
        );
    }

    // The last valid journal is intact, and a save succeeds again once
    // every path is inspectable.
    assert!(budgeted.holds(kept).await);
    assert_eq!(budgeted.unsynchronized().await.unwrap(), vec![kept]);
    let after = budgeted
        .save("text/plain", b"after recovery")
        .await
        .unwrap();
    assert_eq!(budgeted.unsynchronized().await.unwrap(), vec![kept, after]);
}

/// The bytes held by the files under `dir`, recursively. Test-only
/// mirror of the journal's own budget measurement.
fn test_dir_bytes(dir: &std::path::Path) -> u64 {
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(path) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&path) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if let Ok(metadata) = entry.metadata() {
                total = total.saturating_add(metadata.len());
            }
        }
    }
    total
}

#[tokio::test(flavor = "multi_thread")]
async fn test_concurrent_saves_cannot_pass_the_same_stale_budget_measurement() {
    // A race on the budget check must behave exactly like the same
    // saves run one after another: the same number accepted, the same
    // final size, and every excess save refused with the storage-full
    // error. Before the check-and-publish were serialized, concurrent
    // saves could all observe usage below the budget before any of
    // them published, so the race accepted more saves than the
    // sequential run and pushed the journal further over budget.
    let key = [7; 32];
    let content = b"race payload, same bytes every save";
    let barrier_saves = 8usize;

    // Sequential oracle: fresh journal, same key, same budget, same
    // content, saves one at a time until refused. The budget is sized
    // from a probe journal so a few saves fit and the rest refuse.
    let probe_dir = tempfile::tempdir().unwrap();
    let probe = ClientJournal::open(probe_dir.path(), SigningKey::from_bytes(&key)).unwrap();
    let mut probe_used = Vec::new();
    for _ in 0..6 {
        probe.save("text/plain", content).await.unwrap();
        probe_used.push(test_dir_bytes(probe_dir.path()));
    }
    // Room for three probe saves, plus one byte: the fourth sequential
    // save still fits the check, the fifth finds the budget exhausted.
    let budget = probe_used[2] + 1;

    let seq_dir = tempfile::tempdir().unwrap();
    let sequential = ClientJournal::open_with_storage_budget(
        seq_dir.path(),
        SigningKey::from_bytes(&key),
        budget,
    )
    .unwrap();
    let mut sequential_accepted = 0usize;
    let mut sequential_refused = 0usize;
    for _ in 0..barrier_saves + 8 {
        match sequential.save("text/plain", content).await {
            Ok(_) => sequential_accepted += 1,
            Err(error) => {
                assert!(
                    error.to_string().contains("storage is full"),
                    "sequential refusal names something else: {error}"
                );
                sequential_refused += 1;
            }
        }
    }
    assert!(sequential_accepted >= 1, "budget fits no save at all");
    assert!(sequential_refused >= 1, "budget refuses no save at all");
    let sequential_used = test_dir_bytes(seq_dir.path());

    // The race: the same journal shape, the same budget, all saves
    // released at once from a barrier.
    let race_dir = tempfile::tempdir().unwrap();
    let raced = Arc::new(
        ClientJournal::open_with_storage_budget(
            race_dir.path(),
            SigningKey::from_bytes(&key),
            budget,
        )
        .unwrap(),
    );
    let barrier = Arc::new(tokio::sync::Barrier::new(barrier_saves + 8));
    let mut handles = Vec::new();
    for _ in 0..barrier_saves + 8 {
        let journal = Arc::clone(&raced);
        let gate = Arc::clone(&barrier);
        handles.push(tokio::spawn(async move {
            gate.wait().await;
            journal.save("text/plain", content).await
        }));
    }
    let mut race_accepted = Vec::new();
    let mut race_refused = 0usize;
    for handle in handles {
        match handle.await.unwrap() {
            Ok(id) => race_accepted.push(id),
            Err(error) => {
                assert!(
                    error.to_string().contains("storage is full"),
                    "raced refusal names something else: {error}"
                );
                race_refused += 1;
            }
        }
    }

    assert_eq!(
        race_accepted.len(),
        sequential_accepted,
        "the race accepted {} saves, the sequential run {}",
        race_accepted.len(),
        sequential_accepted
    );
    assert!(race_refused >= 1, "the race refused no save at all");
    assert!(
        test_dir_bytes(race_dir.path()) <= sequential_used,
        "the race left the journal larger than the sequential run"
    );

    // A refused save changes nothing: every accepted event stays
    // readable and reported as unsynchronized work (order-insensitive:
    // the report follows chain order, not task-completion order).
    for id in &race_accepted {
        assert!(raced.holds(*id).await, "an accepted save is not held");
    }
    let reported = raced.unsynchronized().await.unwrap();
    assert_eq!(reported.len(), race_accepted.len());
    for id in &race_accepted {
        assert!(reported.contains(id), "an accepted save is not reported");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn test_the_unsynchronized_report_empties_after_a_clean_session() {
    let client_dir = tempfile::tempdir().unwrap();
    let world_dir = tempfile::tempdir().unwrap();
    let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[6; 32])).unwrap();
    let world = world(world_dir.path());
    let mine = journal.save("text/plain", b"report me").await.unwrap();
    assert_eq!(journal.unsynchronized().await.unwrap(), vec![mine]);

    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(world.clone()))
        .spawn();
    let client = endpoint().await;
    let report = journal
        .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
        .await
        .unwrap();
    assert!(report.clean, "{report:?}");
    assert_eq!(
        journal.unsynchronized().await.unwrap(),
        Vec::<Hash>::new(),
        "a clean session left work reported as unsynchronized"
    );

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_reopen_forgets_confirmations() {
    let client_dir = tempfile::tempdir().unwrap();
    let world_dir = tempfile::tempdir().unwrap();
    let key = [4; 32];
    let world = world(world_dir.path());
    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(world.clone()))
        .spawn();
    let client = endpoint().await;

    let mine = {
        let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&key)).unwrap();
        let mine = journal.save("text/plain", b"confirmed once").await.unwrap();
        let report = journal
            .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
            .await
            .unwrap();
        assert!(report.clean, "{report:?}");
        assert_eq!(journal.state(mine).await, SyncState::Synchronized);
        mine
    };
    let reopened = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&key)).unwrap();
    assert_eq!(reopened.state(mine).await, SyncState::SavedLocally);
    let report = reopened
        .reconnect_sync(&client, loopback(&server), &open_gate(), 20)
        .await
        .unwrap();
    assert!(report.clean && report.sent == 0, "{report:?}");
    assert_eq!(reopened.state(mine).await, SyncState::Synchronized);

    router.shutdown().await.unwrap();
    client.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_handoff_confirms_only_the_destination_that_holds_each_save() {
    // Oracle: the two independent stores must contain the original IDs.
    // A clean session on either side cannot clear work for the other.
    let client_dir = tempfile::tempdir().unwrap();
    let server_dir = tempfile::tempdir().unwrap();
    let peer_dir = tempfile::tempdir().unwrap();
    let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[1; 32])).unwrap();
    let server_store = world(server_dir.path());
    let peer_store = Arc::new(Mutex::new(
        LocalEvents::open(peer_dir.path(), SigningKey::from_bytes(&[8; 32])).unwrap(),
    ));
    let server = endpoint().await;
    let peer = endpoint().await;
    let server_router = Router::builder(server.clone())
        .accept(ALPN, EventSyncProtocol::new(server_store.clone()))
        .spawn();
    let peer_router = Router::builder(peer.clone())
        .accept(ALPN, EventSyncProtocol::new(peer_store.clone()))
        .spawn();
    let client = endpoint().await;
    let first = journal.save("text/plain", b"server leg").await.unwrap();
    let primary = JournalRoute::Primary(loopback(&server));
    let direct = JournalRoute::Peer(loopback(&peer));
    let start = journal
        .reconnect_via(&client, primary.clone(), &open_gate(), 20)
        .await
        .unwrap();
    assert!(start.sync.clean && !start.fell_back);
    assert_eq!(start.destination, server.id());
    wait_until_held(&server_store, first).await;
    assert_eq!(
        journal.unsynchronized_for(peer.id()).await.unwrap(),
        [first]
    );

    let next = journal.save("text/plain", b"offline edit").await.unwrap();
    let theirs = peer_store
        .lock()
        .await
        .publish("text/plain", b"peer edit", &[])
        .unwrap()
        .id;
    // A fresh dialer cannot use a cached path to the server. Point its
    // primary address at a bound, silent UDP socket on the loopback network.
    let sink = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let stalled = EndpointAddr::from_parts(
        server.id(),
        [iroh::TransportAddr::Ip(sink.local_addr().unwrap())],
    );
    let offline = endpoint().await;
    let fallback = JournalRoute::PreferPrimary {
        primary: stalled,
        peer: loopback(&peer),
        dial_budget: Duration::from_millis(150),
    };
    let moved = journal
        .reconnect_via(&offline, fallback, &open_gate(), 1)
        .await
        .unwrap();
    assert!(moved.fell_back && !moved.sync.clean);
    assert_eq!(moved.destination, peer.id());
    assert_eq!(
        journal.unsynchronized_for(peer.id()).await.unwrap(),
        [first, next]
    );
    let settled = journal
        .reconnect_via(&offline, direct, &open_gate(), 20)
        .await
        .unwrap();
    assert!(settled.sync.clean && !settled.fell_back);
    assert!(journal.holds(theirs).await);
    wait_until_held(&peer_store, first).await;
    wait_until_held(&peer_store, next).await;
    assert!(server_store.lock().await.history(next).is_err());
    assert!(
        journal
            .unsynchronized_for(peer.id())
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        journal.unsynchronized_for(server.id()).await.unwrap(),
        [next]
    );
    assert!(journal.unsynchronized().await.unwrap().is_empty());

    let recovered = JournalRoute::PreferPrimary {
        primary: loopback(&server),
        peer: loopback(&peer),
        dial_budget: Duration::from_secs(10),
    };
    let back = journal
        .reconnect_via(&client, recovered, &open_gate(), 20)
        .await
        .unwrap();
    assert!(back.sync.clean && !back.fell_back);
    assert_eq!(back.destination, server.id());
    wait_until_held(&server_store, next).await;
    wait_until_held(&server_store, theirs).await;
    assert!(
        journal
            .unsynchronized_for(server.id())
            .await
            .unwrap()
            .is_empty()
    );
    let repeat = journal
        .reconnect_via(&client, primary, &open_gate(), 1)
        .await
        .unwrap();
    assert!(repeat.sync.clean);
    assert_eq!((repeat.sync.sent, repeat.sync.received), (0, 0));

    server_router.shutdown().await.unwrap();
    peer_router.shutdown().await.unwrap();
    offline.close().await;
    client.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupted_remote_commit_keeps_destination_pending() {
    let client_dir = tempfile::tempdir().unwrap();
    let remote_dir = tempfile::tempdir().unwrap();
    let journal =
        ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[11; 32])).unwrap();
    let remote_store = world(remote_dir.path());
    // The remote event gives its sender a first record at which to cut after
    // the client's event has committed on the destination.
    let remote_event = remote_store
        .lock()
        .await
        .publish("text/plain", b"already on destination", &[])
        .unwrap()
        .id;
    let mine = journal
        .save("text/plain", b"accepted before disconnect")
        .await
        .unwrap();

    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::new(remote_store.clone()).with_test_cut_after_commit(),
        )
        .spawn();
    let client = endpoint().await;
    let peer = endpoint().await;
    let route = JournalRoute::Primary(loopback(&server));

    let interrupted = journal
        .reconnect_via(&client, route.clone(), &open_gate(), 20)
        .await;
    assert!(
        interrupted.is_err(),
        "the destination cut returned a clean session"
    );
    wait_until_held(&remote_store, mine).await;
    assert!(remote_store.lock().await.history(mine).is_ok());
    assert_eq!(
        journal.unsynchronized_for(server.id()).await.unwrap(),
        [mine]
    );
    assert_eq!(journal.unsynchronized_for(peer.id()).await.unwrap(), [mine]);

    let reconciled = journal
        .reconnect_via(&client, route, &open_gate(), 20)
        .await
        .unwrap();
    assert!(
        reconciled.sync.clean,
        "no clean reconciliation: {reconciled:?}"
    );
    assert!(journal.holds(remote_event).await);
    assert!(
        journal
            .unsynchronized_for(server.id())
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(journal.unsynchronized_for(peer.id()).await.unwrap(), [mine]);

    router.shutdown().await.unwrap();
    client.close().await;
    peer.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupted_page_commit_keeps_destination_pending() {
    // Match the event-count batch bound, then include one event from the next page.
    const RANGE_BATCH_EVENTS: usize = 256;

    let client_dir = tempfile::tempdir().unwrap();
    let remote_dir = tempfile::tempdir().unwrap();
    let journal =
        ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[12; 32])).unwrap();
    let remote_store = world(remote_dir.path());
    // A remote event gives the acceptor an outgoing record at which to cut,
    // after its first committed batch.
    let remote_event = remote_store
        .lock()
        .await
        .publish("text/plain", b"already on destination", &[])
        .unwrap()
        .id;
    let mut mine = Vec::with_capacity(RANGE_BATCH_EVENTS + 1);
    for index in 0..=RANGE_BATCH_EVENTS {
        mine.push(
            journal
                .save("text/plain", format!("page event {index}").as_bytes())
                .await
                .unwrap(),
        );
    }

    let server = endpoint().await;
    let router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::new(remote_store.clone()).with_test_cut_after_commit(),
        )
        .spawn();
    let client = endpoint().await;
    let peer = endpoint().await;
    let route = JournalRoute::Primary(loopback(&server));

    let interrupted = journal
        .reconnect_via(&client, route.clone(), &open_gate(), 20)
        .await;
    assert!(
        interrupted.is_err(),
        "the range cut returned a clean session"
    );
    let committed = {
        let remote_store = remote_store.lock().await;
        mine.iter()
            .copied()
            .filter(|id| remote_store.history(*id).is_ok())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        committed.len(),
        RANGE_BATCH_EVENTS,
        "the cut should preserve one full committed page and interrupt before the next"
    );
    let committed_id = committed[0];
    assert!(remote_store.lock().await.history(committed_id).is_ok());
    let server_pending = journal.unsynchronized_for(server.id()).await.unwrap();
    assert_eq!(server_pending.len(), mine.len());
    assert!(
        committed.iter().all(|id| server_pending.contains(id)),
        "every committed page event is still pending destination acknowledgement"
    );
    assert!(server_pending.contains(&committed_id));
    assert_eq!(journal.unsynchronized_for(peer.id()).await.unwrap(), mine);

    let reconciled = journal
        .reconnect_via(&client, route, &open_gate(), 20)
        .await
        .unwrap();
    assert!(
        reconciled.sync.clean,
        "no clean reconciliation: {reconciled:?}"
    );
    assert!(journal.holds(remote_event).await);
    assert!(
        journal
            .unsynchronized_for(server.id())
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(journal.unsynchronized_for(peer.id()).await.unwrap(), mine);

    router.shutdown().await.unwrap();
    client.close().await;
    peer.close().await;
    server.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_route_never_retries_a_policy_refusal_on_another_replica() {
    use id_events::event_sync::gate;
    use id_events::pull_policy::PullPolicy;
    let client_dir = tempfile::tempdir().unwrap();
    let server_dir = tempfile::tempdir().unwrap();
    let peer_dir = tempfile::tempdir().unwrap();
    let journal = ClientJournal::open(client_dir.path(), SigningKey::from_bytes(&[1; 32])).unwrap();
    let server = endpoint().await;
    let peer = endpoint().await;
    let client = endpoint().await;
    let peer_store = world(peer_dir.path());
    let server_router = Router::builder(server.clone())
        .accept(
            ALPN,
            EventSyncProtocol::with_gate(world(server_dir.path()), gate(PullPolicy::Members)),
        )
        .spawn();
    let peer_router = Router::builder(peer.clone())
        .accept(ALPN, EventSyncProtocol::new(peer_store.clone()))
        .spawn();
    let route = JournalRoute::PreferPrimary {
        primary: loopback(&server),
        peer: loopback(&peer),
        dial_budget: Duration::from_secs(10),
    };
    let id = journal.save("text/plain", b"do not replay").await.unwrap();
    let idle = journal
        .reconnect_via(&client, route.clone(), &open_gate(), 0)
        .await
        .unwrap();
    assert_eq!(idle.sync.sessions, 0);
    assert!(!idle.fell_back && !idle.sync.clean);
    // Oracle: the server declines after the handshake. The second endpoint
    // is reachable, but must receive nothing on a protocol refusal.
    assert!(
        journal
            .reconnect_via(&client, route, &open_gate(), 10)
            .await
            .is_err()
    );
    assert!(peer_store.lock().await.history(id).is_err());
    assert_eq!(journal.unsynchronized_for(server.id()).await.unwrap(), [id]);
    assert_eq!(journal.unsynchronized_for(peer.id()).await.unwrap(), [id]);
    server_router.shutdown().await.unwrap();
    peer_router.shutdown().await.unwrap();
    client.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_supervisor_is_exclusive_and_stops_on_changed_permission() {
    use id_client::{JournalMode, JournalPlan};
    use id_events::event_sync::gate;
    use id_events::pull_policy::PullPolicy;
    use tokio::sync::watch;
    let dir = tempfile::tempdir().unwrap();
    let journal =
        Arc::new(ClientJournal::open(dir.path(), SigningKey::from_bytes(&[10; 32])).unwrap());
    let primary = endpoint().await;
    let client = endpoint().await;
    let plan = JournalPlan {
        revision: 1,
        endpoint: client.clone(),
        primary: loopback(&primary),
        mode: JournalMode::Paused,
    };
    let (tx, plans) = watch::channel(plan);
    let (updates, mut rx) = watch::channel(None);
    let limit = Duration::from_millis(100);
    let writer = journal.clone();
    let control = plans.clone();
    let progress = updates.clone();
    let task = tokio::spawn(async move {
        writer
            .supervise(control, progress, &gate(PullPolicy::Members), limit, limit)
            .await
    });
    tokio::time::timeout(Duration::from_secs(5), rx.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(rx.borrow().as_ref().unwrap().next.is_none());
    let duplicate = journal
        .supervise(plans, updates, &open_gate(), limit, limit)
        .await;
    assert!(duplicate.is_err());
    tx.send_modify(|plan| {
        plan.revision += 1;
        plan.mode = JournalMode::PrimaryOnly;
    });
    let failure = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(failure.to_string().contains("permission changed"));
    client.close().await;
    primary.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_no_designated_peer_keeps_offline_edits_local_across_restart() {
    use id_client::{JournalMode, JournalPlan};
    use tokio::sync::watch;
    let dir = tempfile::tempdir().unwrap();
    let primary = endpoint().await;
    let client = endpoint().await;
    let sink = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let plan = JournalPlan {
        revision: 9,
        endpoint: client.clone(),
        primary: EndpointAddr::from_parts(
            primary.id(),
            [iroh::TransportAddr::Ip(sink.local_addr().unwrap())],
        ),
        mode: JournalMode::default(),
    };
    let key = [11; 32];
    let dir_path = dir.path();
    let (tx, plans) = watch::channel(plan);
    let (updates, mut rx) = watch::channel(None);
    let journal = ClientJournal::open(dir_path, SigningKey::from_bytes(&key)).unwrap();
    let id = journal
        .save("text/plain", b"offline before restart")
        .await
        .unwrap();
    let task = tokio::spawn(async move {
        journal
            .supervise(
                plans,
                updates,
                &open_gate(),
                Duration::from_millis(150),
                Duration::from_secs(1),
            )
            .await
    });
    tokio::time::timeout(Duration::from_secs(5), rx.changed())
        .await
        .unwrap()
        .unwrap();
    let update = rx.borrow_and_update().clone().unwrap();
    assert!(update.delivery.is_none());
    assert_eq!(update.revision, 9);
    assert!(update.next.unwrap() >= Duration::from_secs(2));
    drop(tx);
    task.await.unwrap().unwrap();
    let reopened = ClientJournal::open(dir_path, SigningKey::from_bytes(&key)).unwrap();
    assert_eq!(
        reopened.unsynchronized_for(primary.id()).await.unwrap(),
        [id]
    );
    assert!(reopened.holds(id).await);
    client.close().await;
    primary.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn test_a_save_that_would_cross_the_budget_is_refused_before_mutation() {
    // Regression for #23571: the budget check used to look only at the
    // bytes already held, so one save whose own event carried the
    // journal across the budget was accepted; only a later save was
    // refused. The budget now binds the projected post-save size.
    let dir = tempfile::tempdir().unwrap();
    let key = [13; 32];
    let first = {
        let journal = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
        journal.save("text/plain", b"kept one").await.unwrap()
    };
    let content = b"one more event that must not fit";
    // Project the second save from the store itself, then reopen with
    // a budget one byte short of the projected post-save size: the
    // bytes already held fit the budget, the save itself does not.
    let projected = {
        let journal = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
        let events = journal.events();
        let events = events.lock().await;
        events
            .publish_projected_bytes("text/plain", content, &[])
            .unwrap()
    };
    assert!(
        projected > content.len() as u64,
        "the projection counts no event overhead: {projected}"
    );
    let used = test_dir_bytes(dir.path());
    let budgeted = ClientJournal::open_with_storage_budget(
        dir.path(),
        SigningKey::from_bytes(&key),
        used + projected - 1,
    )
    .unwrap();
    let before = test_dir_bytes(dir.path());
    let refused = budgeted.save("text/plain", content).await;
    let error = refused.expect_err("a save that would cross the budget was accepted");
    assert!(
        error.to_string().contains("storage is full"),
        "the refusal does not name storage exhaustion: {error}"
    );
    // The refusal happened before mutation: the directory is byte-for-
    // byte what it was, and the earlier event is still the whole report.
    assert_eq!(test_dir_bytes(dir.path()), before);
    assert!(budgeted.holds(first).await);
    assert_eq!(budgeted.unsynchronized().await.unwrap(), vec![first]);
    drop(budgeted);

    // A reopen sees the same journal: the kept event, nothing else.
    let reopened = ClientJournal::open(dir.path(), SigningKey::from_bytes(&key)).unwrap();
    assert!(reopened.holds(first).await);
    assert_eq!(reopened.unsynchronized().await.unwrap(), vec![first]);
}
