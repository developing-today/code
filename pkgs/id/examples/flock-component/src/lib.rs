//! Typed contract for the optional flock component experiment.
//!
//! This crate stays outside the ID workspace and standard CLI dependency graph.

wasmtime::component::bindgen!({
    path: "wit",
    world: "flight",
});

/// Maximum number of logical ticks accepted by one component invocation.
pub const MAX_TICKS_PER_CALL: usize = 256;

/// Validate the bounded, contiguous observation batch before crossing the
/// component boundary.
pub fn validate_batch(first_tick: u32, inputs: &[TickInput]) -> Result<(), &'static str> {
    if inputs.is_empty() || inputs.len() > MAX_TICKS_PER_CALL {
        return Err("tick batch must contain 1..=256 ticks");
    }
    let last_tick = first_tick
        .checked_add(u32::try_from(inputs.len() - 1).map_err(|_| "tick range overflows")?)
        .ok_or("tick range overflows")?;
    for (offset, input) in inputs.iter().enumerate() {
        let expected = first_tick
            .checked_add(u32::try_from(offset).map_err(|_| "tick range overflows")?)
            .ok_or("tick range overflows")?;
        if input.tick != expected {
            return Err("tick inputs must be contiguous and start at first_tick");
        }
    }
    debug_assert_eq!(inputs.last().map(|input| input.tick), Some(last_tick));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{MAX_TICKS_PER_CALL, TickInput, validate_batch};

    fn input(tick: u32) -> TickInput {
        TickInput {
            tick,
            population: 6,
            same_cell_pairs: 3,
            momentum_x: 8,
            momentum_y: -12,
        }
    }

    #[test]
    fn bounded_tick_range_accepts_one_and_maximum_contiguous_batches() {
        assert_eq!(validate_batch(31, &[input(31)]), Ok(()));
        let maximum: Vec<_> = (31..31 + MAX_TICKS_PER_CALL as u32).map(input).collect();
        assert_eq!(validate_batch(31, &maximum), Ok(()));
    }

    #[test]
    fn bounded_tick_range_rejects_empty_oversized_and_overflowing_batches() {
        assert_eq!(
            validate_batch(31, &[]),
            Err("tick batch must contain 1..=256 ticks")
        );
        let oversized: Vec<_> = (31..31 + MAX_TICKS_PER_CALL as u32 + 1)
            .map(input)
            .collect();
        assert_eq!(
            validate_batch(31, &oversized),
            Err("tick batch must contain 1..=256 ticks")
        );
        assert_eq!(
            validate_batch(u32::MAX, &[input(u32::MAX), input(0)]),
            Err("tick range overflows")
        );
        assert_eq!(
            validate_batch(31, &[input(31), input(33)]),
            Err("tick inputs must be contiguous and start at first_tick")
        );
    }
}
