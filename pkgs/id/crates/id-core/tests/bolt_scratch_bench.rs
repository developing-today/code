//! Scratch timing harness for the Bolt apply_announcement measurement.
//! Not a correctness test: prints elapsed time for 2,000 complete
//! announcements against a 20,000-row single-world provider table.
use std::time::Instant;

use id_core::holders::{HeldRanges, HolderAnnouncement, ProviderTable};
use iroh_base::{EndpointId, SecretKey};
use iroh_blobs::Hash;

fn node(n: u16) -> EndpointId {
    let mut bytes = [0u8; 32];
    bytes[0..2].copy_from_slice(&n.to_le_bytes());
    SecretKey::from_bytes(&bytes).public()
}

fn hash_for(i: u16, j: u32) -> Hash {
    let mut bytes = [0u8; 32];
    bytes[0..2].copy_from_slice(&i.to_le_bytes());
    bytes[2..6].copy_from_slice(&j.to_le_bytes());
    Hash::from(bytes)
}

#[test]
fn bench_apply_announcement_replacement() {
    let world = Some("public:bench".to_string());
    let t = ProviderTable::new();
    let now = Instant::now();
    let endpoints: Vec<EndpointId> = (0..100u16).map(node).collect();
    for (i, ep) in endpoints.iter().enumerate() {
        for j in 0..200u32 {
            t.record(
                world.clone(),
                hash_for(i as u16, j),
                *ep,
                HeldRanges::Complete,
                now,
            );
        }
    }
    assert_eq!(t.len(), 20_000);

    let start = Instant::now();
    for k in 0..2_000usize {
        let i = k % 100;
        let hashes: Vec<Hash> = (0..200u32).map(|j| hash_for(i as u16, j)).collect();
        let ann = HolderAnnouncement::new(endpoints[i], world.clone(), hashes, 1);
        t.apply_announcement(&ann, Instant::now());
    }
    println!(
        "BOLT_BENCH apply_announcement x2000 over 20000-row world: {:?}",
        start.elapsed()
    );
    assert_eq!(t.len(), 20_000);
}
