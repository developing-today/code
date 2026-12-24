//! Cold-process recovery coverage for multi-room Loomdeep duels (#24399).
//!
//! The oracle compares participant snapshots, guest views and Roc records
//! against uninterrupted control rooms. A child host exits without shutting
//! down after committing Moss's pending `z` order; the parent opens each room
//! from durable storage, retries that same order using the original seat
//! capability, then lets Iris finish one day. This is an isolated host/journal
//! experiment, not a public load test or a claim about 32+ participant limits.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use crate::world::{JoinCapability, Records, WorldLimits, WorldScopes, WorldSnapshot};
use crate::world_limits::RuntimeLimits;
use crate::world_session::{WorldService, module_hash};
use crate::world_store::{OpenReport, open_world};
use serde::{Deserialize, Serialize};

type RoomServices = BTreeMap<String, WorldService>;

const CHILD_ROOT: &str = "ID_LOOMDEEP_RECOVERY_ROOT";
const CHILD_POPULATION: &str = "ID_LOOMDEEP_RECOVERY_POPULATION";
const CHILD_EXIT: i32 = 74;
const ROOMS: [&str; 4] = [
    "loomdeep-alpha",
    "loomdeep-beta",
    "loomdeep-gamma",
    "loomdeep-delta",
];
const ORDER_MOSS: &[u8] = b"SNNNNNFNNNNN";
const ORDER_IRIS: &[u8] = b"MNNNNNFNNNNN";

#[derive(Debug, Serialize, Deserialize)]
struct RoomInvites {
    by_room: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Observation {
    snapshot: WorldSnapshot,
    view: Option<String>,
    records: Records,
}

fn data_root_with(names: &[&str]) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    for name in names {
        std::fs::create_dir_all(root.path().join(name).join("modules")).unwrap();
    }
    root
}

fn loomdeep_wasm() -> Vec<u8> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/loomdeep/program/loomdeep.wasm");
    std::fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "Loomdeep module missing at {}; run apps/loomdeep/program/build.sh first: {error}",
            path.display()
        )
    })
}

async fn open_loomdeep_room(dir: &Path, room: &str, wasm: &[u8]) -> (WorldService, OpenReport) {
    std::fs::create_dir_all(dir.join("modules")).unwrap();
    let blobs: iroh_blobs::api::Store = iroh_blobs::store::mem::MemStore::new().into();
    let (service, report) = open_world(
        dir,
        room,
        WorldLimits::default(),
        RuntimeLimits::default(),
        move |handle| {
            WorldService::new(handle, Some("loomdeep-test-admin".to_owned())).with_blob_store(blobs)
        },
    )
    .await
    .unwrap();
    let hash = module_hash(wasm);
    if report.module_hash.is_none() {
        // Loomdeep subscribes to players immediately. Grant it before
        // install so a journaled subscription refusal cannot become a
        // sixth replay event alongside the five participant inputs.
        service
            .world()
            .update_caps(vec!["players".to_owned()], Vec::new())
            .await
            .unwrap();
        service
            .install_wasm(Some("loomdeep-test-admin"), wasm.to_vec(), 0, &hash)
            .await
            .unwrap();
    } else {
        assert_eq!(report.module_hash.as_deref(), Some(hash.as_str()));
    }
    // On restart the same grant must come from the durable journal.
    let caps = service.world().caps_report().await.unwrap();
    assert!(caps.effective.iter().any(|cap| cap == "players"));
    assert_eq!(report.program_error, None);
    (service, report)
}

async fn prepare_duel(service: &WorldService) -> Vec<String> {
    let (_, moss) = service
        .world()
        .issue("Moss", WorldScopes::GUEST)
        .await
        .unwrap();
    let (_, iris) = service
        .world()
        .issue("Iris", WorldScopes::GUEST)
        .await
        .unwrap();
    for (token, input) in [
        (moss.clone(), b"p".as_slice()),
        (iris.clone(), b"p".as_slice()),
        (moss.clone(), ORDER_MOSS),
        (iris.clone(), ORDER_IRIS),
    ] {
        service.world().input(token, input.to_vec()).await.unwrap();
    }
    vec![moss.expose().to_owned(), iris.expose().to_owned()]
}

async fn observation(service: &WorldService, wire: &str) -> Observation {
    let token = JoinCapability::from_wire(wire.to_owned());
    let mut snapshot = service.world().snapshot(token.clone()).await.unwrap();
    // snapshot_unchecked collects the roster from a HashMap. A fresh host
    // has a different hash seed. Compare every participant by stable seat
    // ID while preserving the exact order of the committed events.
    snapshot.participants.sort_unstable_by_key(|seat| seat.id);
    let view = service.world().view(token).await.unwrap();
    let records = service.world().records().1.as_ref().clone();
    Observation {
        snapshot,
        view,
        records,
    }
}

async fn open_control_rooms(root: &Path, rooms: usize, wasm: &[u8]) -> (RoomServices, RoomInvites) {
    let mut services = BTreeMap::new();
    let mut by_room = BTreeMap::new();
    for room in ROOMS.iter().take(rooms) {
        let (service, _) = open_loomdeep_room(&root.join(room), room, wasm).await;
        let invites = prepare_duel(&service).await;
        // Moss's first `z` creates the pending order. The second is the
        // client's retry after its acknowledgement is treated as lost.
        service
            .world()
            .input(JoinCapability::from_wire(invites[0].clone()), b"z".to_vec())
            .await
            .unwrap();
        services.insert((*room).to_owned(), service);
        by_room.insert((*room).to_owned(), invites);
    }
    (services, RoomInvites { by_room })
}

#[tokio::test]
#[ignore = "requires the Roc-built Loomdeep module; run via the roc-examples check"]
async fn multi_room_host_process_cut_child() {
    let Ok(root) = std::env::var(CHILD_ROOT) else {
        return;
    };
    let root = PathBuf::from(root);
    let population = std::env::var(CHILD_POPULATION)
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let rooms = population / 2;
    assert!(matches!(population, 2 | 8));
    let wasm = loomdeep_wasm();
    let mut services = Vec::new();
    let mut by_room = BTreeMap::new();
    for room in ROOMS.iter().take(rooms) {
        let (service, _) = open_loomdeep_room(&root.join(room), room, &wasm).await;
        let invites = prepare_duel(&service).await;
        by_room.insert((*room).to_owned(), invites);
        services.push(service);
    }
    std::fs::write(
        root.join("multi-room-invites.json"),
        serde_json::to_vec(&RoomInvites {
            by_room: by_room.clone(),
        })
        .unwrap(),
    )
    .unwrap();
    for (room, service) in ROOMS.iter().take(rooms).zip(&services) {
        // The order is committed while both plans are pending. Its event
        // acknowledgement is deliberately not returned to the parent.
        service
            .world()
            .input(
                JoinCapability::from_wire(by_room[*room][0].clone()),
                b"z".to_vec(),
            )
            .await
            .unwrap();
    }
    // Do not drop the live services or run graceful shutdown. The parent
    // restarts the host process from the exact surviving room directories.
    std::process::exit(CHILD_EXIT);
}

#[tokio::test]
#[ignore = "run by roc-examples after rebuilding the Loomdeep program module"]
async fn cold_host_recovery_keeps_multi_room_duel_state_and_pending_order() {
    let wasm = loomdeep_wasm();
    let hash = module_hash(&wasm);
    for population in [2_usize, 8] {
        let rooms = population / 2;
        let crashed_root = data_root_with(&ROOMS);
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "host::host_recovery_tests::multi_room_host_process_cut_child",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD_ROOT, crashed_root.path())
            .env(CHILD_POPULATION, population.to_string())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(CHILD_EXIT), "population {population}");

        let invites: RoomInvites = serde_json::from_slice(
            &std::fs::read(crashed_root.path().join("multi-room-invites.json")).unwrap(),
        )
        .unwrap();
        let recovery_started = Instant::now();
        let mut recovered = BTreeMap::new();
        for room in ROOMS.iter().take(rooms) {
            let (service, report) =
                open_loomdeep_room(&crashed_root.path().join(room), room, &wasm).await;
            assert_eq!(report.module_hash.as_deref(), Some(hash.as_str()));
            assert_eq!(
                report.replayed_inputs, 5,
                "{room} replayed the committed setup/order"
            );
            assert_eq!(report.program_error, None);
            recovered.insert((*room).to_owned(), service);
        }
        let recovery_ms = recovery_started.elapsed().as_secs_f64() * 1000.0;

        // The pending order and its resulting checkpoint match an uninterrupted
        // control before the lost-ack retry is sent.
        let control_root = data_root_with(&ROOMS);
        let (control, control_invites) =
            open_control_rooms(control_root.path(), rooms, &wasm).await;
        for room in ROOMS.iter().take(rooms) {
            let recovered_pending =
                observation(&recovered[*room], &invites.by_room[*room][0]).await;
            let control_pending =
                observation(&control[*room], &control_invites.by_room[*room][0]).await;
            assert_eq!(
                recovered_pending, control_pending,
                "pending state in {room}"
            );
            assert_eq!(recovered_pending.records["day"], 0);
            assert_eq!(recovered_pending.records["moss"]["ready"], 12);

            // Retrying the exact input whose ack may have been lost leaves the
            // pending order intact; Iris then chooses the one-day step.
            recovered[*room]
                .world()
                .input(
                    JoinCapability::from_wire(invites.by_room[*room][0].clone()),
                    b"z".to_vec(),
                )
                .await
                .unwrap();
            control[*room]
                .world()
                .input(
                    JoinCapability::from_wire(control_invites.by_room[*room][0].clone()),
                    b"z".to_vec(),
                )
                .await
                .unwrap();
            assert_eq!(
                observation(&recovered[*room], &invites.by_room[*room][0]).await,
                observation(&control[*room], &control_invites.by_room[*room][0]).await,
                "lost-ack retry in {room}"
            );

            recovered[*room]
                .world()
                .input(
                    JoinCapability::from_wire(invites.by_room[*room][1].clone()),
                    b"x".to_vec(),
                )
                .await
                .unwrap();
            control[*room]
                .world()
                .input(
                    JoinCapability::from_wire(control_invites.by_room[*room][1].clone()),
                    b"x".to_vec(),
                )
                .await
                .unwrap();
            let recovered_done = observation(&recovered[*room], &invites.by_room[*room][0]).await;
            let control_done =
                observation(&control[*room], &control_invites.by_room[*room][0]).await;
            assert_eq!(recovered_done, control_done, "completed day in {room}");
            assert_eq!(recovered_done.records["day"], 1);
            assert_eq!(recovered_done.records["iris"]["ram"], "MN.NNNFNNNNN");
            assert_eq!(recovered_done.records["iris"]["hp"], 15);
            assert_eq!(recovered_done.records["iris"]["food"], 21);
            assert_eq!(recovered_done.records["iris"]["ore"], 7);
            assert_eq!(recovered_done.records["moss"]["food"], 21);
        }
        eprintln!(
            "Loomdeep cold host recovery: population={population} rooms={rooms} participants={population} replayed_inputs_per_room=5 recovery_ms={recovery_ms:.3}"
        );
    }
}
