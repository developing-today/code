#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_cli::match_audit::{
    CheckpointV0, EntryBodyV0, FORMAT_VERSION_V0, HeaderV0, PlayerV0, TIC_TAC_TOE_REFERENCE_ID,
    U64_LE_RNG_V0, chain_entry, header_hash,
};
use p2panda_core::Hash;

#[test]
fn match_audit_header_hash_and_chain_entry_are_deterministic() {
    assert_eq!(FORMAT_VERSION_V0, 0);
    assert_eq!(TIC_TAC_TOE_REFERENCE_ID, "id.apps.tic-tac-toe/reference-v0");
    assert_eq!(U64_LE_RNG_V0, "id.seed.u64-le/v0");

    let header = HeaderV0 {
        version: FORMAT_VERSION_V0,
        match_id: "m-1".to_owned(),
        world_id: "w-1".to_owned(),
        program_id: TIC_TAC_TOE_REFERENCE_ID.to_owned(),
        program_hash: Hash::digest(b"prog"),
        rules_hash: Hash::digest(b"rules"),
        tick_rate: 60,
        rng_algorithm: U64_LE_RNG_V0.to_owned(),
        seed_commitment: Hash::digest(b"seed"),
        initial_state_hash: Hash::digest(b"init"),
        players: vec![PlayerV0 {
            id: [1u8; 32],
            role: "x".to_owned(),
        }],
        start_tick: 0,
    };

    let h1 = header_hash(&header).unwrap();
    let h2 = header_hash(&header).unwrap();
    assert_eq!(h1, h2);

    let entry = chain_entry(
        h1,
        EntryBodyV0::Checkpoint(CheckpointV0 {
            tick: 10,
            state_hash: Hash::digest(b"state-10"),
            snapshot: None,
        }),
    )
    .unwrap();
    assert_eq!(entry.previous_hash, h1);
}
