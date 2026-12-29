//! The live controller and the handoff harness reduce the entire host.
//! Stable-ID validation belongs to the loader. Host keeps that set immutable.
//! Pure host-side reducer: exports no Wasm ABI symbols directly.
//! `Sample::command` formats the UTF-8 `observe:...` command passed by
//! `pilot.rs` into `../../roc-egui/src/guest.rs` (`Guest::update`), which
//! crosses `web_alloc`/`web_update`/`web_free` under `../../roc-web-wasm/ABI.md`.
use crate::hosts::Host;
use crate::model::CELL;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub epoch: u64,
    pub tick: u32,
    pub n: u64,
    pub occupied: u64,
    pub peak: u64,
    pub pairs: u64,
    pub vx: i64,
    pub vy: i64,
}

impl Sample {
    pub fn command(self) -> String {
        format!(
            "observe:{}:{}:{}:{}:{}:{}:{}",
            self.tick, self.n, self.occupied, self.peak, self.pairs, self.vx, self.vy
        )
    }
}

#[derive(Default)]
pub struct Reduction {
    cells: Vec<u64>,
}

impl Reduction {
    pub fn sample(&mut self, host: &mut Host, side: i32, epoch: u64, tick: u32) -> Sample {
        let width = side / CELL;
        self.cells.resize(width.pow(2) as usize, 0);
        self.cells.fill(0);
        let mut s = Sample {
            epoch,
            tick,
            ..Default::default()
        };
        // Each new bird adds the previous occupancy to the count of
        // unordered pairs. All sums are checked and bounded by the model.
        host.visit(|_, p, v| {
            let count = &mut self.cells[(p.1 / CELL * width + p.0 / CELL) as usize];
            s.n = s.n.checked_add(1).unwrap();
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
