//! One reproducible mutation trace with a sorted-map oracle, plus a cross-store replay.
use std::collections::BTreeMap;
use std::time::Instant;

use bevy_ecs::prelude::Component;

mod hosts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QueryLifetime {
    PerCall,
    Held,
}

impl QueryLifetime {
    fn name(self) -> &'static str {
        match self {
            Self::PerCall => "per_call",
            Self::Held => "held",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QueryCache {
    None,
    Auto,
    All,
}

impl QueryCache {
    fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Auto => "auto",
            Self::All => "all",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct QueryPlan {
    lifetime: QueryLifetime,
    cache: QueryCache,
}

impl Default for QueryPlan {
    fn default() -> Self {
        Self {
            lifetime: QueryLifetime::PerCall,
            cache: QueryCache::None,
        }
    }
}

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
    ops: Vec<Action>,
    group: usize,
    state: Vec<Row>,
    hits: Vec<(usize, u32)>,
}

const GROUPS: usize = 8;
const TICKS: usize = 120;
const CHECKPOINT: usize = 20;

fn tape(n: usize, rate: usize, group_count: usize) -> (Vec<Row>, Vec<Frame>) {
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
                (tick + i) % (group_count - 1)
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
        let group = tick % group_count;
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
    fn prepare_queries(&mut self) -> u128 {
        0
    }
    fn query_lifecycle_ns(&self) -> (u128, u128) {
        (0, 0)
    }
    fn reset_query_lifecycle(&mut self) {}
    fn finish_queries(&mut self) -> u128 {
        0
    }
}

fn advance(host: &mut dyn Store, frame: &Frame, tick: usize) -> [u128; 4] {
    let start = Instant::now();
    host.apply(&frame.ops);
    let a = Instant::now();
    host.update();
    let b = Instant::now();
    let mut hits = host.query(frame.group);
    hits.sort_unstable();
    let c = Instant::now();
    let mut state = host.export();
    state.sort_unstable_by_key(|r| r.0.slot);
    let d = Instant::now();
    assert!(hits == frame.hits, "membership mismatch on tick {tick}");
    assert!(state == frame.state, "state mismatch on tick {tick}");
    [
        (a - start).as_nanos(),
        (b - a).as_nanos(),
        (c - b).as_nanos(),
        (d - c).as_nanos(),
    ]
}

fn run(name: &str, n: usize, rate: usize, group_count: usize, query_plan: QueryPlan) {
    let (initial, frames) = tape(n, rate, group_count);
    let start = Instant::now();
    let mut host = hosts::open(name, &initial, group_count, query_plan);
    let build = start.elapsed().as_nanos();
    let mut query_setup_ns = host.prepare_queries();
    let mut preflight = host.export();
    preflight.sort_unstable_by_key(|r| r.0.slot);
    assert!(preflight == initial);
    let mut query_warmup_ns = 0;
    for group in 0..group_count {
        let start = Instant::now();
        let mut hits = host.query(group);
        query_warmup_ns += start.elapsed().as_nanos();
        hits.sort_unstable();
        if group == 0 {
            assert!(hits.iter().copied().eq((0..n).map(|slot| (slot, 0))));
        } else {
            assert!(hits.is_empty(), "initial group {group} should be empty");
        }
    }
    let query_warmup_ns = if query_plan.lifetime == QueryLifetime::Held {
        query_warmup_ns
    } else {
        0
    };
    drop(preflight);
    // Keep startup validation out of the measured query lifetime totals.
    host.reset_query_lifecycle();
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
    let (per_call_create_ns, per_call_destroy_ns) = host.query_lifecycle_ns();
    let held_destroy_ns = host.finish_queries();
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
    let mut resumed = hosts::open(target, &checkpoint, group_count, query_plan);
    resumed.prepare_queries();
    for (tick, frame) in frames.iter().enumerate().skip(CHECKPOINT) {
        advance(&mut *resumed, frame, tick);
    }
    resumed.finish_queries();
    println!(
        r#"{{"host":"{name}","reopen":"{target}","accepted":{n},"replace_percent":{rate},"groups":{group_count},"workers":1,"query_lifetime":"{}","query_cache":"{}","build_ns":{build},"query_setup_ns":{query_setup_ns},"query_warmup_ns":{query_warmup_ns},"query_create_ns":{per_call_create_ns},"query_destroy_ns":{},"peak_kib":{},"tick_ns":{samples:?}}}"#,
        query_plan.lifetime.name(),
        query_plan.cache.name(),
        per_call_destroy_ns + held_destroy_ns,
        rss.map_or("null".into(), |s| s.to_string())
    );
}

fn main() -> std::process::ExitCode {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let parsed = match args.as_slice() {
        [name, n, rate] => Some((
            name.as_str(),
            n.as_str(),
            rate.as_str(),
            "8",
            QueryPlan::default(),
        )),
        [name, n, rate, groups] => Some((
            name.as_str(),
            n.as_str(),
            rate.as_str(),
            groups.as_str(),
            QueryPlan::default(),
        )),
        [name, n, rate, groups, lifetime, cache] if name == "flecs" => {
            let lifetime = match lifetime.as_str() {
                "per-call" => QueryLifetime::PerCall,
                "held" => QueryLifetime::Held,
                _ => {
                    eprintln!("query lifetime must be per-call or held");
                    return std::process::ExitCode::from(2);
                }
            };
            let cache = match cache.as_str() {
                "none" => QueryCache::None,
                "auto" => QueryCache::Auto,
                "all" => QueryCache::All,
                _ => {
                    eprintln!("query cache must be none, auto, or all");
                    return std::process::ExitCode::from(2);
                }
            };
            Some((
                name.as_str(),
                n.as_str(),
                rate.as_str(),
                groups.as_str(),
                QueryPlan { lifetime, cache },
            ))
        }
        _ => None,
    };
    if let Some((name, n, rate, groups, query_plan)) = parsed
        && matches!(name, "table" | "sparse" | "shipyard" | "flecs")
        && let Ok(n @ (1000 | 10000)) = n.parse::<usize>()
        && let Ok(rate @ (0 | 1 | 10)) = rate.parse::<usize>()
        && let Ok(groups @ (2 | 8 | 32)) = groups.parse::<usize>()
        && (name == "flecs" || query_plan == QueryPlan::default())
    {
        run(name, n, rate, groups, query_plan);
        return std::process::ExitCode::SUCCESS;
    }
    eprintln!(
        "usage: id-flock-churn <table|sparse|shipyard|flecs> <1000|10000> <0|1|10> [2|8|32]\n       id-flock-churn flecs <1000|10000> <0|1|10> <2|8|32> <per-call|held> <none|auto|all>"
    );
    std::process::ExitCode::from(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_slot_reuse_and_repeated_group() {
        // Oracle: exact identities even when an old member and its replacement share
        // both a slot and a group, or an origin row has no tag.
        let initial = vec![(Body::seed(0, 0), true), (Body::seed(1, 0), false)];
        for name in ["table", "sparse", "shipyard", "flecs"] {
            let mut host = hosts::open(name, &initial, GROUPS, QueryPlan::default());
            host.prepare_queries();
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
                run(name, 100, rate, GROUPS, QueryPlan::default());
            }
        }
    }
    #[test]
    fn test_slot_generation_and_empty_group() {
        let (start, frames) = tape(100, 10, GROUPS);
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

    #[test]
    fn flecs_query_lifetimes_and_cache_modes_match_sorted_map_oracle() {
        // Oracle: the sorted-map tape's tagged (slot, generation) identities must
        // match for all supported Flecs cache kinds and query lifetimes.
        for lifetime in [QueryLifetime::PerCall, QueryLifetime::Held] {
            for cache in [QueryCache::None, QueryCache::Auto, QueryCache::All] {
                for rate in [0, 1, 10] {
                    for groups in [2, 8, 32] {
                        run("flecs", 100, rate, groups, QueryPlan { lifetime, cache });
                    }
                }
            }
        }
    }
}
