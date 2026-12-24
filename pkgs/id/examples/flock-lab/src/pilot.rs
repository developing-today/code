//! One Roc WebAssembly guest per flight. Storage handoffs never touch it.
//! Drives a `../../roc-web-wasm/ABI.md` (`roc-web-wasm` ABI v1) guest via
//! `../../roc-egui/src/guest.rs` (`web_abi_version`, `web_init`, `web_view`,
//! `web_records`, `web_alloc`/`web_update`/`web_free`) with `feedback.rs`.
#[path = "feedback.rs"]
mod feedback;
use crate::hosts::Host;
use crate::model::{Rule, parse_row};
use feedback::Reduction;
use id_roc_web_guest::Guest;
use std::io::Read;

pub struct Pilot {
    module: Vec<u8>,
    guest: Guest,
    first: Rule,
    pending: Option<&'static str>,
    feedback: Option<bool>,
    reduction: Reduction,
    expected: usize,
    epoch: u64,
    pub mode: &'static str,
}

impl Pilot {
    pub fn open(path: &str) -> crate::Result<Self> {
        let mut module = Vec::new();
        const LIMIT: u64 = 16 * 1024 * 1024;
        if std::fs::File::open(path)?
            .take(LIMIT + 1)
            .read_to_end(&mut module)? as u64
            > LIMIT
        {
            return Err("flight module exceeds 16 MiB".into());
        }
        let mut guest = Guest::new(&module)?;
        let first = parse_row(&guest.view()?, 0)?;
        let records = guest.records()?;
        let feedback =
            (records.get("feedback").and_then(|v| v.as_u64()) == Some(1)).then_some(false);
        Ok(Self {
            module,
            guest,
            first,
            expected: 0,
            epoch: 0,
            feedback,
            reduction: Reduction::default(),
            pending: None,
            mode: "migrate",
        })
    }

    pub fn reset(&mut self) -> crate::Result<()> {
        let mut guest = Guest::new(&self.module)?;
        self.first = parse_row(&guest.view()?, 0)?;
        self.guest = guest;
        self.expected = 0;
        self.epoch = self.epoch.checked_add(1).ok_or("flight epoch exhausted")?;
        self.feedback = self.feedback.map(|_| false);
        self.pending = None;
        self.mode = "migrate";
        Ok(())
    }

    pub fn select(&mut self, command: &'static str) {
        self.pending = Some(command);
    }

    pub fn display(&self) -> String {
        match self.pending {
            Some(next) => format!("{} > {next}", self.mode),
            None => self.mode.to_owned(),
        }
    }

    pub fn feedback(&self) -> Option<bool> {
        self.feedback
    }

    pub fn toggle(&mut self) {
        self.feedback = self.feedback.map(|on| !on);
    }

    // Called only for a complete logical step, after any storage switch.
    // Nothing is buffered between frames. A reset creates a fresh epoch.
    pub fn live(&mut self, tick: usize, host: &mut Host, side: i32) -> crate::Result<Rule> {
        if self.feedback == Some(true) && tick != 0 && self.pending.is_none() {
            self.validate(tick)?;
            let sample = self
                .reduction
                .sample(host, side, self.epoch, (tick - 1) as u32);
            self.guest.update(&sample.command())?;
            let rule = parse_row(&self.guest.view()?, tick as u32)?;
            self.expected += 1;
            return Ok(rule);
        }
        self.step(tick)
    }

    fn validate(&self, tick: usize) -> crate::Result<()> {
        if tick != self.expected || tick > u32::MAX as usize {
            return Err("unexpected flight tick, reset before rollover".into());
        }
        Ok(())
    }

    pub fn step(&mut self, tick: usize) -> crate::Result<Rule> {
        self.validate(tick)?;
        // The guest emits row zero before consuming its first command.
        if tick == 0 {
            self.expected += 1;
            return Ok(self.first);
        }
        let command = self.pending.take();
        self.guest.update(command.unwrap_or("step"))?;
        let rule = parse_row(&self.guest.view()?, tick as u32)?;
        self.expected += 1;
        if let Some(name) = command {
            self.mode = name;
        }
        Ok(rule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_requires_one_matching_stamp() {
        assert!(parse_row("FLOCK1 0 0 8 16 -8 0", 1).is_err());
        assert!(parse_row("FLOCK1 1 0 8 16 -8 0\nFLOCK1 2 0 8 16 -8 0", 1).is_err());
        assert!(parse_row("FLOCK1 4294967295 0 8 16 -8 0", u32::MAX).is_ok());
    }

    #[test]
    #[ignore = "build the Roc WebAssembly guest first"]
    fn real_guest_persists_and_resets() -> crate::Result<()> {
        let mut pilot = Pilot::open("../flock-roc/web/flock.wasm")?;
        let rows = crate::model::parse_plan(include_str!("../../flock-roc/migration.flock"))?;
        for (tick, row) in rows.iter().enumerate() {
            assert_eq!(&pilot.step(tick)?, row);
        }
        pilot.reset()?;
        pilot.select("scatter");
        assert_eq!(pilot.step(0)?, rows[0]);
        assert_eq!(pilot.step(1)?, parse_row("FLOCK1 1 0 0 16 -8 0", 1)?);
        assert_eq!(pilot.step(2)?, parse_row("FLOCK1 2 0 0 16 -8 0", 2)?);
        pilot.select("glide");
        assert_eq!(pilot.step(3)?, parse_row("FLOCK1 3 0 0 0 0 0", 3)?);
        pilot.select("regroup");
        assert_eq!(pilot.step(4)?, parse_row("FLOCK1 4 16 12 4 0 0", 4)?);
        pilot.select("migrate");
        assert_eq!(pilot.step(5)?, rows[5]);
        Ok(())
    }

    #[test]
    #[ignore = "build the Roc WebAssembly guest first"]
    fn live_feedback_handles_tick_zero_commands_handoffs_and_reset() -> crate::Result<()> {
        use crate::hosts::Backend;
        use crate::model::{Grid, Position, Velocity};
        let grid = Grid::new(6);
        let state = [
            [1, 0, 12, -4],
            [1023, 1, -10, 4],
            [32, 32, 2, 0],
            [255, 255, 0, -8],
            [256, 255, -2, 3],
            [1023, 1023, 6, -7],
        ]
        .map(|[x, y, vx, vy]| (Position(x, y), Velocity(vx, vy)))
        .to_vec();
        let mut host = Host::new(Backend::Bevy, state);
        let mut pilot = Pilot::open("../flock-roc/web/flock.wasm")?;
        assert_eq!(pilot.feedback(), Some(false));
        pilot.toggle();
        assert_eq!(
            pilot.live(0, &mut host, grid.side())?,
            parse_row("FLOCK1 0 0 8 16 -8 0", 0)?
        );
        assert!(pilot.live(0, &mut host, grid.side()).is_err());
        assert!(pilot.live(2, &mut host, grid.side()).is_err());
        for tick in 1..=31 {
            pilot.live(tick, &mut host, grid.side())?;
        }
        let mut successor = Host::new(Backend::Hecs, host.snapshot());
        assert_eq!(
            pilot.live(32, &mut successor, grid.side())?,
            parse_row("FLOCK1 32 8 16 10 -5 5", 32)?
        );
        pilot.select("glide");
        assert_eq!(
            pilot.live(33, &mut successor, grid.side())?,
            parse_row("FLOCK1 33 0 0 0 0 0", 33)?
        );
        assert_eq!(
            pilot.live(34, &mut successor, grid.side())?,
            parse_row("FLOCK1 34 0 0 2 -1 1", 34)?
        );
        pilot.toggle();
        assert_eq!(
            pilot.live(35, &mut successor, grid.side())?,
            parse_row("FLOCK1 35 0 0 0 0 0", 35)?
        );
        pilot.toggle();
        pilot.reset()?;
        assert_eq!(pilot.feedback(), Some(false));
        assert_eq!(
            pilot.live(0, &mut host, grid.side())?,
            parse_row("FLOCK1 0 0 8 16 -8 0", 0)?
        );
        Ok(())
    }

    #[test]
    #[ignore = "build the legacy Roc guest first"]
    fn legacy_guest_stays_manual() -> crate::Result<()> {
        let Ok(path) = std::env::var("ID_FLOCK_LEGACY") else {
            return Ok(());
        };
        let mut pilot = Pilot::open(&path)?;
        assert_eq!(pilot.feedback(), None);
        pilot.toggle();
        assert_eq!(pilot.feedback(), None);
        pilot.select("glide");
        pilot.step(0)?;
        assert_eq!(pilot.step(1)?, parse_row("FLOCK1 1 0 0 0 0 0", 1)?);
        Ok(())
    }
}
