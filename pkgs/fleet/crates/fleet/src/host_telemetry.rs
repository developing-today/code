//! Full OS host telemetry collector (Linux `/proc` + `/sys` + `libc::statvfs`
//! + `libc::getifaddrs` + `systemctl`, with macOS `sysctl`/`vm_stat`/`df`/`ps`
//! fallbacks) and `POST /v1/hosts/:id/telemetry` push client.
//!
//! Matches `HostTelemetrySnapshot` in `pkgs/fleet/hosted-worker/src/host-telemetry-store.ts`
//! field-for-field (`top_cpu`, `top_memory`, `top_disk`, `watched_processes`,
//! `cpu`, `ram`, `disk`, `network`, `ports`, `services`).
//! Targets the external telemetry DB via `POST /v1/hosts/<id>/telemetry` —
//! never writes to D1 or R2.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{CStr, CString};
use std::fs;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::host_creds::{HostAuth, http_request, url_encode_segment, utc_now_rfc3339};

/// Options controlling telemetry sampling duration, top-N process lists,
/// and sticky-session watched PID/process-name probes.
#[derive(Debug, Clone)]
pub struct CollectOptions {
    /// Two-sample delta window in milliseconds (default: 200ms).
    pub sample_ms: u64,
    /// Number of entries in each of `top_cpu`, `top_memory`, and `top_disk` (default: 10).
    pub top_n: usize,
    /// Specific PIDs to probe for liveness and PID-reuse detection (`actual_pname`).
    pub watch_pids: Vec<u32>,
    /// Process names (case-insensitive) to probe for liveness.
    pub watch_pnames: Vec<String>,
}

impl Default for CollectOptions {
    fn default() -> Self {
        Self {
            sample_ms: 200,
            top_n: 10,
            watch_pids: Vec::new(),
            watch_pnames: Vec::new(),
        }
    }
}

/// Extended RAM/swap metrics parsed from `/proc/meminfo`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RamDetails {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub swap_total_bytes: u64,
    pub swap_used_bytes: u64,
    pub used_pct: f64,
}

fn round1(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 10.0).round() / 10.0
}

fn round2(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 100.0).round() / 100.0
}

/// Parse `/proc/meminfo` into full RAM & swap details.
pub fn parse_meminfo_full(raw: &str) -> RamDetails {
    let mut total_kb: u64 = 0;
    let mut avail_kb: u64 = 0;
    let mut free_kb: u64 = 0;
    let mut swap_total_kb: u64 = 0;
    let mut swap_free_kb: u64 = 0;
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
            "SwapTotal:" => swap_total_kb = val,
            "SwapFree:" => swap_free_kb = val,
            _ => {}
        }
    }
    let eff_avail = if avail_kb > 0 { avail_kb } else { free_kb };
    let used_kb = total_kb.saturating_sub(eff_avail);
    let swap_used_kb = swap_total_kb.saturating_sub(swap_free_kb);
    let pct = if total_kb > 0 {
        round1((used_kb as f64) / (total_kb as f64) * 100.0)
    } else {
        0.0
    };
    RamDetails {
        total_bytes: total_kb.saturating_mul(1024),
        free_bytes: free_kb.saturating_mul(1024),
        available_bytes: eff_avail.saturating_mul(1024),
        used_bytes: used_kb.saturating_mul(1024),
        swap_total_bytes: swap_total_kb.saturating_mul(1024),
        swap_used_bytes: swap_used_kb.saturating_mul(1024),
        used_pct: pct,
    }
}

/// Parse `/proc/meminfo` text into `(total_bytes, available_bytes, used_bytes, used_pct)`.
pub fn parse_meminfo(raw: &str) -> (u64, u64, u64, f64) {
    let d = parse_meminfo_full(raw);
    (d.total_bytes, d.available_bytes, d.used_bytes, d.used_pct)
}

/// Classify each CPU index as big (P-core, `true`) vs small (E-core, `false`)
/// from per-CPU capacity or max-frequency integers.
pub fn classify_big_small_mask(capacities: &[u32]) -> Vec<bool> {
    if capacities.is_empty() {
        return Vec::new();
    }
    let max_cap = *capacities.iter().max().unwrap_or(&0);
    let min_cap = *capacities.iter().min().unwrap_or(&0);
    if max_cap == min_cap {
        return vec![true; capacities.len()];
    }
    let threshold = min_cap + (max_cap - min_cap) / 2;
    capacities.iter().map(|c| *c > threshold).collect()
}

/// Classify big (P-core) vs small (E-core) counts from per-CPU capacity integers.
pub fn classify_big_small_cores(capacities: &[u32]) -> (usize, usize) {
    let mask = classify_big_small_mask(capacities);
    let big = mask.iter().filter(|&&b| b).count();
    let small = mask.len() - big;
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

/// Parsed `/proc/stat` CPU counters (`(total_ticks, idle_ticks)`).
#[derive(Debug, Clone, Default)]
pub struct ProcStatSample {
    pub aggregate: Option<(u64, u64)>,
    pub per_cpu: BTreeMap<usize, (u64, u64)>,
}

/// Parse `/proc/stat` into aggregate and per-CPU `(total_ticks, idle_ticks)` counters.
pub fn parse_proc_stat(raw: &str) -> ProcStatSample {
    let mut out = ProcStatSample::default();
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let Some(label) = parts.next() else {
            continue;
        };
        if !label.starts_with("cpu") {
            continue;
        }
        let nums: Vec<u64> = parts.filter_map(|s| s.parse::<u64>().ok()).collect();
        if nums.len() < 4 {
            continue;
        }
        // user, nice, system, idle, iowait, irq, softirq, steal
        let total: u64 = nums.iter().take(8).copied().sum();
        let idle = nums[3].saturating_add(nums.get(4).copied().unwrap_or(0));
        if label == "cpu" {
            out.aggregate = Some((total, idle));
        } else if let Ok(cpu_idx) = label[3..].parse::<usize>() {
            out.per_cpu.insert(cpu_idx, (total, idle));
        }
    }
    out
}

/// Compute CPU utilization percentage `[0.0, 100.0]` from two `(total_ticks, idle_ticks)` samples.
pub fn compute_cpu_util_pct(s1: (u64, u64), s2: (u64, u64)) -> f64 {
    let dt = s2.0.saturating_sub(s1.0);
    let di = s2.1.saturating_sub(s1.1);
    if dt == 0 {
        return 0.0;
    }
    let busy = dt.saturating_sub(di);
    round1(((busy as f64) / (dt as f64) * 100.0).clamp(0.0, 100.0))
}

#[derive(Debug, Clone, Default)]
struct CpuInfoParsed {
    model: Option<String>,
    physical_cores: Option<usize>,
    avg_mhz: Option<f64>,
}

fn parse_cpuinfo(raw: &str) -> CpuInfoParsed {
    let mut model: Option<String> = None;
    let mut mhz_sum = 0.0f64;
    let mut mhz_count = 0usize;
    let mut phys_core_pairs: BTreeSet<(u32, u32)> = BTreeSet::new();
    let mut cur_phys: Option<u32> = None;
    let mut cur_core: Option<u32> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if let (Some(p), Some(c)) = (cur_phys.take(), cur_core.take()) {
                phys_core_pairs.insert((p, c));
            }
            cur_phys = None;
            cur_core = None;
            continue;
        }
        let Some((k, v)) = trimmed.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "model name" | "Hardware" | "Processor" if model.is_none() && !val.is_empty() => {
                model = Some(val.to_string());
            }
            "cpu MHz" => {
                if let Ok(m) = val.parse::<f64>()
                    && m > 0.0
                {
                    mhz_sum += m;
                    mhz_count += 1;
                }
            }
            "physical id" => {
                cur_phys = val.parse::<u32>().ok();
            }
            "core id" => {
                cur_core = val.parse::<u32>().ok();
            }
            _ => {}
        }
    }
    if let (Some(p), Some(c)) = (cur_phys, cur_core) {
        phys_core_pairs.insert((p, c));
    }

    CpuInfoParsed {
        model,
        physical_cores: if phys_core_pairs.is_empty() {
            None
        } else {
            Some(phys_core_pairs.len())
        },
        avg_mhz: if mhz_count > 0 {
            Some(round1(mhz_sum / mhz_count as f64))
        } else {
            None
        },
    }
}

fn unescape_mount_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            let oct = &raw[i + 1..i + 4];
            if oct.bytes().all(|b| (b'0'..=b'7').contains(&b))
                && let Ok(val) = u8::from_str_radix(oct, 8)
            {
                out.push(val);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Parse `/proc/mounts` into `(device, mount_point, fs_type)` filtering pseudo filesystems
/// while preserving container `/` (`overlay`) mounts.
pub fn parse_proc_mounts(raw: &str) -> Vec<(String, String, String)> {
    const PSEUDO_FS: &[&str] = &[
        "proc",
        "sysfs",
        "devtmpfs",
        "devpts",
        "tmpfs",
        "cgroup",
        "cgroup2",
        "pstore",
        "securityfs",
        "debugfs",
        "tracefs",
        "configfs",
        "fusectl",
        "hugetlbfs",
        "mqueue",
        "ramfs",
        "autofs",
        "rpc_pipefs",
        "nsfs",
        "efivarfs",
        "bpf",
        "binfmt_misc",
        "squashfs",
        "selinuxfs",
        "fuse.portal",
        "fuse.gvfsd-fuse",
    ];
    let mut out = Vec::new();
    let mut seen_mounts = BTreeSet::new();
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dev), Some(mount_raw), Some(fs_type)) =
            (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let mount = unescape_mount_path(mount_raw);
        if PSEUDO_FS.contains(&fs_type) {
            continue;
        }
        if fs_type == "overlay" && mount != "/" {
            continue;
        }
        if mount.starts_with("/proc/")
            || mount.starts_with("/sys/")
            || mount.starts_with("/dev/")
            || mount.starts_with("/run/")
        {
            continue;
        }
        if seen_mounts.insert(mount.clone()) {
            out.push((dev.to_string(), mount, fs_type.to_string()));
        }
    }
    out
}

/// Parse `/proc/net/dev` into `iface -> (rx_bytes, tx_bytes)`.
pub fn parse_proc_net_dev(raw: &str) -> BTreeMap<String, (u64, u64)> {
    let mut out = BTreeMap::new();
    for line in raw.lines().skip(2) {
        let Some((iface_part, rest)) = line.split_once(':') else {
            continue;
        };
        let iface = iface_part.trim();
        if iface.is_empty() {
            continue;
        }
        let cols: Vec<u64> = rest
            .split_whitespace()
            .filter_map(|s| s.parse::<u64>().ok())
            .collect();
        if cols.len() >= 9 {
            out.insert(iface.to_string(), (cols[0], cols[8]));
        }
    }
    out
}

/// Decode a Linux `/proc/net/{tcp,udp}` hex `ADDR:PORT` token into `(ip_string, port)`.
pub fn parse_proc_net_ipv4(token: &str) -> Option<(String, u16)> {
    let (addr_hex, port_hex) = token.split_once(':')?;
    if addr_hex.len() != 8 {
        return None;
    }
    let addr_word = u32::from_str_radix(addr_hex, 16).ok()?;
    let port = u16::from_str_radix(port_hex, 16).ok()?;
    let octets = addr_word.to_ne_bytes();
    Some((Ipv4Addr::from(octets).to_string(), port))
}

/// Decode a Linux `/proc/net/{tcp6,udp6}` hex `ADDR:PORT` token into `(ip_string, port)`.
pub fn parse_proc_net_ipv6(token: &str) -> Option<(String, u16)> {
    let (addr_hex, port_hex) = token.split_once(':')?;
    if addr_hex.len() != 32 {
        return None;
    }
    let port = u16::from_str_radix(port_hex, 16).ok()?;
    let mut bytes = [0u8; 16];
    for w in 0..4 {
        let chunk = &addr_hex[w * 8..(w + 1) * 8];
        let word = u32::from_str_radix(chunk, 16).ok()?;
        bytes[w * 4..(w + 1) * 4].copy_from_slice(&word.to_ne_bytes());
    }
    Some((Ipv6Addr::from(bytes).to_string(), port))
}

/// Intermediate open socket parsed from `/proc/net/{tcp,tcp6,udp,udp6}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPortEntry {
    pub proto: String,
    pub address: String,
    pub port: u16,
    pub state: String,
    pub inode: u64,
}

/// Parse `/proc/net/{tcp,tcp6,udp,udp6}` text for listening TCP (`0A`) or bound UDP (`07`/`01`) sockets.
pub fn parse_proc_net_ports(raw: &str, proto: &str, is_v6: bool) -> Vec<ParsedPortEntry> {
    let is_tcp = proto.starts_with("tcp");
    let mut out = Vec::new();
    for line in raw.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 10 {
            continue;
        }
        let local = cols[1];
        let st_hex = cols[3];
        let state = if is_tcp {
            if st_hex == "0A" {
                "LISTEN"
            } else {
                continue;
            }
        } else if st_hex == "07" {
            "UNCONN"
        } else if st_hex == "01" {
            "ESTABLISHED"
        } else {
            continue;
        };
        let parsed = if is_v6 {
            parse_proc_net_ipv6(local)
        } else {
            parse_proc_net_ipv4(local)
        };
        let Some((address, port)) = parsed else {
            continue;
        };
        if port == 0 {
            continue;
        }
        let inode = cols[9].parse::<u64>().unwrap_or(0);
        out.push(ParsedPortEntry {
            proto: proto.to_string(),
            address,
            port,
            state: state.to_string(),
            inode,
        });
    }
    out
}

/// Parse `/proc/<pid>/stat` safely even when `comm` contains spaces or parentheses.
/// Returns `(comm, utime_ticks, stime_ticks, rss_pages)`.
pub fn parse_proc_pid_stat(raw: &str) -> Option<(String, u64, u64, u64)> {
    let open = raw.find('(')?;
    let close = raw.rfind(')')?;
    if close <= open {
        return None;
    }
    let comm = raw[open + 1..close].to_string();
    let after = raw[close + 1..].trim_start();
    let fields: Vec<&str> = after.split_whitespace().collect();
    // After `)`: field 0 is state (stat field 3).
    // utime = stat field 14 -> index 11
    // stime = stat field 15 -> index 12
    // rss   = stat field 24 -> index 21
    if fields.len() <= 21 {
        return None;
    }
    let utime = fields[11].parse::<u64>().ok()?;
    let stime = fields[12].parse::<u64>().ok()?;
    let rss = fields[21].parse::<u64>().unwrap_or(0);
    Some((comm, utime, stime, rss))
}

/// Parse `/proc/<pid>/io` into `(read_bytes, write_bytes)`.
pub fn parse_proc_pid_io(raw: &str) -> (u64, u64) {
    let mut r = 0u64;
    let mut w = 0u64;
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let key = parts.next().unwrap_or("");
        let val = parts
            .next()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "read_bytes:" => r = val,
            "write_bytes:" => w = val,
            _ => {}
        }
    }
    (r, w)
}

/// Parse `systemctl list-units --type=service --state=running --no-pager --plain --no-legend`.
pub fn parse_systemctl_units(raw: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4 && cols[0].ends_with(".service") {
            out.push((
                cols[0].to_string(),
                cols[2].to_string(),
                cols[3].to_string(),
            ));
        }
    }
    out
}

/// Parse POSIX `df -kP` output into disk volume telemetry entries (used on macOS fallback & tests).
pub fn parse_df_kp(raw: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for line in raw.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 6 {
            continue;
        }
        let fs = cols[0];
        let total_kb = cols[1].parse::<u64>().unwrap_or(0);
        let used_kb = cols[2].parse::<u64>().unwrap_or(0);
        let avail_kb = cols[3].parse::<u64>().unwrap_or(0);
        let mount = cols[5..].join(" ");
        if total_kb == 0 || fs == "devfs" || fs == "map" {
            continue;
        }
        let total_bytes = total_kb.saturating_mul(1024);
        let used_bytes = used_kb.saturating_mul(1024);
        let free_bytes = avail_kb.saturating_mul(1024);
        let used_pct = round1((used_bytes as f64 / total_bytes as f64) * 100.0);
        out.push(json!({
            "mount": mount,
            "fs": fs,
            "total_bytes": total_bytes,
            "used_bytes": used_bytes,
            "free_bytes": free_bytes,
            "used_pct": used_pct,
        }));
    }
    out
}

#[derive(Debug, Clone)]
struct LiveProc {
    pid: u32,
    pname: String,
    cmdline: String,
    user: String,
    cpu_pct: f64,
    mem_bytes: u64,
    disk_read_bps: u64,
    disk_write_bps: u64,
    disk_bps: u64,
}

impl LiveProc {
    fn to_json(&self) -> Value {
        json!({
            "pid": self.pid,
            "pname": self.pname,
            "cmdline": self.cmdline,
            "user": self.user,
            "cpu_pct": self.cpu_pct,
            "mem_bytes": self.mem_bytes,
            "disk_bps": self.disk_bps,
        })
    }
}

#[cfg(unix)]
fn collect_nic_addrs_unix() -> BTreeMap<String, (Vec<String>, Vec<String>, Vec<String>)> {
    let mut map: BTreeMap<String, (Vec<String>, Vec<String>, Vec<String>)> = BTreeMap::new();
    let mut ifap: *mut libc::ifaddrs = std::ptr::null_mut();
    let rc = unsafe { libc::getifaddrs(&mut ifap) };
    if rc != 0 || ifap.is_null() {
        return map;
    }

    let mut cur = ifap;
    while !cur.is_null() {
        let ifa = unsafe { &*cur };
        if !ifa.ifa_name.is_null() {
            let name = unsafe { CStr::from_ptr(ifa.ifa_name) }
                .to_string_lossy()
                .into_owned();
            let entry = map.entry(name).or_default();
            if !ifa.ifa_addr.is_null() {
                let family = unsafe { (*ifa.ifa_addr).sa_family as i32 };
                if family == libc::AF_INET {
                    let sin = unsafe {
                        std::ptr::read_unaligned(ifa.ifa_addr as *const libc::sockaddr_in)
                    };
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    let ip_s = ip.to_string();
                    if !entry.0.contains(&ip_s) {
                        entry.0.push(ip_s.clone());
                    }
                    if !ifa.ifa_netmask.is_null() {
                        let mask = unsafe {
                            std::ptr::read_unaligned(ifa.ifa_netmask as *const libc::sockaddr_in)
                        };
                        let prefix = u32::from_be(mask.sin_addr.s_addr).count_ones();
                        let cidr = format!("{ip_s}/{prefix}");
                        if !entry.2.contains(&cidr) {
                            entry.2.push(cidr);
                        }
                    }
                } else if family == libc::AF_INET6 {
                    let sin6 = unsafe {
                        std::ptr::read_unaligned(ifa.ifa_addr as *const libc::sockaddr_in6)
                    };
                    let ip = Ipv6Addr::from(sin6.sin6_addr.s6_addr);
                    let ip_s = ip.to_string();
                    if !entry.1.contains(&ip_s) {
                        entry.1.push(ip_s.clone());
                    }
                    if !ifa.ifa_netmask.is_null() {
                        let mask = unsafe {
                            std::ptr::read_unaligned(ifa.ifa_netmask as *const libc::sockaddr_in6)
                        };
                        let prefix: u32 =
                            mask.sin6_addr.s6_addr.iter().map(|b| b.count_ones()).sum();
                        let cidr = format!("{ip_s}/{prefix}");
                        if !entry.2.contains(&cidr) {
                            entry.2.push(cidr);
                        }
                    }
                }
            }
        }
        cur = ifa.ifa_next;
    }

    unsafe { libc::freeifaddrs(ifap) };
    map
}

#[cfg(target_os = "linux")]
fn collect_disk_linux() -> Value {
    let mounts_raw = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mounts = parse_proc_mounts(&mounts_raw);
    let mut volumes = Vec::new();
    let mut seen_devices: BTreeSet<String> = BTreeSet::new();
    let mut agg_total: u64 = 0;
    let mut agg_used: u64 = 0;
    let mut agg_free: u64 = 0;

    for (dev, mount, fs_type) in mounts {
        let Ok(c_mount) = CString::new(mount.as_str()) else {
            continue;
        };
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_mount.as_ptr(), &mut st) };
        if rc != 0 {
            continue;
        }
        let frsize = if st.f_frsize > 0 {
            st.f_frsize as u64
        } else {
            st.f_bsize as u64
        };
        let total_bytes = (st.f_blocks as u64).saturating_mul(frsize);
        if total_bytes == 0 {
            continue;
        }
        let bfree = (st.f_bfree as u64).saturating_mul(frsize);
        let free_bytes = (st.f_bavail as u64).saturating_mul(frsize);
        let used_bytes = total_bytes.saturating_sub(bfree);
        let used_pct = round1((used_bytes as f64 / total_bytes as f64) * 100.0);

        volumes.push(json!({
            "mount": mount,
            "fs": fs_type,
            "total_bytes": total_bytes,
            "used_bytes": used_bytes,
            "free_bytes": free_bytes,
            "used_pct": used_pct,
        }));

        // Avoid double-counting aggregate capacity for bind mounts sharing the same backing device.
        let dedup_key = if dev.starts_with('/') {
            dev
        } else {
            format!("{dev}:{total_bytes}")
        };
        if seen_devices.insert(dedup_key) {
            agg_total = agg_total.saturating_add(total_bytes);
            agg_used = agg_used.saturating_add(used_bytes);
            agg_free = agg_free.saturating_add(free_bytes);
        }
    }

    let agg_pct = if agg_total > 0 {
        round1((agg_used as f64 / agg_total as f64) * 100.0)
    } else {
        0.0
    };
    json!({
        "total_bytes": agg_total,
        "used_bytes": agg_used,
        "free_bytes": agg_free,
        "used_pct": agg_pct,
        "volumes": volumes,
    })
}

#[cfg(target_os = "linux")]
fn load_uid_map() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    if let Ok(raw) = fs::read_to_string("/etc/passwd") {
        for line in raw.lines() {
            let cols: Vec<&str> = line.split(':').collect();
            if cols.len() >= 3
                && let Ok(uid) = cols[2].parse::<u32>()
            {
                map.insert(uid, cols[0].to_string());
            }
        }
    }
    map
}

#[cfg(target_os = "linux")]
struct ProcSample1 {
    cpu_ticks: u64,
    read_bytes: u64,
    write_bytes: u64,
}

#[cfg(target_os = "linux")]
fn sample_linux_procs_pass1() -> HashMap<u32, ProcSample1> {
    let mut out = HashMap::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        let stat_path = format!("/proc/{pid}/stat");
        let Ok(stat_raw) = fs::read_to_string(&stat_path) else {
            continue;
        };
        let Some((_, utime, stime, _)) = parse_proc_pid_stat(&stat_raw) else {
            continue;
        };
        let (r, w) = fs::read_to_string(format!("/proc/{pid}/io"))
            .map(|s| parse_proc_pid_io(&s))
            .unwrap_or((0, 0));
        out.insert(
            pid,
            ProcSample1 {
                cpu_ticks: utime.saturating_add(stime),
                read_bytes: r,
                write_bytes: w,
            },
        );
    }
    out
}

#[cfg(target_os = "linux")]
fn sample_linux_procs_pass2(
    pass1: &HashMap<u32, ProcSample1>,
    dt_secs: f64,
    uid_map: &HashMap<u32, String>,
) -> Vec<LiveProc> {
    let clk_tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let clk_tck = if clk_tck > 0 { clk_tck as f64 } else { 100.0 };
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    let page_size = if page_size > 0 {
        page_size as u64
    } else {
        4096
    };

    let mut procs = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return procs;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid_str) = name.to_str() else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        let Ok(stat_raw) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        let Some((comm, utime, stime, rss_pages)) = parse_proc_pid_stat(&stat_raw) else {
            continue;
        };
        let ticks2 = utime.saturating_add(stime);
        let (r2, w2) = fs::read_to_string(format!("/proc/{pid}/io"))
            .map(|s| parse_proc_pid_io(&s))
            .unwrap_or((0, 0));

        let (cpu_pct, disk_read_bps, disk_write_bps) = if let Some(s1) = pass1.get(&pid) {
            let dticks = ticks2.saturating_sub(s1.cpu_ticks);
            let cpu = round1(((dticks as f64 / clk_tck) / dt_secs) * 100.0);
            let dr = ((r2.saturating_sub(s1.read_bytes)) as f64 / dt_secs).round() as u64;
            let dw = ((w2.saturating_sub(s1.write_bytes)) as f64 / dt_secs).round() as u64;
            (cpu, dr, dw)
        } else {
            (0.0, 0, 0)
        };

        let mut mem_bytes = rss_pages.saturating_mul(page_size);
        let mut user = String::new();
        if let Ok(status_raw) = fs::read_to_string(format!("/proc/{pid}/status")) {
            for line in status_raw.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    if let Some(kb) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        mem_bytes = kb.saturating_mul(1024);
                    }
                } else if let Some(rest) = line.strip_prefix("Uid:")
                    && let Some(uid) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<u32>().ok())
                {
                    user = uid_map
                        .get(&uid)
                        .cloned()
                        .unwrap_or_else(|| uid.to_string());
                }
            }
        }

        let cmdline = fs::read(format!("/proc/{pid}/cmdline"))
            .ok()
            .map(|bytes| {
                let s = bytes
                    .split(|&b| b == 0)
                    .filter(|part| !part.is_empty())
                    .map(|part| String::from_utf8_lossy(part).into_owned())
                    .collect::<Vec<_>>()
                    .join(" ");
                if s.is_empty() { comm.clone() } else { s }
            })
            .unwrap_or_else(|| comm.clone());

        procs.push(LiveProc {
            pid,
            pname: comm,
            cmdline,
            user,
            cpu_pct,
            mem_bytes,
            disk_read_bps,
            disk_write_bps,
            disk_bps: disk_read_bps.saturating_add(disk_write_bps),
        });
    }
    procs
}

#[cfg(target_os = "linux")]
fn build_socket_inode_map(procs: &[LiveProc]) -> HashMap<u64, (u32, String)> {
    let mut map = HashMap::new();
    for p in procs {
        let Ok(fds) = fs::read_dir(format!("/proc/{}/fd", p.pid)) else {
            continue;
        };
        for fd in fds.flatten() {
            let Ok(target) = fs::read_link(fd.path()) else {
                continue;
            };
            let Some(s) = target.to_str() else {
                continue;
            };
            if let Some(inner) = s.strip_prefix("socket:[").and_then(|x| x.strip_suffix(']'))
                && let Ok(inode) = inner.parse::<u64>()
            {
                map.entry(inode).or_insert_with(|| (p.pid, p.pname.clone()));
            }
        }
    }
    map
}

#[cfg(target_os = "linux")]
fn collect_ports_linux(procs: &[LiveProc]) -> Vec<Value> {
    let mut raw_entries = Vec::new();
    for (path, proto, is_v6) in [
        ("/proc/net/tcp", "tcp", false),
        ("/proc/net/tcp6", "tcp6", true),
        ("/proc/net/udp", "udp", false),
        ("/proc/net/udp6", "udp6", true),
    ] {
        if let Ok(text) = fs::read_to_string(path) {
            raw_entries.extend(parse_proc_net_ports(&text, proto, is_v6));
        }
    }
    if raw_entries.is_empty() {
        return Vec::new();
    }
    let inode_map = build_socket_inode_map(procs);
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    raw_entries.sort_by(|a, b| {
        a.port
            .cmp(&b.port)
            .then_with(|| a.proto.cmp(&b.proto))
            .then_with(|| a.address.cmp(&b.address))
    });
    for entry in raw_entries {
        let owner = inode_map.get(&entry.inode);
        let pid = owner.map(|(pid, _)| *pid);
        let dedup_key = (
            entry.proto.clone(),
            entry.address.clone(),
            entry.port,
            pid.unwrap_or(0),
        );
        if !seen.insert(dedup_key) {
            continue;
        }
        let mut obj = serde_json::Map::new();
        obj.insert("proto".into(), json!(entry.proto));
        obj.insert("address".into(), json!(entry.address));
        obj.insert("port".into(), json!(entry.port));
        obj.insert("state".into(), json!(entry.state));
        if let Some((p, pname)) = owner {
            obj.insert("pid".into(), json!(p));
            obj.insert("pname".into(), json!(pname));
        }
        out.push(Value::Object(obj));
    }
    out
}

#[cfg(target_os = "linux")]
fn collect_services_linux(procs: &[LiveProc]) -> Vec<Value> {
    let Ok(output) = Command::new("systemctl")
        .args([
            "list-units",
            "--type=service",
            "--state=running",
            "--no-pager",
            "--plain",
            "--no-legend",
        ])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let units = parse_systemctl_units(&String::from_utf8_lossy(&output.stdout));
    if units.is_empty() {
        return Vec::new();
    }

    let proc_by_pid: HashMap<u32, &LiveProc> = procs.iter().map(|p| (p.pid, p)).collect();
    let capped: Vec<_> = units.into_iter().take(50).collect();

    // Batch-query MainPID & MemoryCurrent in a single systemctl invocation.
    let mut show_cmd = Command::new("systemctl");
    show_cmd.arg("show");
    for (name, _, _) in &capped {
        show_cmd.arg(name);
    }
    show_cmd.args(["--property=Id,MainPID,MemoryCurrent", "--no-pager"]);
    let mut pid_map: HashMap<String, (Option<u32>, Option<u64>)> = HashMap::new();
    if let Ok(show_out) = show_cmd.output()
        && show_out.status.success()
    {
        let text = String::from_utf8_lossy(&show_out.stdout);
        for block in text.split("\n\n") {
            let mut id = None;
            let mut main_pid = None;
            let mut mem_cur = None;
            for line in block.lines() {
                if let Some(v) = line.strip_prefix("Id=") {
                    id = Some(v.trim().to_string());
                } else if let Some(v) = line.strip_prefix("MainPID=") {
                    main_pid = v.trim().parse::<u32>().ok().filter(|&p| p > 0);
                } else if let Some(v) = line.strip_prefix("MemoryCurrent=") {
                    mem_cur = v.trim().parse::<u64>().ok().filter(|&m| m < u64::MAX / 2);
                }
            }
            if let Some(name) = id {
                pid_map.insert(name, (main_pid, mem_cur));
            }
        }
    }

    let mut services = Vec::with_capacity(capped.len());
    for (name, status, sub_state) in capped {
        let (pid, sys_mem) = pid_map.get(&name).copied().unwrap_or((None, None));
        let proc_info = pid.and_then(|p| proc_by_pid.get(&p).copied());
        let mut obj = serde_json::Map::new();
        obj.insert("name".into(), json!(name));
        obj.insert("status".into(), json!(status));
        obj.insert("sub_state".into(), json!(sub_state));
        if let Some(p) = pid {
            obj.insert("pid".into(), json!(p));
        }
        if let Some(pi) = proc_info {
            obj.insert("cpu_pct".into(), json!(pi.cpu_pct));
            obj.insert("mem_bytes".into(), json!(sys_mem.unwrap_or(pi.mem_bytes)));
            obj.insert("disk_read_bps".into(), json!(pi.disk_read_bps));
            obj.insert("disk_write_bps".into(), json!(pi.disk_write_bps));
        } else if let Some(m) = sys_mem {
            obj.insert("mem_bytes".into(), json!(m));
        }
        services.push(Value::Object(obj));
    }
    services
}

fn evaluate_watched_processes(procs: &[LiveProc], opts: &CollectOptions) -> Vec<Value> {
    let mut watched = Vec::new();
    let by_pid: HashMap<u32, &LiveProc> = procs.iter().map(|p| (p.pid, p)).collect();

    for &pid in &opts.watch_pids {
        if let Some(p) = by_pid.get(&pid) {
            watched.push(json!({
                "pid": pid,
                "alive": true,
                "actual_pname": p.pname,
            }));
        } else {
            // Double-check directly in /proc/<pid>/comm on Linux in case the process spawned mid-window.
            #[cfg(target_os = "linux")]
            let direct = fs::read_to_string(format!("/proc/{pid}/comm"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            #[cfg(not(target_os = "linux"))]
            let direct: Option<String> = None;

            if let Some(actual) = direct {
                watched.push(json!({
                    "pid": pid,
                    "alive": true,
                    "actual_pname": actual,
                }));
            } else {
                watched.push(json!({
                    "pid": pid,
                    "alive": false,
                    "actual_pname": Value::Null,
                }));
            }
        }
    }

    for pname in &opts.watch_pnames {
        let needle = pname.trim().to_ascii_lowercase();
        if needle.is_empty() {
            continue;
        }
        let found = procs
            .iter()
            .find(|p| p.pname.to_ascii_lowercase() == needle);
        if let Some(p) = found {
            watched.push(json!({
                "pid": p.pid,
                "pname": pname,
                "alive": true,
                "actual_pname": p.pname,
            }));
        } else {
            watched.push(json!({
                "pname": pname,
                "alive": false,
                "actual_pname": Value::Null,
            }));
        }
    }
    watched
}

fn build_top_lists(procs: &[LiveProc], top_n: usize) -> (Vec<Value>, Vec<Value>, Vec<Value>) {
    let mut by_cpu: Vec<&LiveProc> = procs.iter().collect();
    by_cpu.sort_by(|a, b| {
        b.cpu_pct
            .total_cmp(&a.cpu_pct)
            .then_with(|| b.mem_bytes.cmp(&a.mem_bytes))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    let top_cpu = by_cpu
        .into_iter()
        .take(top_n)
        .map(LiveProc::to_json)
        .collect();

    let mut by_mem: Vec<&LiveProc> = procs.iter().collect();
    by_mem.sort_by(|a, b| {
        b.mem_bytes
            .cmp(&a.mem_bytes)
            .then_with(|| b.cpu_pct.total_cmp(&a.cpu_pct))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    let top_memory = by_mem
        .into_iter()
        .take(top_n)
        .map(LiveProc::to_json)
        .collect();

    let mut by_disk: Vec<&LiveProc> = procs.iter().collect();
    by_disk.sort_by(|a, b| {
        b.disk_bps
            .cmp(&a.disk_bps)
            .then_with(|| b.mem_bytes.cmp(&a.mem_bytes))
            .then_with(|| a.pid.cmp(&b.pid))
    });
    let top_disk = by_disk
        .into_iter()
        .take(top_n)
        .map(LiveProc::to_json)
        .collect();

    (top_cpu, top_memory, top_disk)
}

#[cfg(target_os = "linux")]
fn collect_snapshot_platform(host_id: &str, hostname: &str, opts: &CollectOptions) -> Value {
    let sample_ms = opts.sample_ms.clamp(20, 5_000);
    let top_n = opts.top_n.clamp(1, 50);

    // Unified Sample 1: /proc/stat + /proc/net/dev + /proc/[pid]/{stat,io}.
    let stat1 = parse_proc_stat(&fs::read_to_string("/proc/stat").unwrap_or_default());
    let net1 = parse_proc_net_dev(&fs::read_to_string("/proc/net/dev").unwrap_or_default());
    let procs1 = sample_linux_procs_pass1();
    let t0 = Instant::now();

    std::thread::sleep(Duration::from_millis(sample_ms));
    let dt_secs = t0.elapsed().as_secs_f64().max(0.001);

    // Unified Sample 2.
    let stat2 = parse_proc_stat(&fs::read_to_string("/proc/stat").unwrap_or_default());
    let net2 = parse_proc_net_dev(&fs::read_to_string("/proc/net/dev").unwrap_or_default());
    let uid_map = load_uid_map();
    let live_procs = sample_linux_procs_pass2(&procs1, dt_secs, &uid_map);

    let captured_at = utc_now_rfc3339();
    let uptime_sec = fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|s| {
            s.split_whitespace()
                .next()
                .and_then(|n| n.parse::<f64>().ok())
        })
        .map(|f| f.max(0.0) as u64)
        .unwrap_or(0);

    // RAM.
    let ram = parse_meminfo_full(&fs::read_to_string("/proc/meminfo").unwrap_or_default());

    // CPU topology, frequencies, big/small core utilization.
    let load_raw = fs::read_to_string("/proc/loadavg").unwrap_or_default();
    let (load_1m, load_5m, load_15m) = parse_loadavg(&load_raw);
    let cpuinfo = parse_cpuinfo(&fs::read_to_string("/proc/cpuinfo").unwrap_or_default());
    let logical_threads = stat2.per_cpu.len().max(
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
    );
    let total_cores = cpuinfo.physical_cores.unwrap_or(logical_threads);

    // Read per-CPU capacity (ARM big.LITTLE) or max_freq (x86 P/E cores) for big/small classification.
    let mut cap_values: Vec<u32> = Vec::with_capacity(logical_threads);
    let mut max_freqs_mhz: Vec<Option<f64>> = Vec::with_capacity(logical_threads);
    let mut cur_freq_sum = 0.0f64;
    let mut cur_freq_count = 0usize;

    for cpu in 0..logical_threads {
        let cap = fs::read_to_string(format!("/sys/devices/system/cpu/cpu{cpu}/cpu_capacity"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok());
        let max_khz = fs::read_to_string(format!(
            "/sys/devices/system/cpu/cpu{cpu}/cpufreq/cpuinfo_max_freq"
        ))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok());
        let cur_khz = fs::read_to_string(format!(
            "/sys/devices/system/cpu/cpu{cpu}/cpufreq/scaling_cur_freq"
        ))
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok());

        if let Some(khz) = cur_khz
            && khz > 0
        {
            cur_freq_sum += khz as f64 / 1000.0;
            cur_freq_count += 1;
        }
        max_freqs_mhz.push(max_khz.map(|k| round1(k as f64 / 1000.0)));
        if let Some(c) = cap {
            cap_values.push(c);
        } else if let Some(k) = max_khz {
            cap_values.push(k);
        }
    }

    let big_mask = if cap_values.len() == logical_threads {
        classify_big_small_mask(&cap_values)
    } else {
        vec![true; logical_threads]
    };
    let big_cores = big_mask.iter().filter(|&&b| b).count();
    let small_cores = big_mask.len() - big_cores;

    let total_util_pct = match (stat1.aggregate, stat2.aggregate) {
        (Some(a), Some(b)) => compute_cpu_util_pct(a, b),
        _ => 0.0,
    };

    let mut big_s1 = (0u64, 0u64);
    let mut big_s2 = (0u64, 0u64);
    let mut small_s1 = (0u64, 0u64);
    let mut small_s2 = (0u64, 0u64);
    let mut big_max_mhz: Option<f64> = None;
    let mut small_max_mhz: Option<f64> = None;

    for (cpu, &is_big) in big_mask.iter().enumerate() {
        if let (Some(c1), Some(c2)) = (stat1.per_cpu.get(&cpu), stat2.per_cpu.get(&cpu)) {
            if is_big {
                big_s1.0 = big_s1.0.saturating_add(c1.0);
                big_s1.1 = big_s1.1.saturating_add(c1.1);
                big_s2.0 = big_s2.0.saturating_add(c2.0);
                big_s2.1 = big_s2.1.saturating_add(c2.1);
            } else {
                small_s1.0 = small_s1.0.saturating_add(c1.0);
                small_s1.1 = small_s1.1.saturating_add(c1.1);
                small_s2.0 = small_s2.0.saturating_add(c2.0);
                small_s2.1 = small_s2.1.saturating_add(c2.1);
            }
        }
        if let Some(mhz) = max_freqs_mhz.get(cpu).copied().flatten() {
            if is_big {
                big_max_mhz = Some(big_max_mhz.map_or(mhz, |cur| cur.max(mhz)));
            } else {
                small_max_mhz = Some(small_max_mhz.map_or(mhz, |cur| cur.max(mhz)));
            }
        }
    }

    let big_util_pct = compute_cpu_util_pct(big_s1, big_s2);
    let small_util_pct = if small_cores > 0 {
        compute_cpu_util_pct(small_s1, small_s2)
    } else {
        0.0
    };
    let freq_mhz = if cur_freq_count > 0 {
        Some(round1(cur_freq_sum / cur_freq_count as f64))
    } else {
        cpuinfo.avg_mhz
    };

    let mut cpu_obj = serde_json::Map::new();
    if let Some(m) = cpuinfo.model {
        cpu_obj.insert("model".into(), json!(m));
    }
    cpu_obj.insert("total_cores".into(), json!(total_cores));
    cpu_obj.insert("logical_threads".into(), json!(logical_threads));
    cpu_obj.insert("big_cores".into(), json!(big_cores));
    cpu_obj.insert("small_cores".into(), json!(small_cores));
    cpu_obj.insert("total_util_pct".into(), json!(total_util_pct));
    cpu_obj.insert("big_util_pct".into(), json!(big_util_pct));
    cpu_obj.insert("small_util_pct".into(), json!(small_util_pct));
    cpu_obj.insert("load_1m".into(), json!(load_1m));
    cpu_obj.insert("load_5m".into(), json!(load_5m));
    cpu_obj.insert("load_15m".into(), json!(load_15m));
    if let Some(f) = freq_mhz {
        cpu_obj.insert("freq_mhz".into(), json!(f));
    }
    if let Some(bm) = big_max_mhz.or(freq_mhz) {
        cpu_obj.insert("big_max_mhz".into(), json!(bm));
    }
    if let Some(sm) = small_max_mhz {
        cpu_obj.insert("small_max_mhz".into(), json!(sm));
    }

    // Disk.
    let disk = collect_disk_linux();

    // Network NICs + two-sample throughput.
    let addrs_by_nic = collect_nic_addrs_unix();
    let mut nic_names: BTreeSet<String> = BTreeSet::new();
    nic_names.extend(addrs_by_nic.keys().cloned());
    nic_names.extend(net2.keys().cloned());

    let mut nics = Vec::new();
    let mut total_ext_rx_bps = 0.0f64;
    let mut total_ext_tx_bps = 0.0f64;
    let mut max_link_mbps = 0.0f64;

    for name in nic_names {
        let (ipv4, ipv6, cidrs) = addrs_by_nic.get(&name).cloned().unwrap_or_default();
        let mac = fs::read_to_string(format!("/sys/class/net/{name}/address"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let state = fs::read_to_string(format!("/sys/class/net/{name}/operstate"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".to_string());
        let speed_mbps = fs::read_to_string(format!("/sys/class/net/{name}/speed"))
            .ok()
            .and_then(|s| s.trim().parse::<i64>().ok())
            .filter(|&v| v > 0)
            .map(|v| v as u64);

        let (rx_bps, tx_bps) = match (net1.get(&name), net2.get(&name)) {
            (Some(&(r1, t1)), Some(&(r2, t2))) => (
                ((r2.saturating_sub(r1)) as f64 / dt_secs).round() as u64,
                ((t2.saturating_sub(t1)) as f64 / dt_secs).round() as u64,
            ),
            _ => (0, 0),
        };

        if name != "lo" {
            total_ext_rx_bps += rx_bps as f64;
            total_ext_tx_bps += tx_bps as f64;
            if let Some(sp) = speed_mbps {
                max_link_mbps = max_link_mbps.max(sp as f64);
            }
        }

        let mut nic_obj = serde_json::Map::new();
        nic_obj.insert("name".into(), json!(name));
        if let Some(m) = mac {
            nic_obj.insert("mac".into(), json!(m));
        }
        nic_obj.insert("ipv4".into(), json!(ipv4));
        nic_obj.insert("ipv6".into(), json!(ipv6));
        nic_obj.insert("cidrs".into(), json!(cidrs));
        nic_obj.insert("state".into(), json!(state));
        if let Some(sp) = speed_mbps {
            nic_obj.insert("speed_mbps".into(), json!(sp));
        }
        nic_obj.insert("rx_bps".into(), json!(rx_bps));
        nic_obj.insert("tx_bps".into(), json!(tx_bps));
        nics.push(Value::Object(nic_obj));
    }

    let obs_dl_mbps = round2((total_ext_rx_bps * 8.0) / 1_000_000.0);
    let obs_ul_mbps = round2((total_ext_tx_bps * 8.0) / 1_000_000.0);
    let estimated_download_mbps = if obs_dl_mbps > 0.0 {
        obs_dl_mbps
    } else {
        max_link_mbps
    };
    let estimated_upload_mbps = if obs_ul_mbps > 0.0 {
        obs_ul_mbps
    } else {
        max_link_mbps
    };

    let ports = collect_ports_linux(&live_procs);
    let services = collect_services_linux(&live_procs);
    let (top_cpu, top_memory, top_disk) = build_top_lists(&live_procs, top_n);
    let watched_processes = evaluate_watched_processes(&live_procs, opts);

    json!({
        "host_id": host_id,
        "captured_at": captured_at,
        "hostname": hostname,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "uptime_sec": uptime_sec,
        "cpu": Value::Object(cpu_obj),
        "ram": {
            "total_bytes": ram.total_bytes,
            "used_bytes": ram.used_bytes,
            "free_bytes": ram.free_bytes,
            "available_bytes": ram.available_bytes,
            "swap_total_bytes": ram.swap_total_bytes,
            "swap_used_bytes": ram.swap_used_bytes,
            "used_pct": ram.used_pct,
        },
        "disk": disk,
        "network": {
            "estimated_download_mbps": estimated_download_mbps,
            "estimated_upload_mbps": estimated_upload_mbps,
            "last_bandwidth_probe_at": captured_at,
            "nics": nics,
        },
        "ports": ports,
        "services": services,
        "top_cpu": top_cpu,
        "top_memory": top_memory,
        "top_disk": top_disk,
        "watched_processes": watched_processes,
    })
}

#[cfg(target_os = "macos")]
fn run_cmd_stdout(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn collect_snapshot_platform(host_id: &str, hostname: &str, opts: &CollectOptions) -> Value {
    let captured_at = utc_now_rfc3339();
    let top_n = opts.top_n.clamp(1, 50);

    let model = run_cmd_stdout("sysctl", &["-n", "machdep.cpu.brand_string"])
        .trim()
        .to_string();
    let logical_threads = run_cmd_stdout("sysctl", &["-n", "hw.logicalcpu"])
        .trim()
        .parse::<usize>()
        .unwrap_or_else(|_| {
            std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(1)
        });
    let total_cores = run_cmd_stdout("sysctl", &["-n", "hw.physicalcpu"])
        .trim()
        .parse::<usize>()
        .unwrap_or(logical_threads);
    let big_cores = run_cmd_stdout("sysctl", &["-n", "hw.perflevel0.physicalcpu"])
        .trim()
        .parse::<usize>()
        .unwrap_or(total_cores);
    let small_cores = run_cmd_stdout("sysctl", &["-n", "hw.perflevel1.physicalcpu"])
        .trim()
        .parse::<usize>()
        .unwrap_or(0);
    let load_str = run_cmd_stdout("sysctl", &["-n", "vm.loadavg"]);
    let load_clean = load_str.trim().trim_matches(|c| c == '{' || c == '}');
    let (load_1m, load_5m, load_15m) = parse_loadavg(load_clean);

    // RAM via sysctl hw.memsize + vm_stat.
    let mem_total = run_cmd_stdout("sysctl", &["-n", "hw.memsize"])
        .trim()
        .parse::<u64>()
        .unwrap_or(0);
    let vm_raw = run_cmd_stdout("vm_stat", &[]);
    let page_size: u64 = vm_raw
        .lines()
        .next()
        .and_then(|l| l.split("page size of ").nth(1))
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .unwrap_or(16384);
    let mut pages_free = 0u64;
    let mut pages_inactive = 0u64;
    for line in vm_raw.lines() {
        let count = line
            .split(':')
            .nth(1)
            .and_then(|v| v.trim().trim_end_matches('.').parse::<u64>().ok())
            .unwrap_or(0);
        if line.starts_with("Pages free:") {
            pages_free = count;
        } else if line.starts_with("Pages inactive:") {
            pages_inactive = count;
        }
    }
    let free_bytes = pages_free.saturating_mul(page_size);
    let avail_bytes = (pages_free + pages_inactive).saturating_mul(page_size);
    let used_bytes = mem_total.saturating_sub(avail_bytes);
    let mem_pct = if mem_total > 0 {
        round1((used_bytes as f64 / mem_total as f64) * 100.0)
    } else {
        0.0
    };

    // Disk via df -kP.
    let df_raw = run_cmd_stdout("df", &["-kP"]);
    let volumes = parse_df_kp(&df_raw);
    let mut agg_total = 0u64;
    let mut agg_used = 0u64;
    let mut agg_free = 0u64;
    for v in &volumes {
        agg_total = agg_total.saturating_add(v["total_bytes"].as_u64().unwrap_or(0));
        agg_used = agg_used.saturating_add(v["used_bytes"].as_u64().unwrap_or(0));
        agg_free = agg_free.saturating_add(v["free_bytes"].as_u64().unwrap_or(0));
    }
    let agg_pct = if agg_total > 0 {
        round1((agg_used as f64 / agg_total as f64) * 100.0)
    } else {
        0.0
    };

    // NICs via libc::getifaddrs.
    let addrs = collect_nic_addrs_unix();
    let nics: Vec<Value> = addrs
        .into_iter()
        .map(|(name, (ipv4, ipv6, cidrs))| {
            json!({
                "name": name,
                "ipv4": ipv4,
                "ipv6": ipv6,
                "cidrs": cidrs,
                "state": "up",
                "rx_bps": 0,
                "tx_bps": 0,
            })
        })
        .collect();

    // Processes via ps.
    let ps_raw = run_cmd_stdout("ps", &["-axo", "pid=,user=,%cpu=,rss=,comm="]);
    let mut live_procs = Vec::new();
    for line in ps_raw.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 5 {
            continue;
        }
        let Ok(pid) = cols[0].parse::<u32>() else {
            continue;
        };
        let user = cols[1].to_string();
        let cpu_pct = round1(cols[2].parse::<f64>().unwrap_or(0.0));
        let mem_bytes = cols[3].parse::<u64>().unwrap_or(0).saturating_mul(1024);
        let cmdline = cols[4..].join(" ");
        let pname = cmdline.rsplit('/').next().unwrap_or(&cmdline).to_string();
        live_procs.push(LiveProc {
            pid,
            pname,
            cmdline,
            user,
            cpu_pct,
            mem_bytes,
            disk_read_bps: 0,
            disk_write_bps: 0,
            disk_bps: 0,
        });
    }

    let total_util_pct = round1(
        (live_procs.iter().map(|p| p.cpu_pct).sum::<f64>() / logical_threads.max(1) as f64)
            .clamp(0.0, 100.0),
    );
    let (top_cpu, top_memory, top_disk) = build_top_lists(&live_procs, top_n);
    let watched_processes = evaluate_watched_processes(&live_procs, opts);

    json!({
        "host_id": host_id,
        "captured_at": captured_at,
        "hostname": hostname,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "uptime_sec": 0,
        "cpu": {
            "model": model,
            "total_cores": total_cores,
            "logical_threads": logical_threads,
            "big_cores": big_cores,
            "small_cores": small_cores,
            "total_util_pct": total_util_pct,
            "big_util_pct": total_util_pct,
            "small_util_pct": 0.0,
            "load_1m": load_1m,
            "load_5m": load_5m,
            "load_15m": load_15m,
        },
        "ram": {
            "total_bytes": mem_total,
            "used_bytes": used_bytes,
            "free_bytes": free_bytes,
            "available_bytes": avail_bytes,
            "swap_total_bytes": 0,
            "swap_used_bytes": 0,
            "used_pct": mem_pct,
        },
        "disk": {
            "total_bytes": agg_total,
            "used_bytes": agg_used,
            "free_bytes": agg_free,
            "used_pct": agg_pct,
            "volumes": volumes,
        },
        "network": {
            "estimated_download_mbps": 0.0,
            "estimated_upload_mbps": 0.0,
            "last_bandwidth_probe_at": captured_at,
            "nics": nics,
        },
        "ports": [],
        "services": [],
        "top_cpu": top_cpu,
        "top_memory": top_memory,
        "top_disk": top_disk,
        "watched_processes": watched_processes,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn collect_snapshot_platform(host_id: &str, hostname: &str, opts: &CollectOptions) -> Value {
    let captured_at = utc_now_rfc3339();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let watched = evaluate_watched_processes(&[], opts);
    json!({
        "host_id": host_id,
        "captured_at": captured_at,
        "hostname": hostname,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "uptime_sec": 0,
        "cpu": {
            "total_cores": threads,
            "logical_threads": threads,
            "big_cores": threads,
            "small_cores": 0,
            "total_util_pct": 0.0,
            "big_util_pct": 0.0,
            "small_util_pct": 0.0,
            "load_1m": 0.0,
            "load_5m": 0.0,
            "load_15m": 0.0,
        },
        "ram": {
            "total_bytes": 0,
            "used_bytes": 0,
            "free_bytes": 0,
            "available_bytes": 0,
            "swap_total_bytes": 0,
            "swap_used_bytes": 0,
            "used_pct": 0.0,
        },
        "disk": {
            "total_bytes": 0,
            "used_bytes": 0,
            "free_bytes": 0,
            "used_pct": 0.0,
            "volumes": [],
        },
        "network": {
            "estimated_download_mbps": 0.0,
            "estimated_upload_mbps": 0.0,
            "last_bandwidth_probe_at": captured_at,
            "nics": [],
        },
        "ports": [],
        "services": [],
        "top_cpu": [],
        "top_memory": [],
        "top_disk": [],
        "watched_processes": watched,
    })
}

/// Collect a full `HostTelemetrySnapshot` JSON payload using custom sampling and watch options.
pub fn collect_snapshot_with_options(
    host_id: &str,
    hostname: &str,
    opts: &CollectOptions,
) -> Value {
    collect_snapshot_platform(host_id, hostname, opts)
}

/// Collect a full `HostTelemetrySnapshot` JSON payload with default options (backwards compatible).
pub fn collect_snapshot(host_id: &str, hostname: &str) -> Value {
    collect_snapshot_with_options(host_id, hostname, &CollectOptions::default())
}

/// Push a telemetry snapshot to `POST {hosted_origin}/v1/hosts/{host_id}/telemetry`.
pub fn push_snapshot(
    agent: &ureq::Agent,
    hosted_origin: &str,
    host_id: &str,
    auth: &HostAuth,
    snapshot: &Value,
) -> Result<Value, String> {
    let base = hosted_origin.trim_end_matches('/');
    let seg = url_encode_segment(host_id);
    let url = format!("{base}/v1/hosts/{seg}/telemetry");
    let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
    auth.apply_headers(&mut headers);
    let body = snapshot.to_string();
    let (status, resp_text) = http_request(agent, "POST", &url, &headers, Some(&body))?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "telemetry push failed (HTTP {status}): {}",
            &resp_text[..resp_text.len().min(300)]
        ));
    }
    serde_json::from_str(&resp_text)
        .map_err(|e| format!("telemetry push returned invalid JSON: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_creds::build_http_agent;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread;

    // Oracle: Linux /proc/meminfo, big/small core classification, and /proc/loadavg specs.
    #[test]
    fn oracle_parse_meminfo_and_big_small_core_classification() {
        let raw = "MemTotal:       16384000 kB\nMemFree:         2048000 kB\nMemAvailable:    8192000 kB\nSwapTotal:       4096000 kB\nSwapFree:        3072000 kB\n";
        let (total, avail, used, pct) = parse_meminfo(raw);
        assert_eq!(total, 16384000 * 1024);
        assert_eq!(avail, 8192000 * 1024);
        assert_eq!(used, 8192000 * 1024);
        assert_eq!(pct, 50.0);

        let full = parse_meminfo_full(raw);
        assert_eq!(full.free_bytes, 2048000 * 1024);
        assert_eq!(full.swap_total_bytes, 4096000 * 1024);
        assert_eq!(full.swap_used_bytes, 1024000 * 1024);

        let (big, small) = classify_big_small_cores(&[1024, 1024, 1024, 1024, 420, 420, 420, 420]);
        assert_eq!((big, small), (4, 4));

        let (homo_big, homo_small) = classify_big_small_cores(&[1024, 1024, 1024, 1024]);
        assert_eq!((homo_big, homo_small), (4, 0));

        assert_eq!(
            parse_loadavg("1.25 0.75 0.50 2/300 9999"),
            (1.25, 0.75, 0.50)
        );
    }

    // Oracle: Linux /proc/stat two-sample utilization, /proc/net/dev, /proc/net/{tcp,tcp6,udp},
    // /proc/mounts filtering, /proc/[pid]/{stat,io}, systemctl units, and df -kP parsers.
    #[test]
    fn oracle_os_proc_and_command_parsers_match_kernel_formats() {
        let stat1 = parse_proc_stat(
            "cpu  100 0 50 850 0 0 0 0\ncpu0 50 0 25 425 0 0 0 0\ncpu1 50 0 25 425 0 0 0 0\n",
        );
        let stat2 = parse_proc_stat(
            "cpu  150 0 100 950 0 0 0 0\ncpu0 90 0 55 455 0 0 0 0\ncpu1 60 0 45 495 0 0 0 0\n",
        );
        // Aggregate: dt=200, di=100 -> 50.0%
        assert_eq!(
            compute_cpu_util_pct(stat1.aggregate.unwrap(), stat2.aggregate.unwrap()),
            50.0
        );
        // cpu0: dt=100, di=30 -> 70.0%
        assert_eq!(
            compute_cpu_util_pct(stat1.per_cpu[&0], stat2.per_cpu[&0]),
            70.0
        );
        // cpu1: dt=100, di=70 -> 30.0%
        assert_eq!(
            compute_cpu_util_pct(stat1.per_cpu[&1], stat2.per_cpu[&1]),
            30.0
        );

        let net = parse_proc_net_dev(
            "Inter-|   Receive | Transmit\n face |bytes packets errs drop fifo frame compressed multicast|bytes packets\n  lo: 12345 10 0 0 0 0 0 0 12345 10 0 0 0 0 0 0\n eth0: 987654 100 0 0 0 0 0 0 456789 80 0 0 0 0 0 0\n",
        );
        assert_eq!(net["lo"], (12345, 12345));
        assert_eq!(net["eth0"], (987654, 456789));

        // TCP listening IPv4 (0A) vs ESTABLISHED (01) ignored.
        let tcp_raw = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 55512 1 00000000
   1: 0100007F:1F90 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 55513 1 00000000
";
        let ports = parse_proc_net_ports(tcp_raw, "tcp", false);
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].port, 8080);
        assert_eq!(ports[0].state, "LISTEN");
        assert_eq!(ports[0].inode, 55512);
        #[cfg(target_endian = "little")]
        assert_eq!(ports[0].address, "127.0.0.1");

        // IPv6 loopback ::1 on port 22.
        let tcp6_raw = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000001000000:0016 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000 0 0 99999 1 0
";
        let ports6 = parse_proc_net_ports(tcp6_raw, "tcp6", true);
        assert_eq!(ports6.len(), 1);
        assert_eq!(ports6[0].port, 22);
        #[cfg(target_endian = "little")]
        assert_eq!(ports6[0].address, "::1");

        // Mounts filter drops proc/tmpfs/non-root overlay while keeping / overlay and /data ext4!
        let mounts_raw = "\
overlay / overlay rw 0 0
proc /proc proc rw 0 0
tmpfs /tmp tmpfs rw 0 0
overlay /var/lib/docker/overlay2/abc/merged overlay rw 0 0
/dev/nvme0n1p2 /data\\040vol ext4 rw 0 0
";
        let mounts = parse_proc_mounts(mounts_raw);
        assert_eq!(mounts.len(), 2);
        assert_eq!(mounts[0].1, "/");
        assert_eq!(mounts[1].1, "/data vol");

        // /proc/[pid]/stat with spaces & nested parentheses in comm.
        let stat_line = "4242 (my (weird) proc) S 1 4242 4242 0 -1 4194304 100 0 0 0 120 30 0 0 20 0 1 0 1000 50000 2048 18446744073709551615";
        let (comm, ut, st, rss) = parse_proc_pid_stat(stat_line).unwrap();
        assert_eq!(comm, "my (weird) proc");
        assert_eq!((ut, st, rss), (120, 30, 2048));

        let io = parse_proc_pid_io("rchar: 10\nread_bytes: 4096\nwrite_bytes: 8192\n");
        assert_eq!(io, (4096, 8192));

        let units = parse_systemctl_units(
            "ssh.service loaded active running OpenBSD SSH\nfoo.socket loaded active listening Foo\n",
        );
        assert_eq!(
            units,
            vec![("ssh.service".into(), "active".into(), "running".into())]
        );

        let df = parse_df_kp(
            "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/disk3s1 1000 250 750 25% /\n",
        );
        assert_eq!(df.len(), 1);
        assert_eq!(df[0]["mount"], "/");
        assert_eq!(df[0]["used_pct"], 25.0);
    }

    // Oracle: Live HostTelemetrySnapshot schema contract (`host-telemetry-store.ts`) +
    // watched_processes contract (`host-sessions.ts`: current PID alive with actual_pname,
    // dead PID alive=false actual_pname=null, dead pname alive=false actual_pname=null).
    #[test]
    fn oracle_live_snapshot_populates_all_schema_fields_and_watched_processes() {
        let my_pid = std::process::id();
        let dead_pid = 4_000_000u32;
        let opts = CollectOptions {
            sample_ms: 40,
            top_n: 10,
            watch_pids: vec![my_pid, dead_pid],
            watch_pnames: vec!["definitely-not-a-real-process-xyz".to_string()],
        };
        let snap = collect_snapshot_with_options("host-live-1", "test-host", &opts);

        assert_eq!(snap["host_id"], "host-live-1");
        assert_eq!(snap["hostname"], "test-host");
        assert!(snap["captured_at"].as_str().unwrap().ends_with('Z'));
        assert!(snap["cpu"]["total_cores"].as_u64().unwrap() >= 1);
        assert!(snap["cpu"]["big_util_pct"].is_number());
        assert!(snap["cpu"]["small_util_pct"].is_number());
        assert!(snap["ram"]["total_bytes"].as_u64().unwrap() > 0);
        assert!(snap["disk"]["volumes"].is_array());
        assert!(snap["network"]["nics"].is_array());
        assert!(snap["ports"].is_array());
        assert!(snap["services"].is_array());
        assert!(snap["top_cpu"].is_array());
        // CRITICAL FIELD SPELLING: `top_memory`, NOT `top_mem`!
        assert!(snap["top_memory"].is_array());
        assert!(snap.get("top_mem").is_none());
        assert!(snap["top_disk"].is_array());

        #[cfg(target_os = "linux")]
        {
            assert!(
                !snap["disk"]["volumes"].as_array().unwrap().is_empty(),
                "Linux snapshot must collect at least one real disk volume (including container /)"
            );
            assert!(
                !snap["network"]["nics"].as_array().unwrap().is_empty(),
                "Linux snapshot must collect at least one NIC (e.g., lo/eth0)"
            );
            assert!(
                !snap["top_memory"].as_array().unwrap().is_empty(),
                "Linux snapshot must collect top_memory processes"
            );
        }

        let watched = snap["watched_processes"].as_array().unwrap();
        assert_eq!(watched.len(), 3);
        let self_entry = watched.iter().find(|w| w["pid"] == my_pid).unwrap();
        assert_eq!(self_entry["alive"], true);
        assert!(
            self_entry["actual_pname"]
                .as_str()
                .is_some_and(|s| !s.is_empty()),
            "alive watched PID must report non-empty actual_pname"
        );
        let dead_entry = watched.iter().find(|w| w["pid"] == dead_pid).unwrap();
        assert_eq!(dead_entry["alive"], false);
        assert!(dead_entry["actual_pname"].is_null());

        let missing_pname = watched
            .iter()
            .find(|w| w["pname"] == "definitely-not-a-real-process-xyz")
            .unwrap();
        assert_eq!(missing_pname["alive"], false);
        assert!(missing_pname["actual_pname"].is_null());
    }

    // Oracle: fleet-hosted `POST /v1/hosts/:id/telemetry` wire contract.
    #[test]
    fn oracle_push_snapshot_posts_json_and_auth_headers_to_telemetry_endpoint() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let origin = format!("http://127.0.0.1:{port}");

        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut req_line = String::new();
            reader.read_line(&mut req_line).unwrap();
            let mut headers = HashMap::new();
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                let n = reader.read_line(&mut line).unwrap();
                if n == 0 || line == "\r\n" || line == "\n" {
                    break;
                }
                if let Some((k, v)) = line.split_once(':') {
                    let kl = k.trim().to_ascii_lowercase();
                    let vv = v.trim().to_string();
                    if kl == "content-length" {
                        content_len = vv.parse().unwrap_or(0);
                    }
                    headers.insert(kl, vv);
                }
            }
            let mut body_bytes = vec![0u8; content_len];
            reader.read_exact(&mut body_bytes).unwrap();
            drop(reader);

            assert!(req_line.starts_with("POST /v1/hosts/host-99/telemetry "));
            assert_eq!(
                headers.get("authorization").map(String::as_str),
                Some("Bearer hosts_tok_abc")
            );
            assert_eq!(
                headers.get("x-fleet-client-id").map(String::as_str),
                Some("mcpx_cid_1")
            );
            assert_eq!(
                headers.get("x-fleet-client-secret").map(String::as_str),
                Some("mcpx_csec_1")
            );
            let parsed_body: Value = serde_json::from_slice(&body_bytes).unwrap();
            assert_eq!(parsed_body["host_id"], "host-99");
            assert!(parsed_body["top_memory"].is_array());

            let resp_body = json!({
                "ok": true,
                "host_id": "host-99",
                "telemetry_backend": "turso_hrana",
                "captured_at": parsed_body["captured_at"],
            })
            .to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
            stream.flush().unwrap();
        });

        let agent = build_http_agent(Duration::from_secs(5));
        let auth = HostAuth {
            bearer_token: Some("hosts_tok_abc".into()),
            client_id: Some("mcpx_cid_1".into()),
            client_secret: Some("mcpx_csec_1".into()),
        };
        let snap = collect_snapshot_with_options(
            "host-99",
            "host-99",
            &CollectOptions {
                sample_ms: 25,
                ..CollectOptions::default()
            },
        );
        let resp = push_snapshot(&agent, &origin, "host-99", &auth, &snap).unwrap();
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["telemetry_backend"], "turso_hrana");
        handle.join().unwrap();
    }
}
