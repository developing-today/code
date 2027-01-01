//! Native Wasmtime AOT, Pulley and Wasmi phase harness for #31893.
//!
//! Operator script argument contract (#3352): every option is declared in
//! `USAGE` and parsed strictly before any file I/O or engine construction.
//! Unknown flags, stray positionals, duplicates, `--opt=value` forms and
//! valueless options exit 2 naming the argument.
//!
//! Usage:
//!   vm-native-compare --engine <wasmtime-aot|wasmtime-interp|wasmi> --wasm <path> --inputs <path>
//!                     [--seed <u32>] [--fuel-per-frame <u64>] [--help]
//!
//! Guest ABI (import-free): exports memory, init(i32), step(i32)->i32,
//! get_mem_ptr()->i32, get_checksum()->i32. `inputs` is one raw byte per frame.
//! Emits one JSON object on stdout with per-phase timings in milliseconds.
//! Never skips a tick: every input byte results in exactly one `step` call.

use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::Instant;

const USAGE: &str = "usage: vm-native-compare --engine <wasmtime-aot|wasmtime-interp|wasmi> --wasm <path> --inputs <path> [--seed <u32>] [--fuel-per-frame <u64>] [--help]";
const FB_LEN: usize = 6400;
const STATE_LEN: usize = 0x19a0;

struct Opts {
    engine: String,
    wasm: String,
    inputs: String,
    seed: u32,
    fuel_per_frame: u64,
}

fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn parse(args: &[String]) -> Result<Option<Opts>, String> {
    let mut engine = None;
    let mut wasm = None;
    let mut inputs = None;
    let mut seed = None;
    let mut fuel = None;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--help" {
            return Ok(None);
        }
        if a.starts_with("--") && a.contains('=') {
            return Err(format!("--opt=value form not accepted: {a}"));
        }
        let slot: &mut Option<String> = match a {
            "--engine" => &mut engine,
            "--wasm" => &mut wasm,
            "--inputs" => &mut inputs,
            "--seed" => &mut seed,
            "--fuel-per-frame" => &mut fuel,
            _ if a.starts_with("--") => return Err(format!("unknown option: {a}")),
            _ => return Err(format!("unexpected positional: {a}")),
        };
        if slot.is_some() {
            return Err(format!("duplicate option: {a}"));
        }
        i += 1;
        let v = args
            .get(i)
            .ok_or_else(|| format!("option {a} requires a value"))?;
        if v.starts_with("--") {
            return Err(format!("option {a} requires a value"));
        }
        *slot = Some(v.clone());
        i += 1;
    }
    let engine = engine.ok_or("missing --engine")?;
    if !matches!(
        engine.as_str(),
        "wasmtime-aot" | "wasmtime-interp" | "wasmi"
    ) {
        return Err(format!("invalid --engine: {engine}"));
    }
    Ok(Some(Opts {
        engine,
        wasm: wasm.ok_or("missing --wasm")?,
        inputs: inputs.ok_or("missing --inputs")?,
        seed: seed
            .map(|s| s.parse::<u32>().map_err(|_| format!("invalid --seed: {s}")))
            .transpose()?
            .unwrap_or(0),
        fuel_per_frame: fuel
            .map(|s| {
                s.parse::<u64>()
                    .map_err(|_| format!("invalid --fuel-per-frame: {s}"))
            })
            .transpose()?
            .filter(|n| *n >= 1)
            .unwrap_or(10_000_000),
    }))
}

/// Phase results shared by all three engines (identical measurement boundaries).
struct Run {
    validate_ms: f64,
    compile_ms: f64,
    cold_launch_ms: f64,
    frame_ms: Vec<f64>,
    guest_ms: Vec<f64>,
    abi_total_ms: f64,
    render_total_ms: f64,
    snapshot_ms: f64,
    restore_ms: f64,
    final_digest: String,
    peak_memory_bytes: u64,
    fuel_max_per_frame: u64,
    artifact_bytes: usize,
    runtime_version: String,
    note: String,
}

fn digest_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    let out = h.finalize();
    let mut s = String::from("sha256:");
    for b in out {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn run_wasmtime(o: &Opts, wasm: &[u8], inputs: &[u8]) -> Result<Run, String> {
    use wasmtime::{Config, Engine, Instance, Module, Store};
    let e = |x: wasmtime::Error| x.to_string();
    let t_launch = Instant::now();
    let mut cfg = Config::new();
    cfg.consume_fuel(true);
    let pulley = o.engine == "wasmtime-interp";
    if pulley {
        let target = match (usize::BITS, cfg!(target_endian = "big")) {
            (64, false) => "pulley64",
            (64, true) => "pulley64be",
            (32, false) => "pulley32",
            (32, true) => "pulley32be",
            _ => return Err("unsupported Pulley host word size".into()),
        };
        cfg.target(target).map_err(|err| err.to_string())?;
    }
    let engine = Engine::new(&cfg).map_err(e)?;
    if engine.is_pulley() != pulley {
        return Err("requested Wasmtime execution tier does not match the active engine".into());
    }
    let t = Instant::now();
    Module::validate(&engine, wasm).map_err(e)?;
    let validate_ms = ms(t.elapsed());
    // Cranelift emits Pulley bytecode or native code. Keep compilation,
    // serialization and launch boundaries identical for both tiers.
    let t = Instant::now();
    let artifact = engine.precompile_module(wasm).map_err(e)?;
    let compile_ms = ms(t.elapsed());
    // SAFETY: bytes were produced by this very engine's precompile_module above.
    let module = unsafe { Module::deserialize(&engine, &artifact) }.map_err(e)?;
    let mut store = Store::new(&engine, ());
    store.set_fuel(o.fuel_per_frame).map_err(e)?;
    let inst = Instance::new(&mut store, &module, &[]).map_err(e)?;
    let memory = inst
        .get_memory(&mut store, "memory")
        .ok_or("no memory export")?;
    let init = inst
        .get_typed_func::<i32, ()>(&mut store, "init")
        .map_err(e)?;
    let step = inst
        .get_typed_func::<i32, i32>(&mut store, "step")
        .map_err(e)?;
    let get_ptr = inst
        .get_typed_func::<(), i32>(&mut store, "get_mem_ptr")
        .map_err(e)?;
    let get_sum = inst
        .get_typed_func::<(), i32>(&mut store, "get_checksum")
        .map_err(e)?;
    init.call(&mut store, o.seed as i32).map_err(e)?;
    let fb_ptr = get_ptr.call(&mut store, ()).map_err(e)? as u32 as usize;
    let cold_launch_ms = ms(t_launch.elapsed());

    let (mut frame_ms, mut guest_ms) = (Vec::new(), Vec::new());
    let (mut abi, mut render, mut fuel_max) = (0.0, 0.0, 0u64);
    let mut scratch = vec![0u8; FB_LEN];
    for &inp in inputs {
        store.set_fuel(o.fuel_per_frame).map_err(e)?;
        let t0 = Instant::now();
        let tg = Instant::now();
        step.call(&mut store, inp as i32).map_err(e)?;
        let g = ms(tg.elapsed());
        let left = store.get_fuel().map_err(e)?;
        fuel_max = fuel_max.max(o.fuel_per_frame - left);
        let ta = Instant::now();
        get_sum.call(&mut store, ()).map_err(e)?;
        abi += ms(ta.elapsed());
        let tr = Instant::now();
        scratch.copy_from_slice(&memory.data(&store)[fb_ptr..fb_ptr + FB_LEN]);
        render += ms(tr.elapsed());
        guest_ms.push(g);
        frame_ms.push(ms(t0.elapsed()));
    }
    store.set_fuel(o.fuel_per_frame).map_err(e)?;
    let before = get_sum.call(&mut store, ()).map_err(e)? as u32;
    let t = Instant::now();
    let snap = memory.data(&store)[..STATE_LEN].to_vec();
    let snapshot_ms = ms(t.elapsed());
    let t = Instant::now();
    memory.data_mut(&mut store)[..STATE_LEN].copy_from_slice(&snap);
    let restore_ms = ms(t.elapsed());
    let after = get_sum.call(&mut store, ()).map_err(e)? as u32;
    if before != after {
        return Err("snapshot/restore checksum mismatch".into());
    }
    Ok(Run {
        validate_ms,
        compile_ms,
        cold_launch_ms,
        frame_ms,
        guest_ms,
        abi_total_ms: abi,
        render_total_ms: render,
        snapshot_ms,
        restore_ms,
        final_digest: digest_hex(&memory.data(&store)[..STATE_LEN]),
        peak_memory_bytes: memory.data_size(&store) as u64,
        fuel_max_per_frame: fuel_max,
        artifact_bytes: wasm.len(),
        runtime_version: if pulley {
            "wasmtime-49.0.7-pulley".into()
        } else {
            "wasmtime-49.0.7-cranelift-aot".into()
        },
        note: format!("serialized_artifact_bytes={}", artifact.len()),
    })
}

fn run_wasmi(o: &Opts, wasm: &[u8], inputs: &[u8]) -> Result<Run, String> {
    use wasmi::{Config, Engine, Linker, Module, Store};
    let e = |x: wasmi::Error| x.to_string();
    let t_launch = Instant::now();
    let mut cfg = Config::default();
    cfg.consume_fuel(true);
    let engine = Engine::new(&cfg);
    let t = Instant::now();
    Module::validate(&engine, wasm).map_err(e)?;
    let validate_ms = ms(t.elapsed());
    // Wasmi has no AOT; "compile" is translation to its register bytecode.
    let t = Instant::now();
    let module = Module::new(&engine, wasm).map_err(e)?;
    let compile_ms = ms(t.elapsed());
    let mut store = Store::new(&engine, ());
    store.set_fuel(o.fuel_per_frame).map_err(e)?;
    let linker = <Linker<()>>::new(&engine);
    let inst = linker
        .instantiate_and_start(&mut store, &module)
        .map_err(e)?;
    let memory = inst
        .get_memory(&store, "memory")
        .ok_or("no memory export")?;
    let init = inst.get_typed_func::<i32, ()>(&store, "init").map_err(e)?;
    let step = inst.get_typed_func::<i32, i32>(&store, "step").map_err(e)?;
    let get_ptr = inst
        .get_typed_func::<(), i32>(&store, "get_mem_ptr")
        .map_err(e)?;
    let get_sum = inst
        .get_typed_func::<(), i32>(&store, "get_checksum")
        .map_err(e)?;
    init.call(&mut store, o.seed as i32).map_err(e)?;
    let fb_ptr = get_ptr.call(&mut store, ()).map_err(e)? as u32 as usize;
    let cold_launch_ms = ms(t_launch.elapsed());

    let (mut frame_ms, mut guest_ms) = (Vec::new(), Vec::new());
    let (mut abi, mut render, mut fuel_max) = (0.0, 0.0, 0u64);
    let mut scratch = vec![0u8; FB_LEN];
    for &inp in inputs {
        store.set_fuel(o.fuel_per_frame).map_err(e)?;
        let t0 = Instant::now();
        let tg = Instant::now();
        step.call(&mut store, inp as i32).map_err(e)?;
        let g = ms(tg.elapsed());
        let left = store.get_fuel().map_err(e)?;
        fuel_max = fuel_max.max(o.fuel_per_frame - left);
        let ta = Instant::now();
        get_sum.call(&mut store, ()).map_err(e)?;
        abi += ms(ta.elapsed());
        let tr = Instant::now();
        scratch.copy_from_slice(&memory.data(&store)[fb_ptr..fb_ptr + FB_LEN]);
        render += ms(tr.elapsed());
        guest_ms.push(g);
        frame_ms.push(ms(t0.elapsed()));
    }
    store.set_fuel(o.fuel_per_frame).map_err(e)?;
    let before = get_sum.call(&mut store, ()).map_err(e)? as u32;
    let t = Instant::now();
    let snap = memory.data(&store)[..STATE_LEN].to_vec();
    let snapshot_ms = ms(t.elapsed());
    let t = Instant::now();
    memory.data_mut(&mut store)[..STATE_LEN].copy_from_slice(&snap);
    let restore_ms = ms(t.elapsed());
    let after = get_sum.call(&mut store, ()).map_err(e)? as u32;
    if before != after {
        return Err("snapshot/restore checksum mismatch".into());
    }
    Ok(Run {
        validate_ms,
        compile_ms,
        cold_launch_ms,
        frame_ms,
        guest_ms,
        abi_total_ms: abi,
        render_total_ms: render,
        snapshot_ms,
        restore_ms,
        final_digest: digest_hex(&memory.data(&store)[..STATE_LEN]),
        peak_memory_bytes: memory.data_size(&store) as u64,
        fuel_max_per_frame: fuel_max,
        artifact_bytes: wasm.len(),
        runtime_version: "wasmi-2.0.6-interpreter".into(),
        note: "no_aot_translation_to_register_bytecode".into(),
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match parse(&args) {
        Ok(Some(o)) => o,
        Ok(None) => {
            println!("{USAGE}");
            return;
        }
        Err(m) => {
            eprintln!("usage error: {m}\n{USAGE}");
            std::process::exit(2);
        }
    };
    let wasm = std::fs::read(&opts.wasm).unwrap_or_else(|x| {
        eprintln!("cannot read --wasm: {x}");
        std::process::exit(1)
    });
    let inputs = std::fs::read(&opts.inputs).unwrap_or_else(|x| {
        eprintln!("cannot read --inputs: {x}");
        std::process::exit(1)
    });
    let r = match opts.engine.as_str() {
        "wasmtime-aot" | "wasmtime-interp" => run_wasmtime(&opts, &wasm, &inputs),
        _ => run_wasmi(&opts, &wasm, &inputs),
    };
    match r {
        Ok(r) => {
            println!(
                "{}",
                json!({
                    "engine": opts.engine, "runtimeVersion": r.runtime_version,
                    "validateMs": r.validate_ms, "compileMs": r.compile_ms,
                    "coldLaunchMs": r.cold_launch_ms, "frameMs": r.frame_ms,
                    "guestMs": r.guest_ms, "abiTotalMs": r.abi_total_ms,
                    "renderTotalMs": r.render_total_ms, "snapshotMs": r.snapshot_ms,
                    "restoreMs": r.restore_ms, "finalDigest": r.final_digest,
                    "peakMemoryBytes": r.peak_memory_bytes,
                    "fuelMaxPerFrame": r.fuel_max_per_frame,
                    "artifactBytes": r.artifact_bytes, "ticksExecuted": inputs.len(),
                    "ticksSkipped": 0, "note": r.note,
                })
            );
        }
        Err(m) => {
            eprintln!("run error: {m}");
            std::process::exit(1);
        }
    }
}
