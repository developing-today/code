//! Synthetic comparison only. Neither ticket encoding is a wire format.
//! ABI boundary: standalone pure-Rust simulation benchmark in `id-netsim`;
//! invokes no Wasm guest exports from `../roc-world/ABI.md` (`plaza_*`, v1)
//! or `../roc-web-wasm/ABI.md` (`web_*`, v1).
use std::collections::BTreeMap;

type Stream = (u32, u32); // shard, verified history
type Floors = BTreeMap<Stream, u64>;
const STREAMS: [Stream; 4] = [(0, 7), (1, 7), (2, 7), (3, 7)];

fn compact(writes: &[(Stream, u64)]) -> Floors {
    let mut floors = Floors::new();
    for &(stream, position) in writes {
        floors
            .entry(stream)
            .and_modify(|floor| *floor = (*floor).max(position))
            .or_insert(position);
    }
    floors
}

// Model one count prefix and fixed-width shard, history and position fields.
// No claim about the space cost of a real signed ticket or storage encoding.
fn encoded_size(writes: impl IntoIterator<Item = (Stream, u64)>) -> usize {
    let mut bytes = vec![0; 4];
    let mut count = 0_u32;
    for ((shard, history), position) in writes {
        bytes.extend(shard.to_be_bytes());
        bytes.extend(history.to_be_bytes());
        bytes.extend(position.to_be_bytes());
        count += 1;
    }
    bytes[..4].copy_from_slice(&count.to_be_bytes());
    bytes.len()
}

fn satisfies(stream: Stream, floor: u64, observed: &Floors) -> bool {
    observed.get(&stream).is_some_and(|got| *got >= floor)
}

#[test]
fn compact_tickets_preserve_miss_rates_at_each_replica_lag() {
    let mut writes = Vec::new();
    for position in (1..=8).rev() {
        for stream in STREAMS {
            writes.push((stream, position));
        }
    }
    let semantic_floors = compact(&writes);
    assert_eq!(encoded_size(writes.iter().copied()), 516);
    assert_eq!(encoded_size(semantic_floors.clone()), 68);
    let mut misses = Vec::new();
    for lag in [0_u64, 1, 2, 4, 8] {
        let mut miss_count = 0;
        for replica in 0..16 {
            let observed: Floors = STREAMS
                .into_iter()
                .map(|stream| {
                    let slack = (replica + u64::from(stream.0)) % 16;
                    (stream, 8 + slack - lag)
                })
                .collect();
            // Fine-grained oracle: independently require every acknowledged write.
            let exact = writes
                .iter()
                .all(|&(stream, position)| satisfies(stream, position, &observed));
            let coarse = semantic_floors
                .iter()
                .all(|(&stream, &floor)| satisfies(stream, floor, &observed));
            assert_eq!(exact, coarse, "lag={lag}, replica={replica}");
            miss_count += usize::from(!exact);
        }
        misses.push(miss_count);
    }
    assert_eq!(misses, [0, 4, 5, 7, 11]);
}

#[test]
fn a_different_history_never_satisfies_a_position() {
    let writes = [((0, 7), 5), ((0, 8), 2)];
    let floors = compact(&writes);
    assert_eq!(floors.len(), 2);
    let only_newer = Floors::from([((0, 8), 100)]);
    assert!(satisfies((0, 8), 2, &only_newer));
    assert!(!satisfies((0, 7), 5, &only_newer));
    assert!(
        !floors
            .iter()
            .all(|(&stream, &floor)| satisfies(stream, floor, &only_newer))
    );
}
