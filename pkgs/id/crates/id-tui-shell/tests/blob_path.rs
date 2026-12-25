//! The supported blob path for the TUI world mux (#26747).
//!
//! The mux fills its blob store in process: it reads an app's Wasm,
//! hashes the bytes itself and hands them to
//! `WorldService::install_wasm`, which checks the size bound and the
//! claimed BLAKE3 hash before it pins anything. There is no F13.1
//! `blob_announce` client frame, so the contract checker refuses one
//! in every phase and no host path has to act on an unverified hash.
//! The design record is in `book/design/shells-surfaces.md`.

#![cfg(feature = "world-mux")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id::shell_contract::Phase;
use id_caps::world_limits::MAX_WORLD_MODULE_BYTES;
use id_tui_shell::frames::{self, FrameError};
use id_worlds::world::{WorldCore, WorldHandle, WorldLimits};
use id_worlds::world_session::{InstallError, WorldService, module_hash};
use iroh_blobs::Hash;
use iroh_blobs::api::Store;
use iroh_blobs::api::blobs::BlobStatus;
use iroh_blobs::store::mem::MemStore;
use serde_json::json;

const TIC_TAC_TOE_WASM: &[u8] =
    include_bytes!("../../../apps/tic-tac-toe/program/tic-tac-toe.wasm");
const ADMIN: &str = "blob-path-admin";
const ALL_PHASES: [Phase; 5] = [
    Phase::Opening,
    Phase::Query,
    Phase::Install,
    Phase::Joined,
    Phase::Closed,
];

fn service(store: &Store) -> WorldService {
    let world = WorldHandle::spawn(WorldCore::new("blob-path", WorldLimits::default()).unwrap());
    WorldService::new(world, Some(ADMIN.to_owned())).with_blob_store(store.clone())
}

async fn status(store: &Store, hash: Hash) -> BlobStatus {
    store.blobs().status(hash).await.unwrap()
}

#[test]
fn blob_announce_is_not_an_f13_1_client_frame() {
    let frame = json!({
        "type": "blob_announce",
        "hash": module_hash(TIC_TAC_TOE_WASM),
        "size": TIC_TAC_TOE_WASM.len(),
    });
    for phase in ALL_PHASES {
        let refused = frames::checked(frame.clone(), phase);
        assert!(
            matches!(refused, Err(FrameError::OutOfContract(_))),
            "phase {phase:?} accepted a blob_announce frame: {refused:?}"
        );
    }
}

#[tokio::test]
async fn module_bytes_are_pinned_under_their_own_hash() {
    let store: Store = MemStore::new().into();
    let world = service(&store);
    let claimed = module_hash(TIC_TAC_TOE_WASM);
    let (installed, _) = world
        .install_wasm(Some(ADMIN), TIC_TAC_TOE_WASM.to_vec(), 7, &claimed)
        .await
        .unwrap();
    assert_eq!(installed, claimed);
    let len = u64::try_from(TIC_TAC_TOE_WASM.len()).unwrap();
    match status(&store, Hash::new(TIC_TAC_TOE_WASM)).await {
        BlobStatus::Complete { size } => assert_eq!(size, len),
        other => panic!("module blob not pinned: {other:?}"),
    }
}

#[tokio::test]
async fn a_hash_that_is_not_the_bytes_hash_is_refused_and_nothing_is_pinned() {
    let store: Store = MemStore::new().into();
    let world = service(&store);
    let right = module_hash(TIC_TAC_TOE_WASM);
    let wrong = [
        module_hash(b"some other bytes"),
        right.to_ascii_uppercase(),
        right[..right.len() - 2].to_owned(),
        "not-a-hash".to_owned(),
        String::new(),
    ];
    for claimed in wrong {
        let refused = world
            .install_wasm(Some(ADMIN), TIC_TAC_TOE_WASM.to_vec(), 7, &claimed)
            .await;
        assert_eq!(
            refused.map(|_| ()),
            Err(InstallError::InvalidUpload),
            "claimed hash {claimed:?}"
        );
    }
    assert!(!matches!(
        status(&store, Hash::new(TIC_TAC_TOE_WASM)).await,
        BlobStatus::Complete { .. }
    ));
}

#[tokio::test]
async fn the_size_bound_is_the_world_module_limit() {
    let store: Store = MemStore::new().into();
    let world = service(&store);

    // One byte over the limit is refused as an upload, before compilation.
    let over = vec![0u8; MAX_WORLD_MODULE_BYTES + 1];
    let refused = world
        .install_wasm(Some(ADMIN), over.clone(), 7, &module_hash(&over))
        .await;
    assert_eq!(refused.map(|_| ()), Err(InstallError::InvalidUpload));

    // Exactly at the limit passes the size and hash checks; these bytes
    // are not a module, so the refusal comes from compilation instead.
    let at = vec![0u8; MAX_WORLD_MODULE_BYTES];
    let refused = world
        .install_wasm(Some(ADMIN), at.clone(), 7, &module_hash(&at))
        .await;
    assert_eq!(refused.map(|_| ()), Err(InstallError::InvalidModule));

    // Empty bytes are below the bound.
    let refused = world
        .install_wasm(Some(ADMIN), Vec::new(), 7, &module_hash(&[]))
        .await;
    assert_eq!(refused.map(|_| ()), Err(InstallError::InvalidUpload));

    for bytes in [&over, &at] {
        assert!(!matches!(
            status(&store, Hash::new(bytes)).await,
            BlobStatus::Complete { .. }
        ));
    }
}
