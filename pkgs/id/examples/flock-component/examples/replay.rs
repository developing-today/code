//! Cross-runtime oracle. Run with the replay feature from this directory.
//! Executes the Wasmtime Component Model WIT `flight` world, distinct from
//! the core Wasm32 14-export `web_*` ABI (`../../roc-web-wasm/ABI.md`) and
//! 16-export Plaza `plaza_*` ABI (`../../roc-world/ABI.md`).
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
    for width in [1usize, 7, 64, 255, 256] {
        let init = Instant::now();
        let (mut store, flight) = session(&engine, &component)?;
        let ready = init.elapsed();
        let mut calls = 0;
        let mut total = std::time::Duration::ZERO;
        let mut cold = None;
        let mut count = 0;
        let mut last_batch = 0;
        for batch in inputs.chunks(width) {
            last_batch = batch.len();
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
            assert_eq!(rows.len(), batch.len());
            for row in rows {
                assert_eq!(row.tick as usize, count + 1);
                count += 1;
                let text = format!(
                    "FLOCK1 {} {} {} {} {} {}",
                    row.tick, row.cohesion, row.alignment, row.separation, row.wind_x, row.wind_y
                );
                assert_eq!(text, expected[row.tick as usize - 1]);
            }
            calls += 1;
        }
        assert_eq!(count, expected.len(), "every oracle row must be exercised");
        assert_eq!(calls as usize, inputs.len().div_ceil(width));
        assert_eq!(last_batch, (inputs.len() - 1) % width + 1);
        println!(
            "PASS width={width} calls={calls} rows={count} last_batch={last_batch} init={ready:?} first={cold:?} warm_mean={:?} max_input_bytes={} max_output_bytes={}",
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
    // A bad second item did not consume the valid first observation.
    assert!(flight.call_run(&mut store, 1, &inputs[..2])?.is_ok());
    assert!(flight.call_run(&mut store, 2, &[observation(2)])?.is_err());
    store.set_fuel(0)?;
    let trapped = run_checked(3, &[observation(3)], |first, records| {
        flight.call_run(&mut store, first, records)
    });
    assert!(matches!(trapped, Err(FlightCallError::Backend(_))));
    // Rebuild only from the caller's accepted prefix. The trapped store is
    // never used again; compare the rebuilt prefix and new rows independently.
    drop(store);
    let (mut rebuilt, flight) = session(&engine, &component)?;
    for batch in [&inputs[..2], &inputs[2..5]] {
        let rows = run_checked(batch[0].tick, batch, |first, records| {
            flight.call_run(&mut rebuilt, first, records)
        })
        .map_err(|err| wasmtime::Error::msg(format!("recovery replay failed: {err:?}")))?;
        for (row, input) in rows.iter().zip(batch) {
            let text = format!(
                "FLOCK1 {} {} {} {} {} {}",
                row.tick, row.cohesion, row.alignment, row.separation, row.wind_x, row.wind_y
            );
            assert_eq!(text, expected[input.tick as usize - 1]);
        }
    }
    println!("PASS fresh-store replay after fuel trap: 2 accepted rows, 3 continued rows");
    // Observe a separately initialized fresh session at tick 0.
    let (mut fresh, start) = session(&engine, &component)?;
    let mut zero = observation(1);
    zero.tick = 0;
    let first = start
        .call_run(&mut fresh, 0, &[zero])?
        .map_err(wasmtime::Error::msg)?;
    assert_eq!(first.len(), 1);
    let initial = &first[0];
    assert_eq!(
        (
            initial.tick,
            initial.cohesion,
            initial.alignment,
            initial.separation,
            initial.wind_x,
            initial.wind_y
        ),
        (0, 0, 8, 16, -8, 0)
    );
    // Restore at 31 and apply the six-bird observation before reading row 32.
    let (mut fresh, start) = session(&engine, &component)?;
    let mut sample = observation(2);
    sample.tick = 32;
    let rows = start
        .call_run(&mut fresh, 32, &[sample])?
        .map_err(wasmtime::Error::msg)?;
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(
        (
            r.tick,
            r.cohesion,
            r.alignment,
            r.separation,
            r.wind_x,
            r.wind_y
        ),
        (32, 8, 16, 10, -5, 5)
    );
    println!("PASS atomic refusal, replayed tick, fuel trap, initial and resumed rows");
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines().filter(|s| s.starts_with("VmHWM:")) {
            println!("{line}");
        }
    }
    Ok(())
}
