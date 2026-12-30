//! Optional matched-budget experiment. Caches stay with the store that created them.
//! ABI boundary: native Rust Bevy ECS benchmark host; invokes no Wasm guest
//! exports directly (../pilot.rs drives ../../../roc-web-wasm/ABI.md `web_*` v1,
//! distinct from ../../../roc-world/ABI.md `plaza_*` v1).
use super::*;
use crate::model::{initial, parse_plan};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use bevy_ecs::query::QueryState;
use bevy_tasks::{ComputeTaskPool, TaskPoolBuilder};
use std::io::{BufWriter, Write};
use std::time::Instant;

/// QueryState is specific to one world and never crosses a migration.
struct Cached {
    read: QueryState<(&'static Position, &'static Velocity)>,
    write: QueryState<(&'static mut Position, &'static mut Velocity)>,
}

pub(crate) struct Trial {
    pub(crate) host: Host,
    cache: Option<Box<Cached>>,
    parallel: bool,
}

impl Trial {
    pub(crate) fn prepare(mut host: Host, parallel: bool) -> Self {
        let cache = match &mut host.store {
            Storage::Bevy(w) => Some(Box::new(Cached {
                read: w.query(),
                write: w.query(),
            })),
            _ => None,
        };
        Self {
            host,
            cache,
            parallel,
        }
    }

    /// Accumulation, field resolution, movement and the whole tick in nanoseconds.
    pub(crate) fn tick(&mut self, grid: &mut Grid, rule: Rule) -> Result<[u64; 4]> {
        let start = Instant::now();
        grid.clear();
        match (&mut self.host.store, &mut self.cache) {
            (Storage::Bevy(w), Some(q)) => {
                for (p, v) in q.read.iter(w) {
                    grid.add(*p, *v);
                }
            }
            (Storage::Hecs(w), _) => {
                for (p, v) in w.query_mut::<(&Position, &Velocity)>() {
                    grid.add(*p, *v);
                }
            }
            (Storage::Packed(p, v, _), _) => {
                for (&p, &v) in p.iter().zip(v.iter()) {
                    grid.add(p, v);
                }
            }
            _ => return Err("missing read query for Bevy world".into()),
        }
        let summed = Instant::now();
        if self.parallel {
            grid.resolve_parallel();
        } else {
            grid.resolve();
        }
        let resolved = Instant::now();
        match (&mut self.host.store, &mut self.cache) {
            (Storage::Bevy(w), Some(q)) => {
                if self.parallel {
                    q.write
                        .par_iter_mut(w)
                        .for_each(|(mut p, mut v)| grid.step(&mut p, &mut v, rule));
                } else {
                    for (mut p, mut v) in q.write.iter_mut(w) {
                        grid.step(&mut p, &mut v, rule);
                    }
                }
            }
            (Storage::Hecs(w), _) => {
                if self.parallel {
                    let mut query = w.query::<(&mut Position, &mut Velocity)>();
                    query.iter_batched(1024).par_bridge().for_each(|batch| {
                        for (p, v) in batch {
                            grid.step(p, v, rule);
                        }
                    });
                } else {
                    for (p, v) in w.query_mut::<(&mut Position, &mut Velocity)>() {
                        grid.step(p, v, rule);
                    }
                }
            }
            (Storage::Packed(p, v, _), _) => {
                if self.parallel {
                    p.par_iter_mut()
                        .zip(v.par_iter_mut())
                        .with_min_len(1024)
                        .for_each(|(p, v)| grid.step(p, v, rule));
                } else {
                    for (p, v) in p.iter_mut().zip(v) {
                        grid.step(p, v, rule);
                    }
                }
            }
            _ => return Err("missing write query for Bevy world".into()),
        }
        let end = Instant::now();
        Ok([
            (summed - start).as_nanos() as u64,
            (resolved - summed).as_nanos() as u64,
            (end - resolved).as_nanos() as u64,
            (end - start).as_nanos() as u64,
        ])
    }
}

pub(crate) fn warm(threads: usize, backend: Backend) -> Result<()> {
    if threads > 1 {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global()?;
        rayon::broadcast(|_| ());
        if backend == Backend::Bevy {
            ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(threads).build());
        }
    }
    let mut grid = Grid::new(16384);
    let host = Host::new(backend, initial(16384, 7, grid.side()));
    let mut trial = Trial::prepare(host, threads > 1);
    trial.tick(&mut grid, Rule::default())?;
    Ok(())
}

fn high_water_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        line.strip_prefix("VmHWM:")?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

/// One fresh process per sample. Compare the canonical bytes outside the timer.
pub fn sample(args: Vec<String>) -> Result<()> {
    let [name, workers, scene, birds, ticks, output] = args.as_slice() else {
        return Err(
            "expected --sample oracle|bevy|hecs|packed 1|2|4 uniform|cluster BIRDS TICKS NEW_FILE"
                .into(),
        );
    };
    let n: usize = birds.parse()?;
    let count: usize = ticks.parse()?;
    let threads: usize = workers.parse()?;
    let oracle = name == "oracle";
    let backend = if oracle {
        Backend::Packed
    } else {
        Backend::parse(name)?
    };
    if !matches!(threads, 1 | 2 | 4)
        || !(1..=1_000_000).contains(&n)
        || !(1..=256).contains(&count)
        || !matches!(scene.as_str(), "uniform" | "cluster")
        || backend == Backend::Parallel
        || (oracle && threads != 1)
    {
        return Err("invalid matched trial parameters".into());
    }
    let mut out = BufWriter::new(std::fs::File::create_new(output)?);
    let rules = parse_plan(include_str!("../../../flock-roc/migration.flock"))?;
    let rules = &rules[..count];
    warm(threads, backend)?;
    let mut grid = Grid::new(n);
    let mut state = initial(n, 7, grid.side());
    if scene == "cluster" {
        // Initially every bird occupies just one cell. Velocities stay seeded.
        for (p, _) in &mut state {
            p.0 %= crate::model::CELL;
            p.1 %= crate::model::CELL;
        }
    }
    let mut from = Host::new(Backend::Packed, state);
    let mut times = Vec::with_capacity(count);
    let start = Instant::now();
    let host = Host::new(backend, from.snapshot());
    drop(from);
    let constructed = Instant::now();
    let mut trial = Trial::prepare(host, threads > 1);
    let prepared = Instant::now();
    for &rule in rules {
        if oracle {
            trial.host.tick(&mut grid, rule);
        } else {
            times.push(trial.tick(&mut grid, rule)?);
        }
    }
    let peak = high_water_kib().unwrap_or(0);
    for (p, v) in trial.host.snapshot() {
        for x in [p.0, p.1, v.0, v.1] {
            out.write_all(&x.to_le_bytes())?;
        }
    }
    out.flush()?;
    println!(
        "{{\"switch_ns\":{},\"cache_ns\":{},\"peak_kib\":{},\"ticks_ns\":{:?}}}",
        (constructed - start).as_nanos(),
        (prepared - constructed).as_nanos(),
        peak,
        times
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rebuild_query_state_for_every_store_transition() -> Result<()> {
        ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(2).build());
        let plan = parse_plan(include_str!("../../../flock-roc/migration.flock"))?;
        let mut grid = Grid::new(5099);
        let input = initial(5099, 7, grid.side());
        let mut reference = Host::new(Backend::Packed, input.clone());
        let mut expected = Vec::new();
        for &step in &plan[..6] {
            reference.tick(&mut grid, step);
            expected.push(reference.snapshot());
        }
        for a in Backend::ALL {
            for b in Backend::ALL {
                let mut active = Trial::prepare(Host::new(a, input.clone()), a != Backend::Packed);
                for (i, state) in expected.iter().enumerate() {
                    if i == 3 {
                        active = Trial::prepare(
                            Host::new(b, active.host.snapshot()),
                            b != Backend::Packed,
                        );
                    }
                    active.tick(&mut grid, plan[i])?;
                    assert!(
                        active.host.snapshot() == *state,
                        "{a:?} -> {b:?} at tick {i}"
                    );
                }
            }
        }
        Ok(())
    }
}
