#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{CounterRegistry, Counters, Direction};

#[test]
fn counter_registry_tracks_directions_sorts_snapshots_and_prunes() {
    let mut reg = CounterRegistry::new();
    let local = [1u8; 32];
    let peer_b = [20u8; 32];
    let peer_a = [10u8; 32];

    reg.record(local, peer_b, 2, 100, Some(Direction::Inbound), 1_000);
    reg.record(local, peer_b, 3, 250, Some(Direction::Outbound), 1_500);
    reg.record(local, peer_b, 1, 50, None, 1_500);
    reg.record(local, peer_a, 4, 400, Some(Direction::Inbound), 5_000);

    assert_eq!(
        reg.get(&local, &peer_b),
        Some(Counters {
            frames: 6,
            bytes: 400
        })
    );

    let snap = reg.snapshot();
    assert_eq!(snap.len(), 2);
    assert_eq!(snap[0].0.1, peer_a);
    assert_eq!(snap[1].0.1, peer_b);

    let dir = reg.snapshot_directional();
    assert_eq!(
        dir[1].1.inbound,
        Counters {
            frames: 2,
            bytes: 100
        }
    );
    assert_eq!(
        dir[1].1.outbound,
        Counters {
            frames: 3,
            bytes: 250
        }
    );
    assert_eq!(
        dir[1].1.unattributed,
        Counters {
            frames: 1,
            bytes: 50
        }
    );
    assert_eq!(
        dir[1].1.total(),
        Counters {
            frames: 6,
            bytes: 400
        }
    );

    // At now=5_500 with retention=4_000: peer_b (last_seen=1_500, age=4_000) is pruned; peer_a stays.
    assert_eq!(reg.prune(5_500, 4_000), 1);
    assert!(reg.get(&local, &peer_b).is_none());
    assert!(reg.get(&local, &peer_a).is_some());
}
