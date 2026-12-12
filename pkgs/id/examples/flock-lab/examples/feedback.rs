//! Closed-loop comparison on the lab's real ECS stores, without a display.
//! cargo run --locked --release --features roc --example feedback
#[allow(dead_code)]
#[path = "../src/hosts.rs"]
mod hosts;
#[allow(dead_code)]
#[path = "../src/model.rs"]
mod model;

#[cfg(not(feature = "roc"))]
fn main() {
    eprintln!("run this example with --features roc after building flock.wasm");
    std::process::exit(2);
}

#[cfg(feature = "roc")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    experiment::run()
}

#[cfg(feature = "roc")]
mod experiment {
    use crate::hosts::{Backend, Host};
    use crate::model::{CELL, Grid, Position, Rule, Velocity, initial, parse_row};
    use id_roc_web_guest::Guest;
    use std::time::{Duration, Instant};

    type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
    type Bird = (usize, Position, Velocity);

    // Rows in acquisition order: stable ID, x, y, vx, vy. The ID need not be dense.
    const FIXTURE: [[i32; 5]; 6] = [
        [7, 1, 0, 12, -4],
        [2, 1023, 1, -10, 4],
        [9, 32, 32, 2, 0],
        [4, 255, 255, 0, -8],
        [8, 256, 255, -2, 3],
        [1, 1023, 1023, 6, -7],
    ];

    // The dense ID assigned by Host indexes the external stable IDs.
    struct Flock {
        ids: Vec<usize>,
        host: Host,
        grid: Grid,
        cells: Vec<u64>,
    }

    impl Flock {
        fn load(backend: Backend, side: i32, birds: &[Bird]) -> Result<Self> {
            if birds.len() > 1_000_000 {
                return Err("population exceeds model bound".into());
            }
            let grid = Grid::new(birds.len());
            if side != grid.side() {
                return Err("invalid or inconsistent side".into());
            }
            let mut seen = std::collections::HashSet::with_capacity(birds.len());
            for &(id, Position(x, y), Velocity(vx, vy)) in birds {
                if !seen.insert(id)
                    || !(0..side).contains(&x)
                    || !(0..side).contains(&y)
                    || !(-40..=40).contains(&vx)
                    || !(-40..=40).contains(&vy)
                {
                    return Err("duplicate ID or invalid state".into());
                }
            }
            let (ids, state) = birds.iter().map(|&(id, p, v)| (id, (p, v))).unzip();
            Ok(Self {
                ids,
                host: Host::new(backend, state),
                grid,
                cells: vec![0; (side / CELL).pow(2) as usize],
            })
        }

        fn ordered(&mut self) -> Vec<Bird> {
            let mut birds = Vec::with_capacity(self.ids.len());
            self.host.visit(|i, p, v| birds.push((self.ids[i], p, v)));
            birds.sort_unstable_by_key(|b| b.0);
            birds
        }

        fn reduce(&mut self, epoch: u64, tick: u32) -> Sample {
            self.cells.fill(0);
            let width = self.grid.side() / CELL;
            let mut s = Sample {
                epoch,
                tick,
                n: self.ids.len() as u64,
                ..Default::default()
            };
            // Inserting the next bird into a cell adds exactly its previous
            // occupancy to the unordered pair count. All sums are checked.
            self.host.visit(|_, p, v| {
                let count = &mut self.cells[(p.1 / CELL * width + p.0 / CELL) as usize];
                s.pairs = s.pairs.checked_add(*count).unwrap();
                s.occupied = s.occupied.checked_add(u64::from(*count == 0)).unwrap();
                *count = count.checked_add(1).unwrap();
                s.peak = s.peak.max(*count);
                s.vx = s.vx.checked_add(i64::from(v.0)).unwrap();
                s.vy = s.vy.checked_add(i64::from(v.1)).unwrap();
            });
            s
        }
    }

    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
    struct Sample {
        epoch: u64,
        tick: u32,
        n: u64,
        occupied: u64,
        peak: u64,
        pairs: u64,
        vx: i64,
        vy: i64,
    }

    impl Sample {
        fn command(self) -> String {
            format!(
                "observe:{}:{}:{}:{}:{}:{}:{}",
                self.tick, self.n, self.occupied, self.peak, self.pairs, self.vx, self.vy
            )
        }
    }

    struct Controller {
        epoch: u64,
        tick: u32,
        guest: Guest,
    }

    impl Controller {
        fn apply(&mut self, sample: Sample) -> Result<Rule> {
            if (sample.epoch, sample.tick) != (self.epoch, self.tick) {
                return Err("wrong epoch, stale, repeated or future observation".into());
            }
            let next = self.tick.checked_add(1).ok_or("new epoch required")?;
            self.guest.update(&sample.command())?;
            let rule = parse_row(&self.guest.view()?, next)?;
            self.tick = next;
            Ok(rule)
        }
    }

    // Move ownership of the running guest plus the one pending observation.
    // This is a live handoff within one process, not a persistent save file.
    struct Checkpoint {
        birds: Vec<Bird>,
        side: i32,
        controller: Controller,
        pending: Sample,
    }

    #[derive(Debug, PartialEq, Eq)]
    struct Evidence {
        at_transfer: Vec<Bird>,
        final_state: Vec<Bird>,
        decisions: Vec<(Sample, Rule)>,
    }

    fn flight(wasm: &[u8], birds: &[Bird], from: Backend, to: Option<Backend>) -> Result<Evidence> {
        let side = Grid::new(birds.len()).side();
        let mut flock = Flock::load(from, side, birds)?;
        let mut controller = Controller {
            epoch: 7,
            tick: 31,
            guest: Guest::new(wasm)?,
        };
        for _ in 0..31 {
            controller.guest.update("step")?;
        }
        parse_row(&controller.guest.view()?, 31)?;
        let fixture = birds.len() == FIXTURE.len();
        let mut reduction = Duration::ZERO;
        let mut policy = Duration::ZERO;
        let mut movement = Duration::ZERO;
        let mut transfer = Duration::ZERO;
        let mut at_transfer = Vec::new();
        let mut decisions = Vec::with_capacity(225);
        for tick in 31..256 {
            let start = Instant::now();
            let mut sample = flock.reduce(controller.epoch, tick);
            reduction += start.elapsed();

            if tick == 127 {
                let start = Instant::now();
                at_transfer = flock.ordered();
                if let Some(target) = to {
                    let saved = Checkpoint {
                        birds: at_transfer,
                        side,
                        controller,
                        pending: sample,
                    };
                    flock = Flock::load(target, saved.side, &saved.birds)?;
                    controller = saved.controller;
                    sample = saved.pending;
                    at_transfer = saved.birds;
                    transfer = start.elapsed();
                    assert_eq!(flock.ordered(), at_transfer);
                }
            }

            if fixture && tick == 31 {
                assert_eq!(sample.command(), "observe:31:6:4:3:3:8:-12");
                for invalid in [
                    Sample { tick: 30, ..sample },
                    Sample { tick: 32, ..sample },
                    Sample { epoch: 6, ..sample },
                ] {
                    assert!(controller.apply(invalid).is_err());
                }
            }
            let start = Instant::now();
            let rule = controller.apply(sample)?;
            policy += start.elapsed();
            if fixture && tick == 31 {
                assert_eq!(rule, parse_row("FLOCK1 32 8 16 10 -5 5", 32)?);
            }
            if tick == 127 {
                assert!(controller.apply(sample).is_err());
            }
            decisions.push((sample, rule));

            let start = Instant::now();
            flock.host.tick(&mut flock.grid, rule);
            movement += start.elapsed();
        }
        if !fixture {
            println!(
                "birds={} from={from:?} to={to:?} ticks={} reduction_us={} policy_us={} movement_us={} transfer_us={}",
                birds.len(),
                decisions.len(),
                reduction.as_micros(),
                policy.as_micros(),
                movement.as_micros(),
                transfer.as_micros()
            );
        }
        Ok(Evidence {
            at_transfer,
            final_state: flock.ordered(),
            decisions,
        })
    }

    pub(super) fn run() -> Result<()> {
        let wasm = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../flock-roc/web/flock.wasm"
        ))?;
        let rows =
            FIXTURE.map(|[id, x, y, vx, vy]| (id as usize, Position(x, y), Velocity(vx, vy)));
        let mut duplicate = rows;
        duplicate[1].0 = duplicate[0].0;
        assert!(Flock::load(Backend::Packed, 1024, &duplicate).is_err());
        for side in [-1, 0, 1023, 1280] {
            assert!(Flock::load(Backend::Packed, side, &rows).is_err());
        }
        let mut reversed = rows;
        reversed.reverse();
        let shuffled = [2, 0, 5, 4, 1, 3].map(|i| rows[i]);
        let reference = flight(&wasm, &rows, Backend::Packed, None)?;
        for (i, source) in Backend::ALL.into_iter().enumerate() {
            let target = Backend::ALL[(i + 1) % Backend::ALL.len()];
            for order in [rows, reversed, shuffled] {
                assert_eq!(flight(&wasm, &order, source, Some(target))?, reference);
            }
        }
        println!(
            "PASS: adaptive policy, permutations, duplicate rejection, epoch and exact handoffs"
        );

        for count in [10_000, 100_000] {
            let positions: Vec<_> = initial(count, 7, Grid::new(count).side())
                .into_iter()
                .enumerate()
                .map(|(id, (p, v))| (id, p, v))
                .collect();
            let reference = flight(&wasm, &positions, Backend::Packed, None)?;
            for (i, source) in Backend::ALL.into_iter().enumerate() {
                let target = Backend::ALL[(i + 1) % Backend::ALL.len()];
                let actual = flight(&wasm, &positions, source, Some(target))?;
                assert!(
                    actual == reference,
                    "handoff mismatch {source:?} to {target:?}"
                );
            }
        }
        println!(
            "PASS: all observations, controls and complete ordered states at ticks 127 and 256"
        );
        Ok(())
    }
}
