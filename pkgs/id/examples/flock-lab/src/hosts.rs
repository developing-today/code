//! Only storage and traversal differ. No host owns an authoritative graph.
//!
//! ABI boundary: native Rust ECS backend host module (`Backend`: `Bevy`, `Hecs`,
//! `Packed`, `Parallel`) comparing storage/traversal in-process; invokes no Wasm
//! guest exports from `../../roc-world/ABI.md` (`plaza_*`, v1),
//! `../../roc-web-wasm/ABI.md` (`web_*`, v1), or `../../roc-stdio/platform.roc`.
#[cfg(feature = "cpu")]
#[path = "hosts/matched.rs"]
pub mod matched;

use crate::model::{Grid, Position, Rule, State, Velocity};
use bevy_ecs::prelude::{Component, World};
use rayon::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Bevy,
    Hecs,
    Packed,
    Parallel,
}

impl Backend {
    pub const ALL: [Self; 4] = [Self::Bevy, Self::Hecs, Self::Packed, Self::Parallel];

    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "bevy" => Ok(Self::Bevy),
            "hecs" => Ok(Self::Hecs),
            "packed" => Ok(Self::Packed),
            "parallel" => Ok(Self::Parallel),
            _ => Err(format!("unknown backend: {s}")),
        }
    }
}

#[derive(Component, Clone, Copy)]
struct Id(usize);

// The variant size difference is the point of the harness: it compares a
// boxed Bevy world, a hecs world, and the packed SoA layout side by side, so
// boxing the packed variant to satisfy the lint would distort the comparison.
#[allow(clippy::large_enum_variant)]
enum Storage {
    Bevy(Box<World>),
    Hecs(hecs::World),
    Packed(Vec<Position>, Vec<Velocity>, bool),
}

pub struct Host {
    store: Storage,
    count: usize,
}

impl Host {
    pub fn new(backend: Backend, state: State) -> Self {
        let count = state.len();
        let bundles = |s: State| s.into_iter().enumerate().map(|(id, (p, v))| (Id(id), p, v));
        let store = match backend {
            Backend::Bevy => {
                let mut world = World::new();
                world.spawn_batch(bundles(state)).for_each(drop);
                Storage::Bevy(Box::new(world))
            }
            Backend::Hecs => {
                let mut world = hecs::World::new();
                world.spawn_batch(bundles(state)).for_each(drop);
                Storage::Hecs(world)
            }
            Backend::Packed | Backend::Parallel => {
                let (p, v) = state.into_iter().unzip();
                Storage::Packed(p, v, backend == Backend::Parallel)
            }
        };
        Self { store, count }
    }

    pub fn visit(&mut self, mut visit: impl FnMut(usize, Position, Velocity)) {
        match &mut self.store {
            Storage::Bevy(w) => {
                for (id, p, v) in w.query::<(&Id, &Position, &Velocity)>().iter(w) {
                    visit(id.0, *p, *v);
                }
            }
            Storage::Hecs(w) => {
                for (id, p, v) in w.query_mut::<(&Id, &Position, &Velocity)>() {
                    visit(id.0, *p, *v);
                }
            }
            Storage::Packed(p, v, _) => {
                for (id, (p, v)) in p.iter().zip(v).enumerate() {
                    visit(id, *p, *v);
                }
            }
        }
    }

    /// Fill a prepared world in stable ID order before it becomes visible.
    #[cfg(feature = "live")]
    pub(super) fn load(&mut self, state: &State) -> Result<(), (usize, usize)> {
        if state.len() != self.count {
            return Err((self.count, state.len()));
        }
        match &mut self.store {
            Storage::Bevy(w) => {
                for (id, mut p, mut v) in
                    w.query::<(&Id, &mut Position, &mut Velocity)>().iter_mut(w)
                {
                    (*p, *v) = state[id.0];
                }
            }
            Storage::Hecs(w) => {
                for (id, p, v) in w.query_mut::<(&Id, &mut Position, &mut Velocity)>() {
                    (*p, *v) = state[id.0];
                }
            }
            Storage::Packed(pos, vel, _) => {
                for ((p, v), &row) in pos.iter_mut().zip(vel).zip(state) {
                    (*p, *v) = row;
                }
            }
        }
        Ok(())
    }

    pub fn snapshot(&mut self) -> State {
        let mut state = vec![Default::default(); self.count];
        self.visit(|id, p, v| state[id] = (p, v));
        state
    }

    pub fn tick(&mut self, grid: &mut Grid, rule: Rule) {
        grid.clear();
        match &mut self.store {
            Storage::Bevy(w) => {
                for (p, v) in w.query::<(&Position, &Velocity)>().iter(w) {
                    grid.add(*p, *v);
                }
                grid.resolve();
                for (mut p, mut v) in w.query::<(&mut Position, &mut Velocity)>().iter_mut(w) {
                    grid.step(&mut p, &mut v, rule);
                }
            }
            Storage::Hecs(w) => {
                for (p, v) in w.query_mut::<(&Position, &Velocity)>() {
                    grid.add(*p, *v);
                }
                grid.resolve();
                for (p, v) in w.query_mut::<(&mut Position, &mut Velocity)>() {
                    grid.step(p, v, rule);
                }
            }
            Storage::Packed(pos, vel, parallel) => {
                for (&p, &v) in pos.iter().zip(vel.iter()) {
                    grid.add(p, v);
                }
                grid.resolve();
                if *parallel {
                    pos.par_iter_mut()
                        .zip(vel.par_iter_mut())
                        .with_min_len(1024)
                        .for_each(|(p, v)| grid.step(p, v, rule));
                } else {
                    for (p, v) in pos.iter_mut().zip(vel) {
                        grid.step(p, v, rule);
                    }
                }
            }
        }
    }
}
