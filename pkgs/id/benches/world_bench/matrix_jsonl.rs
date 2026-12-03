//! The results.jsonl writer for the bench matrix (#5891): JSON
//! escaping, the ISO-8601 run stamp, and the per-cell JSONL lines.
//! Split out of `world_bench.rs` to keep that file under the
//! production-line limit (#1411). Everything here resolves through the
//! parent bench target (`use super::*`), exactly like the code did
//! inline.

use super::*;

fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out
}

/// Days-from-civil algorithm (Howard Hinnant) — the inverse: convert
/// Unix epoch seconds to an ISO-8601 UTC timestamp without a date
/// crate, so the manifest's `started_at_utc` is human-readable.
fn iso8601_utc(epoch_secs: u64) -> String {
    let days = (epoch_secs / 86_400) as i64;
    let secs = epoch_secs % 86_400;
    let (hour, minute, second) = (secs / 3600, (secs % 3600) / 60, secs % 60);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Write the #5896 `results.jsonl` bundle: a run-manifest record
/// followed by one record per planned matrix cell. The comparison
/// identity of a measured metric is (machine_class, workload_id,
/// interface_id, configuration_id, metric, statistic) — consumers
/// must not compare across machine classes, configurations, units,
/// or workload/interface IDs.
pub(super) fn write_results_jsonl(cells: &[MatrixCell], quick: bool) -> Result<()> {
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let run_id = format!("{}-{}", started, std::process::id());
    // The canonical machine classes are #5894's: `fleet-laptop` (the
    // reference class of BASELINES.md) and `ci-runner` (relative-only
    // series). The workflow sets ci-runner explicitly; a bare local
    // run is on the reference machine by fleet convention.
    let machine_class =
        std::env::var("ID_BENCH_MACHINE_CLASS").unwrap_or_else(|_| "fleet-laptop".to_owned());
    let git_sha = std::env::var("ID_BENCH_GIT_SHA")
        .or_else(|_| std::env::var("GITHUB_SHA"))
        .unwrap_or_else(|_| "unknown".to_owned());
    let toolchain = std::env::var("ID_BENCH_TOOLCHAIN").unwrap_or_else(|_| "unknown".to_owned());
    let build_profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let scale = if quick { "smoke" } else { "S1" };

    let mut out = String::new();
    out.push_str(&format!(
        "{{\"type\":\"manifest\",\"schema_version\":1,\"run_id\":\"{}\",\"git_sha\":\"{}\",\"started_at_utc\":\"{}\",\"machine_class\":\"{}\",\"os\":\"{}\",\"arch\":\"{}\",\"cpu_threads\":{},\"toolchain\":\"{}\",\"build_profile\":\"{}\",\"generator_version\":{},\"seed\":{}}}\n",
        json_escape(&run_id),
        json_escape(&git_sha),
        iso8601_utc(started),
        json_escape(&machine_class),
        std::env::consts::OS,
        std::env::consts::ARCH,
        threads,
        json_escape(&toolchain),
        build_profile,
        loadgen::GENERATOR_VERSION,
        BENCH_SEED,
    ));
    for cell in cells {
        let mut line = format!(
            "{{\"type\":\"cell\",\"run_id\":\"{}\",\"workload_id\":\"{}\",\"interface_id\":\"{}\",\"configuration_id\":\"{}\",\"scale\":\"{}\",\"status\":\"{}\"",
            json_escape(&run_id),
            json_escape(&cell.workload_id),
            json_escape(&cell.interface_id),
            MATRIX_CONFIGURATION,
            scale,
            cell.status,
        );
        if let Some(reason) = &cell.reason {
            line.push_str(&format!(",\"reason\":\"{}\"", json_escape(reason)));
        }
        line.push_str(",\"metrics\":[");
        if cell.status == "measured" {
            let unit = cell.unit.as_deref().unwrap_or("");
            let samples_json = cell
                .samples
                .iter()
                .map(|s| format!("{s:.3}"))
                .collect::<Vec<_>>()
                .join(",");
            for (i, (statistic, value)) in [
                ("median", median(cell.samples.clone())),
                (
                    "min",
                    cell.samples.iter().copied().fold(f64::INFINITY, f64::min),
                ),
            ]
            .iter()
            .enumerate()
            {
                if i > 0 {
                    line.push(',');
                }
                line.push_str(&format!(
                    "{{\"metric\":\"latency\",\"statistic\":\"{statistic}\",\"unit\":\"{}\",\"value\":{value:.3},\"sample_count\":{},\"samples\":[{samples_json}]}}",
                    json_escape(unit),
                    cell.samples.len(),
                ));
            }
        }
        line.push_str("]}\n");
        out.push_str(&line);
    }

    let path = std::env::var("ID_BENCH_RESULTS").unwrap_or_else(|_| "results.jsonl".to_owned());
    std::fs::write(&path, out)
        .with_context(|| format!("write benchmark matrix results to {path}"))?;
    println!("matrix results={path} cells={}", cells.len());
    Ok(())
}
