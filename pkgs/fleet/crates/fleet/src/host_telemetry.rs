//! Host telemetry collector (Linux `/proc` + `/sys` including big+small CPU
//! topology & utilization, with portable fallback metadata).
//! Targets the external telemetry DB via `POST /v1/hosts/<id>/telemetry` —
//! never writes to D1 or R2.

use serde_json::{Value, json};

/// Parse `/proc/meminfo` text into `(total_bytes, available_bytes, used_bytes, used_pct)`.
pub fn parse_meminfo(raw: &str) -> (u64, u64, u64, f64) {
    let mut total_kb: u64 = 0;
    let mut avail_kb: u64 = 0;
    let mut free_kb: u64 = 0;
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next().unwrap_or("");
        let val = parts
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "MemTotal:" => total_kb = val,
            "MemAvailable:" => avail_kb = val,
            "MemFree:" => free_kb = val,
            _ => {}
        }
    }
    let eff_avail = if avail_kb > 0 { avail_kb } else { free_kb };
    let used_kb = total_kb.saturating_sub(eff_avail);
    let pct = if total_kb > 0 {
        ((used_kb as f64) / (total_kb as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    (total_kb * 1024, eff_avail * 1024, used_kb * 1024, pct)
}

/// Classify big (P-core) vs small (E-core) counts from per-CPU capacity integers.
pub fn classify_big_small_cores(capacities: &[u32]) -> (usize, usize) {
    if capacities.is_empty() {
        return (0, 0);
    }
    let max_cap = *capacities.iter().max().unwrap_or(&0);
    let min_cap = *capacities.iter().min().unwrap_or(&0);
    if max_cap == min_cap {
        return (capacities.len(), 0);
    }
    let threshold = min_cap + (max_cap - min_cap) / 2;
    let big = capacities.iter().filter(|c| **c > threshold).count();
    let small = capacities.len() - big;
    (big, small)
}

/// Parse `/proc/loadavg` into `(load_1m, load_5m, load_15m)`.
pub fn parse_loadavg(raw: &str) -> (f64, f64, f64) {
    let mut parts = raw.split_whitespace();
    let l1 = parts
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let l5 = parts
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    let l15 = parts
        .next()
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(0.0);
    (l1, l5, l15)
}

/// Collect a best-effort JSON telemetry snapshot for `host_id`.
pub fn collect_snapshot(host_id: &str, hostname: &str) -> Value {
    let mem_raw = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let (mem_total, mem_avail, mem_used, mem_pct) = parse_meminfo(&mem_raw);

    let load_raw = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let (load_1m, load_5m, load_15m) = parse_loadavg(&load_raw);

    let logical_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let mut capacities = Vec::new();
    for cpu in 0..logical_threads {
        let path = format!("/sys/devices/system/cpu/cpu{cpu}/cpu_capacity");
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(cap) = text.trim().parse::<u32>()
        {
            capacities.push(cap);
        }
    }
    let (big_cores, small_cores) = if capacities.is_empty() {
        (logical_threads, 0)
    } else {
        classify_big_small_cores(&capacities)
    };

    json!({
        "host_id": host_id,
        "hostname": hostname,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "cpu": {
            "total_cores": logical_threads,
            "logical_threads": logical_threads,
            "big_cores": big_cores,
            "small_cores": small_cores,
            "total_util_pct": ((load_1m / logical_threads.max(1) as f64) * 100.0).min(100.0),
            "load_1m": load_1m,
            "load_5m": load_5m,
            "load_15m": load_15m,
        },
        "ram": {
            "total_bytes": mem_total,
            "available_bytes": mem_avail,
            "used_bytes": mem_used,
            "free_bytes": mem_avail,
            "used_pct": mem_pct,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oracle_parse_meminfo_and_big_small_core_classification() {
        let raw = "MemTotal:       16384000 kB\nMemFree:         2048000 kB\nMemAvailable:    8192000 kB\n";
        let (total, avail, used, pct) = parse_meminfo(raw);
        assert_eq!(total, 16384000 * 1024);
        assert_eq!(avail, 8192000 * 1024);
        assert_eq!(used, 8192000 * 1024);
        assert_eq!(pct, 50.0);

        let (big, small) = classify_big_small_cores(&[1024, 1024, 1024, 1024, 420, 420, 420, 420]);
        assert_eq!((big, small), (4, 4));

        let (homo_big, homo_small) = classify_big_small_cores(&[1024, 1024, 1024, 1024]);
        assert_eq!((homo_big, homo_small), (4, 0));

        assert_eq!(
            parse_loadavg("1.25 0.75 0.50 2/300 9999"),
            (1.25, 0.75, 0.50)
        );
    }
}
