//! Cross-runtime oracle. Run with the replay feature from this directory.
use std::fs;
use std::time::Instant;

use flock_component_contract::{Flight, FlightCallError, TickInput, run_checked};
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder};

/// Synthetic inputs from the independent core runtime exercise in reference.mjs.
fn observation(tick: u32) -> TickInput {
    let (population, same_cell_pairs, momentum_x, momentum_y) = match tick % 4 {
        1 => (0, 0, 0, 0),
        2 => (6, 3, 8, -12),
        3 => (5, 0, -5, 4),
        _ => (1_000_000, 499_999_500_000, 40_000_000, -40_000_000),
    };
    TickInput {
        tick,
        population,
        same_cell_pairs,
        momentum_x,
        momentum_y,
    }
}

fn session(
    engine: &Engine,
    component: &Component,
) -> wasmtime::Result<(Store<StoreLimits>, Flight)> {
    let limits = StoreLimitsBuilder::new()
        .memory_size(16 * 1024 * 1024)
        .memories(2)
        .build();
    let mut store = Store::new(engine, limits);
    store.limiter(|s| s);
    store.set_fuel(1_000_000_000)?;
    let flight = Flight::instantiate(&mut store, component, &Linker::new(engine))?;
    Ok((store, flight))
}

fn main() -> wasmtime::Result<()> {
    assert_eq!(std::env::args_os().len(), 1, "usage: replay");
    let oracle = fs::read_to_string("target/flight/oracle.txt")?;
    let expected: Vec<_> = oracle.lines().collect();
    assert_eq!(expected.len(), 1024);
    let bytes = fs::read("target/flight/flight.wasm")?;
    let start = Instant::now();
    let engine = Engine::new(Config::new().consume_fuel(true))?;
    let component = Component::from_binary(&engine, &bytes)?;
    println!(
        "component_bytes={} engine_and_compile={:?}",
        bytes.len(),
        start.elapsed()
    );
    let inputs: Vec<_> = (1..=1024).map(observation).collect();
    for width in [1usize, 64, 256] {
        let init = Instant::now();
        let (mut store, flight) = session(&engine, &component)?;
        let ready = init.elapsed();
        let mut calls = 0;
        let mut total = std::time::Duration::ZERO;
        let mut cold = None;
        for batch in inputs.chunks_exact(width) {
            store.set_fuel(1_000_000_000)?;
            let now = Instant::now();
            let reply = run_checked(batch[0].tick, batch, |first, records| {
                flight.call_run(&mut store, first, records)
            });
            let dt = now.elapsed();
            if calls == 0 {
                cold = Some(dt);
            } else {
                total += dt;
            }
            let rows = reply.map_err(|e| wasmtime::Error::msg(format!("replay failed: {e:?}")))?;
            for row in rows {
                let text = format!(
                    "FLOCK1 {} {} {} {} {} {}",
                    row.tick, row.cohesion, row.alignment, row.separation, row.wind_x, row.wind_y
                );
                assert_eq!(text, expected[row.tick as usize - 1]);
            }
            calls += 1;
        }
        println!(
            "PASS width={width} calls={calls} init={ready:?} first={cold:?} warm_mean={:?} input_bytes={} output_bytes={}",
            total / (calls - 1),
            width * 32,
            width * 24
        );
    }

    let (mut store, flight) = session(&engine, &component)?;
    let mut invalid = observation(2);
    invalid.momentum_x = 241;
    let refused = run_checked(1, &[observation(1), invalid], |first, records| {
        flight.call_run(&mut store, first, records)
    });
    assert!(matches!(refused, Err(FlightCallError::Guest(_))));
    let mut bad_geometry = observation(2);
    bad_geometry.same_cell_pairs = 2;
    assert!(flight.call_run(&mut store, 2, &[bad_geometry])?.is_err());
    // Failed requests did not consume tick 1. Check a nonzero cold start.
    assert!(flight.call_run(&mut store, 2, &[observation(2)])?.is_ok());
    assert!(flight.call_run(&mut store, 2, &[observation(2)])?.is_err());
    store.set_fuel(0)?;
    let trapped = run_checked(3, &[observation(3)], |first, records| {
        flight.call_run(&mut store, first, records)
    });
    assert!(matches!(trapped, Err(FlightCallError::Backend(_))));
    println!("PASS atomic refusal, replayed tick and fuel trap");
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines().filter(|s| s.starts_with("VmHWM:")) {
            println!("{line}");
        }
    }
    Ok(())
}
