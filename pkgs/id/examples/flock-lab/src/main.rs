//! Replay, compare and record deterministic ID flock projections.
//! CLI entry point for `id-flock`; `--live --wasm FILE` delegates Wasm guest
//! execution to `pilot.rs` -> `../../roc-egui/src/guest.rs` over
//! `../../roc-web-wasm/ABI.md` (`roc-web-wasm` ABI v1; no direct Wasm calls here).
mod hosts;
#[cfg(feature = "live")]
mod live;
mod model;
#[cfg(feature = "roc")]
mod pilot;

use hosts::{Backend, Host};
use model::{Grid, Rule, State, initial, parse_plan};
use std::io::{BufWriter, Read, Write};
use std::time::Instant;

const HELP: &str = "id-flock [--live [--wasm FILE] [--workers 1|2|4]] [--backend compare|bevy|hecs|packed|parallel] [--birds 10000] [--ticks 120] [--seed 7] [--plan FILE|-] [--switch TICK:BACKEND] [--record FILE]";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Options {
    birds: usize,
    ticks: usize,
    seed: u64,
    policy: Option<String>,
    wasm: Option<String>,
    workers: Option<usize>,
    backend: Option<Backend>,
    switch: Option<(usize, Backend)>,
    record: Option<String>,
}

fn parse(args: impl Iterator<Item = String>) -> Result<Options> {
    let mut opts = Options {
        birds: 10000,
        ticks: 120,
        seed: 7,
        policy: None,
        wasm: None,
        workers: None,
        backend: None,
        switch: None,
        record: None,
    };
    let mut args = args;
    let mut seen = std::collections::HashSet::new();
    while let Some(arg) = args.next() {
        if !seen.insert(arg.clone()) {
            return Err(format!("repeated argument {arg}").into());
        }
        let value = args
            .next()
            .ok_or_else(|| format!("missing value for {arg}"))?;
        match arg.as_str() {
            "--birds" => opts.birds = value.parse()?,
            "--ticks" => opts.ticks = value.parse()?,
            "--seed" => opts.seed = value.parse()?,
            "--workers" => opts.workers = Some(value.parse()?),
            "--wasm" => opts.wasm = Some(value),
            "--plan" => opts.policy = Some(value),
            "--record" => opts.record = Some(value),
            "--backend" if value == "compare" => (),
            "--backend" => opts.backend = Some(Backend::parse(&value)?),
            "--switch" => {
                let (tick, name) = value.split_once(':').ok_or("expected TICK:BACKEND")?;
                opts.switch = Some((tick.parse()?, Backend::parse(name)?));
            }
            _ => return Err(format!("unknown option {arg}").into()),
        }
    }
    if !(1..=1_000_000).contains(&opts.birds) || !(1..=65536).contains(&opts.ticks) {
        return Err("require 1..1000000 birds and 1..65536 ticks".into());
    }
    if opts.backend.is_none() && (opts.switch.is_some() || opts.record.is_some()) {
        return Err("recording or switching requires one explicit backend".into());
    }
    if opts
        .switch
        .is_some_and(|(tick, _)| tick == 0 || tick >= opts.ticks)
    {
        return Err("switch must be after tick zero and before the end".into());
    }
    if opts.record.is_some() && 20 + 8 * opts.birds as u64 * opts.ticks as u64 > 512 * 1024 * 1024 {
        return Err("recording exceeds 512 MiB".into());
    }
    if opts.wasm.is_some() && (opts.policy.is_some() || seen.contains("--ticks")) {
        return Err(
            "a live Wasm policy supplies its own tick stream, omit --ticks and --plan".into(),
        );
    }
    if opts.workers.is_some_and(|n| !matches!(n, 1 | 2 | 4)) {
        return Err("workers must be 1, 2 or 4".into());
    }
    Ok(opts)
}

fn policy(opts: &Options) -> Result<Vec<Rule>> {
    let Some(path) = opts.policy.as_deref() else {
        return Ok(vec![Rule::default(); opts.ticks]);
    };
    let input: Box<dyn Read> = if path == "-" {
        Box::new(std::io::stdin())
    } else {
        Box::new(std::fs::File::open(path)?)
    };
    let mut text = String::new();
    if input.take(4194305).read_to_string(&mut text)? > 4194304 {
        return Err("policy exceeds 4 MiB".into());
    }
    let mut rules = parse_plan(&text)?;
    if rules.len() < opts.ticks {
        return Err("policy ended before the requested tick count".into());
    }
    rules.truncate(opts.ticks);
    Ok(rules)
}

fn header(w: &mut impl Write, opts: &Options, side: i32) -> std::io::Result<()> {
    w.write_all(b"IDFLOCK1")?;
    for value in [opts.birds as u32, opts.ticks as u32, side as u32] {
        w.write_all(&value.to_le_bytes())?;
    }
    Ok(())
}

fn frame(w: &mut impl Write, state: &State) -> std::io::Result<()> {
    for (pos, _) in state {
        w.write_all(&pos.0.to_le_bytes())?;
        w.write_all(&pos.1.to_le_bytes())?;
    }
    Ok(())
}

// Non-cryptographic log fingerprint. Compare actual state, never just the hash.
fn fingerprint(state: &State) -> u64 {
    state.iter().fold(0xcbf29ce484222325, |hash, (p, v)| {
        [p.0, p.1, v.0, v.1].into_iter().fold(hash, |h, n| {
            (h ^ n as u32 as u64).wrapping_mul(0x100000001b3)
        })
    })
}

fn run(opts: &Options, backend: Backend, rules: &[Rule]) -> Result<State> {
    let mut grid = Grid::new(opts.birds);
    let mut host = Host::new(backend, initial(opts.birds, opts.seed, grid.side()));
    let mut writer = opts
        .record
        .as_ref()
        .map(std::fs::File::create_new)
        .transpose()?
        .map(BufWriter::new);
    if let Some(w) = &mut writer {
        header(w, opts, grid.side())?;
    }
    let mut times = Vec::with_capacity(opts.ticks);
    let mut switch_us = 0;
    for (tick, rule) in rules.iter().enumerate() {
        if let Some((at, next)) = opts.switch
            && tick == at
        {
                let start = Instant::now();
                host = Host::new(next, host.snapshot());
                switch_us = start.elapsed().as_micros();
            }
        }
        let start = Instant::now();
        host.tick(&mut grid, *rule);
        times.push(start.elapsed().as_nanos() as u64);
        if let Some(w) = &mut writer {
            frame(w, &host.snapshot())?;
        }
    }
    if let Some(w) = &mut writer {
        w.flush()?;
    }
    let state = host.snapshot();
    times.sort_unstable();
    let pct = |p: usize| times[(p * times.len()).div_ceil(100) - 1] as f64 / 1e6;
    let rate =
        opts.birds as f64 * opts.ticks as f64 * 1e9 / times.iter().sum::<u64>().max(1) as f64;
    println!(
        "backend={backend:?} birds={} ticks={} seed={} side={} switch={:?} switch_us={switch_us} p50_ms={:.3} p95_ms={:.3} updates_s={rate:.0} fingerprint={:016x}",
        opts.birds,
        opts.ticks,
        opts.seed,
        grid.side(),
        opts.switch,
        pct(50),
        pct(95),
        fingerprint(&state)
    );
    Ok(state)
}

fn main() -> Result<()> {
    if std::env::args().nth(1).as_deref() == Some("--help") {
        println!("{HELP}");
        return Ok(());
    }
    let mut args = std::env::args().skip(1).peekable();
    #[cfg(feature = "cpu")]
    if args.next_if(|arg| arg == "--sample").is_some() {
        return hosts::matched::sample(args.collect());
    }
    let live = args.next_if(|arg| arg == "--live").is_some();
    let opts = parse(args)?;
    if opts.workers.is_some() && (!live || !cfg!(feature = "cpu")) {
        return Err("use --features live,cpu and --live with --workers".into());
    }
    if opts.wasm.is_some() && (!live || !cfg!(feature = "roc")) {
        return Err("use --features roc and --live with --wasm".into());
    }
    let rules = policy(&opts)?;
    if live {
        if opts.switch.is_some() || opts.record.is_some() {
            return Err("use the headless runner for scheduled switches and recording".into());
        }
        #[cfg(feature = "live")]
        return live::open(opts, rules);
        #[cfg(not(feature = "live"))]
        return Err("enable the live feature to open the window".into());
    }
    if let Some(backend) = opts.backend {
        run(&opts, backend, &rules)?;
    } else {
        println!("rayon_threads={}", rayon::current_num_threads());
        let mut reference = None;
        for backend in Backend::ALL {
            let state = run(&opts, backend, &rules)?;
            if let Some(expected) = &reference {
                if &state != expected {
                    return Err(format!("state mismatch for {backend:?}").into());
                }
            } else {
                reference = Some(state);
            }
        }
        println!("exact_final_state=equal");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
