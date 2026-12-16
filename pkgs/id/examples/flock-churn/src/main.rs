//! One reproducible mutation trace with a sorted-map oracle, plus a cross-store replay.
use std::collections::BTreeMap;
use std::time::Instant;

use bevy_ecs::prelude::Component;

mod hosts;

/// A slot is reusable. Only the pair (slot, generation) identifies a bird.
#[derive(Component, shipyard::Component, Clone, Copy, Debug, PartialEq, Eq)]
struct Body {
    slot: usize,
    generation: u32,
    group: usize,
    x: u32,
    y: u32,
}

impl Body {
    fn seed(slot: usize, generation: u32) -> Self {
        let seed = (slot as u32).wrapping_mul(2654435761) ^ generation;
        Self {
            slot,
            generation,
            group: 0,
            x: seed,
            y: seed.rotate_left(13),
        }
    }

    fn step(&mut self) {
        self.x = self.x.wrapping_add(self.group as u32 + 1);
        self.y = self
            .y
            .wrapping_add(self.generation.wrapping_add(self.x >> 25));
    }
}

type Row = (Body, bool);

/// Replacement and membership changes are distinct, ordered operations.
#[derive(Clone, Copy)]
enum Action {
    Replace(Body),
    Assign {
        slot: usize,
        group: usize,
        tagged: bool,
    },
}

struct Frame {
    tick: usize,
    ops: Vec<Action>,
    group: usize,
    state: Vec<Row>,
    hits: Vec<(usize, u32)>,
}

const GROUPS: usize = 8;
const TICKS: usize = 120;
const CHECKPOINT: usize = 20;

fn tape(n: usize, rate: usize) -> (Vec<Row>, Vec<Frame>) {
    let mut live = (0..n)
        .map(|i| (i, (Body::seed(i, 0), true)))
        .collect::<BTreeMap<_, _>>();
    let initial = live.values().copied().collect();
    let mut frames = Vec::new();
    for tick in 0..TICKS {
        let mut ops = Vec::new();
        // 7919 is coprime to all supported sizes. Each pass visits distinct slots.
        for i in 0..n * rate / 100 {
            let slot = (tick * 197 + i * 7919) % n;
            let old = live[&slot];
            live.remove(&slot);
            let body = Body::seed(slot, old.0.generation + 1);
            live.insert(slot, (body, false));
            ops.push(Action::Replace(body));
        }
        for i in 0..n / 10 {
            let slot = (tick * 343 + i * 7919) % n;
            // Group 7 is permanently empty. Every fifth assignment repeats membership.
            let mut current = live[&slot];
            let group = if i % 5 == 0 {
                current.0.group
            } else {
                (tick + i) % (GROUPS - 1)
            };
            current.0.group = group;
            current.1 = (tick + i) % 3 != 0;
            live.insert(slot, current);
            ops.push(Action::Assign {
                slot,
                group,
                tagged: current.1,
            });
        }
        let group = tick % GROUPS;
        for (b, _) in live.values_mut() {
            b.x = b.x.wrapping_add((b.group + 1) as u32);
            b.y = b.y.wrapping_add(b.generation).wrapping_add(b.x >> 25);
        }
        let state = live.values().copied().collect();
        let hits = live
            .values()
            .filter(|(b, tag)| *tag && b.group == group)
            .map(|(b, _)| (b.slot, b.generation))
            .collect();
        frames.push(Frame {
            tick,
            ops,
            group,
            state,
            hits,
        });
    }
    (initial, frames)
}

/// Dynamic dispatch is once per phase. Include the slot index in every host.
trait Store {
    fn apply(&mut self, ops: &[Action]);
    fn update(&mut self);
    fn query(&mut self, group: usize) -> Vec<(usize, u32)>;
    fn export(&mut self) -> Vec<Row>;
    fn export_dense(&mut self, slots: usize) -> Vec<Option<Row>>;
}

/// Write one host row into its stable destination slot, rejecting invalid layouts.
fn write_dense_row(indexed: &mut [Option<Row>], row: Row) {
    let slot = row.0.slot;
    assert!(
        slot < indexed.len(),
        "exported slot is outside the dense range"
    );
    assert!(
        indexed[slot].replace(row).is_none(),
        "duplicate exported slot"
    );
}

/// Require a full fixed population before accepting a dense export.
fn finish_dense_export(indexed: Vec<Option<Row>>) -> Vec<Option<Row>> {
    assert!(
        indexed.iter().all(Option::is_some),
        "dense export omitted a live slot"
    );
    indexed
}

fn advance(host: &mut dyn Store, frame: &Frame, tick: usize) -> [u128; 5] {
    let start = Instant::now();
    host.apply(&frame.ops);
    let a = Instant::now();
    host.update();
    let b = Instant::now();
    let mut hits = host.query(frame.group);
    hits.sort_unstable();
    let c = Instant::now();
    let mut sorted = host.export();
    sorted.sort_unstable_by_key(|r| r.0.slot);
    let d = Instant::now();
    let dense = host.export_dense(frame.state.len());
    let e = Instant::now();
    assert!(hits == frame.hits, "membership mismatch on tick {tick}");
    assert!(
        sorted == frame.state,
        "sorted state mismatch on tick {tick}"
    );
    assert!(
        dense
            .iter()
            .copied()
            .flatten()
            .eq(frame.state.iter().copied()),
        "dense state mismatch on tick {tick}"
    );
    [
        (a - start).as_nanos(),
        (b - a).as_nanos(),
        (c - b).as_nanos(),
        (d - c).as_nanos(),
        (e - d).as_nanos(),
    ]
}

#[cfg(test)]
#[derive(Debug, PartialEq, Eq)]
enum ReplayError {
    MissingTick {
        expected: usize,
        found: Option<usize>,
    },
    InvalidGeneration {
        slot: usize,
        expected: u32,
        found: u32,
    },
}

#[cfg(test)]
fn replay_window(
    host: &mut dyn Store,
    frames: &[Frame],
    first_tick: usize,
    ticks: usize,
    mut generations: Vec<u32>,
) -> Result<(), ReplayError> {
    for offset in 0..ticks {
        let expected_tick = first_tick + offset;
        let Some(frame) = frames.get(offset) else {
            return Err(ReplayError::MissingTick {
                expected: expected_tick,
                found: None,
            });
        };
        if frame.tick != expected_tick {
            return Err(ReplayError::MissingTick {
                expected: expected_tick,
                found: Some(frame.tick),
            });
        }
        for op in &frame.ops {
            if let Action::Replace(body) = op {
                let expected = generations[body.slot] + 1;
                if body.generation != expected {
                    return Err(ReplayError::InvalidGeneration {
                        slot: body.slot,
                        expected,
                        found: body.generation,
                    });
                }
                generations[body.slot] = body.generation;
            }
        }
        host.apply(&frame.ops);
        host.update();
        let mut actual = host.export();
        actual.sort_unstable_by_key(|row| row.0.slot);
        assert_eq!(
            actual, frame.state,
            "replay state mismatch on tick {}",
            frame.tick
        );
        let mut hits = host.query(frame.group);
        hits.sort_unstable();
        assert_eq!(
            hits, frame.hits,
            "replay membership mismatch on tick {}",
            frame.tick
        );
        assert_eq!(
            host.export_dense(frame.state.len())
                .into_iter()
                .flatten()
                .collect::<Vec<_>>(),
            frame.state,
            "replay dense export mismatch on tick {}",
            frame.tick
        );
    }
    Ok(())
}

fn run(name: &str, n: usize, rate: usize) {
    let (initial, frames) = tape(n, rate);
    let start = Instant::now();
    let mut host = hosts::open(name, &initial);
    let build = start.elapsed().as_nanos();
    let mut preflight = host.export();
    preflight.sort_unstable_by_key(|r| r.0.slot);
    assert!(preflight == initial);
    let mut saturated = host.query(0);
    saturated.sort_unstable();
    assert!(saturated.iter().copied().eq((0..n).map(|slot| (slot, 0))));
    assert!(host.query(GROUPS - 1).is_empty());
    drop(preflight);
    drop(saturated);
    let mut samples = Vec::new();
    let mut checkpoint = Vec::new();
    for (t, frame) in frames.iter().enumerate() {
        samples.push(advance(&mut *host, frame, t));
        if t + 1 == CHECKPOINT {
            checkpoint = host.export();
            checkpoint.sort_unstable_by_key(|r| r.0.slot);
            assert!(checkpoint == frame.state);
        }
    }
    drop(host);
    let rss = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("VmHWM:")?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
        });
    let target = match name {
        "table" => "shipyard",
        "shipyard" => "flecs",
        "flecs" => "sparse",
        _ => "table",
    };
    let mut resumed = hosts::open(target, &checkpoint);
    for (tick, frame) in frames.iter().enumerate().skip(CHECKPOINT) {
        advance(&mut *resumed, frame, tick);
    }
    println!(
        r#"{{"host":"{name}","reopen":"{target}","accepted":{n},"replace_percent":{rate},"workers":1,"build_ns":{build},"peak_kib":{},"tick_ns":{samples:?}}}"#,
        rss.map_or("null".into(), |s| s.to_string())
    );
}

fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if let [name, n, rate] = args.as_slice()
        && matches!(name.as_str(), "table" | "sparse" | "shipyard" | "flecs")
        && let Ok(n @ (1000 | 10000)) = n.parse()
        && let Ok(rate @ (0 | 1 | 10)) = rate.parse()
    {
        run(name, n, rate);
        return std::process::ExitCode::SUCCESS;
    }
    eprintln!("usage: id-flock-churn <table|sparse|shipyard|flecs> <1000|10000> <0|1|10>");
    std::process::ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dense_export_orders_slots_and_preserves_all_fields() {
        let expected = vec![(Body::seed(0, 2), true), (Body::seed(1, 1), false)];
        let shuffled = vec![expected[1], expected[0]];
        let mut slots = vec![None; 2];
        for row in shuffled {
            write_dense_row(&mut slots, row);
        }
        assert_eq!(
            finish_dense_export(slots),
            expected.iter().copied().map(Some).collect::<Vec<_>>()
        );
    }

    #[test]
    #[should_panic(expected = "duplicate exported slot")]
    fn test_dense_export_rejects_duplicate_slots() {
        let row = (Body::seed(0, 0), true);
        let mut slots = vec![None; 2];
        write_dense_row(&mut slots, row);
        write_dense_row(&mut slots, row);
    }

    #[test]
    #[should_panic(expected = "dense export omitted a live slot")]
    fn test_dense_export_rejects_missing_slots() {
        finish_dense_export(vec![Some((Body::seed(0, 0), true)), None]);
    }

    #[test]
    fn test_slot_reuse_and_repeated_group() {
        // Oracle: exact identities even when an old member and its replacement share
        // both a slot and a group, or an origin row has no tag.
        let initial = vec![(Body::seed(0, 0), true), (Body::seed(1, 0), false)];
        for name in ["table", "sparse", "shipyard", "flecs"] {
            let mut host = hosts::open(name, &initial);
            assert_eq!(host.query(0), vec![(0, 0)]);
            let change = Action::Assign {
                slot: 0,
                group: 1,
                tagged: true,
            };
            host.apply(&[change, change]);
            assert!(host.query(0).is_empty());
            assert_eq!(host.query(1), vec![(0, 0)]);
            host.apply(&[Action::Replace(Body::seed(0, 1))]);
            assert!(host.query(1).is_empty());
            assert!(host.query(0).is_empty());
            host.apply(&[change]);
            assert_eq!(host.query(1), vec![(0, 1)]);
        }
    }

    #[test]
    fn test_oracle_and_resume() {
        for name in ["table", "sparse", "shipyard", "flecs"] {
            for rate in [0, 1, 10] {
                run(name, 100, rate);
            }
        }
    }

    #[test]
    fn test_one_tick_checkpoint_replays_100_ticks_across_stores() {
        // Oracle: each replayed tick must equal the uninterrupted sorted-map tape,
        // including slot identity, generation, tag, group, and both coordinates.
        let (initial, frames) = tape(100, 10);
        let mut uninterrupted = hosts::open("table", &initial);
        advance(&mut *uninterrupted, &frames[0], 0);
        let mut checkpoint = uninterrupted.export();
        checkpoint.sort_unstable_by_key(|row| row.0.slot);
        assert_eq!(checkpoint, frames[0].state);
        drop(uninterrupted);

        // Restore at tick 1 into a different store, then compare the next 100 ticks.
        let generations = checkpoint.iter().map(|(body, _)| body.generation).collect();
        let mut restored = hosts::open("shipyard", &checkpoint);
        assert_eq!(
            replay_window(&mut *restored, &frames[1..101], 1, 100, generations),
            Ok(())
        );
    }

    #[test]
    fn test_replay_rejects_a_missing_tick() {
        // Oracle: the replay sequence must contain every tick after its checkpoint.
        let (_initial, frames) = tape(100, 10);
        let checkpoint = frames[0].state.clone();
        let mut host = hosts::open("table", &checkpoint);
        let mut missing = frames[1..4]
            .iter()
            .map(|frame| Frame {
                tick: frame.tick,
                ops: frame.ops.clone(),
                group: frame.group,
                state: frame.state.clone(),
                hits: frame.hits.clone(),
            })
            .collect::<Vec<_>>();
        missing.remove(1);
        let generations = checkpoint.iter().map(|(body, _)| body.generation).collect();
        assert_eq!(
            replay_window(&mut *host, &missing, 1, 3, generations),
            Err(ReplayError::MissingTick {
                expected: 2,
                found: Some(3)
            })
        );
    }

    #[test]
    fn test_replay_rejects_duplicate_generation() {
        // Oracle: a slot replacement must advance its generation exactly once.
        let (initial, frames) = tape(100, 10);
        let mut host = hosts::open("table", &initial);
        let mut duplicate = Frame {
            tick: frames[0].tick,
            ops: frames[0].ops.clone(),
            group: frames[0].group,
            state: frames[0].state.clone(),
            hits: frames[0].hits.clone(),
        };
        let replace = duplicate
            .ops
            .iter()
            .find(|op| matches!(op, Action::Replace(_)))
            .unwrap()
            .to_owned();
        duplicate.ops.push(replace);
        let generations = initial.iter().map(|(body, _)| body.generation).collect();
        let found_slot = match replace {
            Action::Replace(body) => body.slot,
            Action::Assign { .. } => unreachable!(),
        };
        assert_eq!(
            replay_window(&mut *host, &[duplicate], 0, 1, generations),
            Err(ReplayError::InvalidGeneration {
                slot: found_slot,
                expected: 2,
                found: 1
            })
        );
    }
    #[test]
    fn test_slot_generation_and_empty_group() {
        let (start, frames) = tape(100, 10);
        assert!(start.iter().all(|(b, t)| b.group == 0 && *t));
        for (i, frame) in frames.iter().enumerate() {
            assert_eq!(frame.state.len(), 100);
            assert_eq!(
                frame
                    .state
                    .iter()
                    .map(|(b, _)| b.generation as usize)
                    .sum::<usize>(),
                10 * (1 + i)
            );
            if frame.group == GROUPS - 1 {
                assert!(frame.hits.is_empty());
            }
        }
    }
}
