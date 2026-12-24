//! One empty target at a time. Only the window ever receives live state.
//! Native-Rust ECS backend transfer coordinator over `model.rs` state;
//! invokes no Wasm guest ABI exports directly (see `pilot.rs` and
//! `../../roc-web-wasm/ABI.md` for `roc-web-wasm` ABI v1).
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

use super::{Backend, Engine};
use crate::model::State;

type Prepared = (Backend, Box<Engine>, State);

pub(super) struct Transfer {
    job: Option<JoinHandle<Option<Prepared>>>,
    wanted: Option<(Backend, Instant, usize)>,
    budget: usize,
    pub(super) status: String,
    pub(super) refused: usize,
    pub(super) commits: usize,
    pub(super) max_wait_ticks: usize,
}

impl Transfer {
    pub(super) fn new(budget: usize) -> Self {
        Self {
            job: None,
            wanted: None,
            budget,
            status: String::new(),
            refused: 0,
            commits: 0,
            max_wait_ticks: 0,
        }
    }

    pub(super) fn cancel(&mut self) {
        self.wanted = None;
        self.status.clear();
    }

    pub(super) fn request(&mut self, source: Backend, target: Backend, tick: usize) {
        self.cancel();
        if source != target {
            self.wanted = Some((target, Instant::now(), tick));
            self.status = format!("Preparing {target:?}");
        }
    }

    fn refuse(&mut self, why: &str) {
        self.wanted = None;
        self.status = format!("Stayed / {why}");
        self.refused += 1;
    }

    /// Poll only between complete ticks. Joining is restricted to finished jobs.
    pub(super) fn poll(
        &mut self,
        current: &mut Engine,
        owner: &mut Backend,
        tick: usize,
        birds: usize,
        workers: Option<usize>,
    ) {
        if let Some((_, start, from)) = self.wanted {
            let waited = tick.saturating_sub(from);
            self.max_wait_ticks = self.max_wait_ticks.max(waited);
            if waited > 8 || start.elapsed() > Duration::from_millis(750) {
                self.refuse("timeout");
            }
        }
        if let Some(job) = self.job.take() {
            if !job.is_finished() {
                self.job = Some(job);
                return;
            }
            match job.join() {
                Err(_) => {
                    self.refuse("worker");
                    return;
                }
                Ok(Some((target, mut candidate, mut buffer))) => {
                    if self.wanted.is_some_and(|(next, _, _)| next == target) {
                        current.host().visit(|id, p, v| buffer[id] = (p, v));
                        if candidate.host().load(&buffer).is_err() {
                            self.refuse("restore");
                            self.job = Builder::new()
                                .spawn(move || {
                                    drop((candidate, buffer));
                                    None
                                })
                                .ok();
                            return;
                        }
                        // The ready target now represents exactly the last acknowledged tick.
                        std::mem::swap(current, &mut candidate);
                        *owner = target;
                        self.wanted = None;
                        self.commits += 1;
                        self.status = format!("Switched at {tick}");
                    }
                    // Same bound for obsolete candidates and old owners. If spawning
                    // fails the closure drops its captures here, preserving ownership.
                    self.job = Builder::new()
                        .spawn(move || {
                            drop((candidate, buffer));
                            None
                        })
                        .ok();
                    return;
                }
                Ok(None) => {}
            }
        }
        let Some((target, _, _)) = self.wanted else {
            return;
        };
        // Conservative admission estimate for the extra ECS, staging and scratch,
        // not a hard allocator cap or total process RSS.
        if birds.saturating_mul(192).saturating_add(4 * 1024 * 1024) > self.budget {
            self.refuse("budget");
            return;
        }
        self.job = Builder::new()
            .spawn(move || {
                let blank = vec![Default::default(); birds];
                let engine = Engine::new(target, blank, workers);
                Some((target, Box::new(engine), vec![Default::default(); birds]))
            })
            .ok();
        if self.job.is_none() {
            self.refuse("worker");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Grid, Host, Rule, initial};

    #[test]
    fn test_all_pairs_match_uninterrupted_packed_state() {
        for source in Backend::ALL {
            for target in Backend::ALL {
                if source == target {
                    continue;
                }
                let mut grid = Grid::new(257);
                let init = initial(257, 9, grid.side());
                let mut oracle = Host::new(Backend::Packed, init.clone());
                let mut engine = Engine::new(source, init, None);
                let mut owner = source;
                let mut tx = Transfer::new(256 << 20);
                tx.request(owner, target, 0);
                tx.poll(&mut engine, &mut owner, 0, 257, None);
                for tick in 0..3 {
                    let rule = Rule {
                        cohesion: tick,
                        ..Rule::default()
                    };
                    engine.advance(&mut grid, rule).unwrap();
                    oracle.tick(&mut grid, rule);
                }
                let start = Instant::now();
                while owner != target {
                    tx.poll(&mut engine, &mut owner, 3, 257, None);
                    assert!(start.elapsed() < Duration::from_secs(3));
                    std::thread::yield_now();
                }
                assert_eq!(engine.host().snapshot(), oracle.snapshot());
                engine.advance(&mut grid, Rule::default()).unwrap();
                oracle.tick(&mut grid, Rule::default());
                assert_eq!(engine.host().snapshot(), oracle.snapshot());
                assert_eq!(tx.commits, 1);
            }
        }
    }

    #[test]
    fn test_latest_destination_and_refusal_preserve_source() {
        let mut owner = Backend::Packed;
        let init = initial(33, 7, Grid::new(33).side());
        let mut engine = Engine::new(owner, init.clone(), None);
        let mut tx = Transfer::new(0);
        tx.request(owner, Backend::Bevy, 0);
        tx.poll(&mut engine, &mut owner, 0, 33, None);
        assert_eq!(tx.refused, 1);
        assert!(tx.job.is_none());
        tx.budget = 256 << 20;
        tx.request(owner, Backend::Bevy, 0);
        tx.poll(&mut engine, &mut owner, 0, 33, None);
        tx.request(owner, Backend::Hecs, 0);
        tx.poll(&mut engine, &mut owner, 9, 33, None);
        assert_eq!(tx.refused, 2);
        let start = Instant::now();
        while tx.job.is_some() {
            tx.poll(&mut engine, &mut owner, 9, 33, None);
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::yield_now();
        }
        assert_eq!(owner, Backend::Packed);
        assert_eq!(engine.host().snapshot(), init);
        assert_eq!(tx.commits, 0);
        tx.request(owner, Backend::Bevy, 10);
        tx.poll(&mut engine, &mut owner, 10, 33, None);
        tx.request(owner, Backend::Parallel, 10);
        while tx.wanted.is_some() {
            tx.poll(&mut engine, &mut owner, 10, 33, None);
            std::thread::yield_now();
        }
        assert_eq!(tx.commits, 1);
        assert_eq!(owner, Backend::Parallel);
        assert_eq!(engine.host().snapshot(), init);
        tx.request(owner, Backend::Bevy, 11);
        tx.cancel();
        tx.poll(&mut engine, &mut owner, 11, 33, None);
        assert_eq!(owner, Backend::Parallel);
    }

    #[test]
    fn test_candidate_restore_failure_preserves_source_authority() {
        let source = Backend::Packed;
        let target = Backend::Bevy;
        let init = initial(33, 7, Grid::new(33).side());
        let mut engine = Engine::new(source, init.clone(), None);
        let mut owner = source;
        let mut tx = Transfer::new(256 << 20);
        tx.request(source, target, 0);

        let candidate_state = initial(32, 11, Grid::new(33).side());
        let candidate = Engine::new(target, candidate_state, None);
        tx.job = Some(
            Builder::new()
                .spawn(move || Some((target, Box::new(candidate), vec![Default::default(); 33])))
                .unwrap(),
        );

        let start = Instant::now();
        while tx.refused == 0 || tx.job.is_some() {
            tx.poll(&mut engine, &mut owner, 0, 33, None);
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::yield_now();
        }

        assert_eq!(engine.host().snapshot(), init);
        assert_eq!(owner, source);
        assert_eq!(tx.commits, 0);
        assert_eq!(tx.refused, 1);
        assert_eq!(tx.status, "Stayed / restore");
    }
}
