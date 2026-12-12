//! One Roc WebAssembly guest per flight. Storage handoffs never touch it.
use crate::model::{Rule, parse_row};
use id_roc_web_guest::Guest;
use std::io::Read;

pub struct Pilot {
    module: Vec<u8>,
    guest: Guest,
    first: Rule,
    pending: Option<&'static str>,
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
        Ok(Self {
            module,
            guest,
            first,
            pending: None,
            mode: "migrate",
        })
    }

    pub fn reset(&mut self) -> crate::Result<()> {
        let mut guest = Guest::new(&self.module)?;
        self.first = parse_row(&guest.view()?, 0)?;
        self.guest = guest;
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

    pub fn step(&mut self, tick: usize) -> crate::Result<Rule> {
        // The guest emits row zero before consuming its first command.
        if tick == 0 {
            return Ok(self.first);
        }
        let command = self.pending.take();
        self.guest.update(command.unwrap_or("step"))?;
        let rule = parse_row(&self.guest.view()?, tick as u32)?;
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
}
