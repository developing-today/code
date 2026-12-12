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

/// Check that a successful component response preserves the requested ticks.
///
/// Call this after `validate_batch` and before using the steering records.
/// This checks only correspondence to the validated request, not steering
/// semantics or allocation bounds at the component boundary.
pub fn validate_tick_outputs(
    inputs: &[TickInput],
    outputs: &[TickOutput],
) -> Result<(), &'static str> {
    if outputs.len() != inputs.len() {
        return Err("component must return one steering record per requested tick");
    }
    if inputs
        .iter()
        .zip(outputs)
        .any(|(input, output)| input.tick != output.tick)
    {
        return Err("component steering records must match the requested tick order");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{MAX_TICKS_PER_CALL, TickInput, TickOutput, validate_batch, validate_tick_outputs};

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

    fn steering(tick: u32) -> TickOutput {
        TickOutput {
            tick,
            cohesion: 1,
            alignment: 2,
            separation: 3,
            wind_x: -4,
            wind_y: 5,
        }
    }

    #[test]
    fn component_outputs_correspond_to_the_requested_ticks() {
        for width in [1, 64, MAX_TICKS_PER_CALL] {
            let ticks = 31..31 + width as u32;
            let inputs: Vec<_> = ticks.clone().map(input).collect();
            let mut outputs: Vec<_> = ticks.map(steering).collect();
            assert_eq!(validate_batch(31, &inputs), Ok(()));
            assert_eq!(validate_tick_outputs(&inputs, &outputs), Ok(()));
            outputs.pop();
            assert!(validate_tick_outputs(&inputs, &outputs).is_err());
        }
    }

    #[test]
    fn component_outputs_reject_extra_wrong_reordered_or_duplicate_ticks() {
        let inputs = [input(31), input(32)];
        assert_eq!(validate_batch(31, &inputs), Ok(()));
        assert_eq!(
            validate_tick_outputs(&inputs, &[steering(31), steering(32), steering(33)]),
            Err("component must return one steering record per requested tick")
        );
        for ticks in [[31, 33], [32, 31], [31, 31]] {
            assert_eq!(
                validate_tick_outputs(&inputs, &ticks.map(steering)),
                Err("component steering records must match the requested tick order")
            );
        }
    }
}
