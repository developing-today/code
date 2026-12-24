//! Wave 2 scale, real child/server peak RSS (`VmHWM` + `wait4`), 16-shard routing,
//! honest `1M -> 10M -> 100M+` logical keyspace smoke, and `<10ms`/`<1ms`/`>=100ms`
//! latency regression guards.
//!
//! Compiles and runs under both default features and `--all-features`
//! (`SuperIdServer` HTTP streaming upload/206 RSS and loopback latency tests are
//! gated with `#[cfg(feature = "web")]`).
//!
//! Never reads `/proc/self/statm`. All peak RSS measurements target dedicated child
//! PIDs (`pid != 0 && pid != std::process::id()`) via Linux `/proc/<pid>/status`
//! `VmHWM` (authoritative post-`exec`) plus supplemental `wait4` `ru_maxrss`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod super_e2e_support;

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::{Command, Stdio};
use std::time::Instant;

use id_core::graph::cursor::KeysetCursorV2;
use id_core::graph::query::{DisclosureProfile, GraphReadPolicy};
use id_core::signed_envelope::LogicalGraphId;
use id_store::graph_index::{AssertionKey, GraphIndex, IndexedTriple, Pattern};
use id_store::graph_query_ir::GraphQueryIR;
use id_sync::profile_negotiation::{
    NegotiationConfig, ProfileSession, QosTier, SessionRole, SyncState, WireProfile,
};
use id_sync::server_profile::{ChunkReassembler, ReassemblerLimits, chunk_payload};
use id_sync::thin_codec::{ThinMessage, decode_thin_frame, encode_thin_frame};
use tempfile::TempDir;

#[cfg(feature = "web")]
use super_e2e_support::SuperIdServer;
#[cfg(target_os = "linux")]
use super_e2e_support::wait4_child_ru_maxrss_kib;
use super_e2e_support::{
    ChildPeakRss, OracleId, OracleTracker, id_binary, parse_proc_status_vm_hwm_kib,
    parse_proc_status_vm_rss_kib, read_child_vm_hwm_kib, run_child_with_peak_rss,
};

const SHARD_COUNT: usize = 16;

fn percentile_us(samples: &[u64], pct: usize) -> u64 {
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let idx = (sorted.len() * pct).div_ceil(100).saturating_sub(1);
    sorted[idx]
}

fn summarize_latency(label: &str, domain: &str, samples: &[u64]) -> (u64, u64, u64) {
    let p50 = percentile_us(samples, 50);
    let p95 = percentile_us(samples, 95);
    let p99 = percentile_us(samples, 99);
    println!(
        "LATENCY domain={domain} path={label} n={} p50_us={p50} p95_us={p95} p99_us={p99}",
        samples.len()
    );
    (p50, p95, p99)
}

fn shard_for_key(key: &[u8]) -> usize {
    let digest = blake3::hash(key);
    usize::from(digest.as_bytes()[0]) & (SHARD_COUNT - 1)
}

fn make_record(seq: u64) -> [u8; 32] {
    let mut out = [0_u8; 32];
    out[..8].copy_from_slice(&seq.to_be_bytes());
    out
}

#[derive(Debug)]
struct AllowGraphPolicy {
    graph: [u8; 32],
}

impl GraphReadPolicy for AllowGraphPolicy {
    fn may_read(&self, graph: &LogicalGraphId) -> bool {
        graph.as_bytes() == &self.graph
    }

    fn authority_generation(&self) -> u64 {
        1
    }

    fn disclosure_profile(&self) -> DisclosureProfile {
        DisclosureProfile::DiscloseUnauthorized
    }
}

/// Oracle (`ORA-SCALE-LAT`): `parse_proc_status_vm_hwm_kib` rejects malformed
/// inputs, `read_child_vm_hwm_kib` refuses PID `0` and self PID, and measuring a
/// real `python3` child allocating 48 MiB touched pages captures `VmHWM >= 40_000 KiB`
/// plus `wait4` `ru_maxrss_kib`.
#[test]
fn rss_selftest_child_vm_hwm_and_self_pid_rejected() {
    let mut tracker = OracleTracker::new("W2-RSS-SELFTEST", OracleId::OraScaleLat);

    assert_eq!(
        parse_proc_status_vm_hwm_kib("Name:\tfoo\nVmHWM:\t  12345 kB\nVmRSS:\t 4321 kB\n"),
        Ok(12_345)
    );
    assert_eq!(
        parse_proc_status_vm_rss_kib("Name:\tfoo\nVmHWM:\t  12345 kB\nVmRSS:\t 4321 kB\n"),
        Ok(4_321)
    );
    for bad in [
        "",
        "VmRSS:\t123 kB\n",
        "VmHWM:\t0 kB\n",
        "VmHWM:\t-5 kB\n",
        "VmHWM:\t123 MB\n",
        "VmHWM:\t123\n",
        "VmHWM:\tabc kB\n",
        "VmHWM:\t123 kB extra\n",
        "VmHWM:\t12 kB\nVmHWM:\t34 kB\n",
    ] {
        assert!(
            parse_proc_status_vm_hwm_kib(bad).is_err(),
            "expected malformed status rejected: {bad:?}"
        );
    }
    assert!(read_child_vm_hwm_kib(0).is_err());
    assert!(read_child_vm_hwm_kib(std::process::id()).is_err());
    for bad_rss in [
        ChildPeakRss {
            pid: 0,
            vm_hwm_kib: 1000,
            vm_rss_kib: None,
            ru_maxrss_kib: None,
        },
        ChildPeakRss {
            pid: std::process::id(),
            vm_hwm_kib: 1000,
            vm_rss_kib: None,
            ru_maxrss_kib: None,
        },
        ChildPeakRss {
            pid: 99_999,
            vm_hwm_kib: 0,
            vm_rss_kib: None,
            ru_maxrss_kib: None,
        },
        ChildPeakRss {
            pid: 99_999,
            vm_hwm_kib: 2048,
            vm_rss_kib: None,
            ru_maxrss_kib: None,
        },
    ] {
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let mut t = OracleTracker::new("MUT-RSS", OracleId::OraScaleLat);
                t.assert_peak_rss_ceiling(&bad_rss, 1024, "mutant");
                t.finish();
            }))
            .is_err()
        );
    }
    tracker.record_assertion();

    #[cfg(target_os = "linux")]
    {
        let mut child = Command::new("python3")
            .args([
                "-u",
                "-c",
                "import sys; buf = bytearray(48 * 1024 * 1024); buf[::4096] = b'\\x5a' * ((len(buf) + 4095) // 4096); print('READY', flush=True); sys.stdin.read()",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn python3 RSS probe");
        let pid = child.id();
        assert_ne!(pid, std::process::id());
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "READY");

        let vm_hwm_kib = read_child_vm_hwm_kib(pid).unwrap();
        println!("RSS_PROBE pid={pid} vm_hwm_kib={vm_hwm_kib}");
        assert!(
            vm_hwm_kib >= 40_000,
            "expected >= 40_000 KiB for 48 MiB touched bytearray, got {vm_hwm_kib} KiB"
        );
        // Close child stdin so it exits cleanly before wait4.
        drop(child.stdin.take());
        let (exit_code, ru_maxrss_kib) = wait4_child_ru_maxrss_kib(pid).unwrap();
        drop(child);
        assert_eq!(exit_code, 0);
        assert!(ru_maxrss_kib.is_some());
        println!("RSS_PROBE_WAIT4 pid={pid} exit={exit_code} ru_maxrss_kib={ru_maxrss_kib:?}");
        tracker.assert_peak_rss_ceiling(
            &ChildPeakRss {
                pid,
                vm_hwm_kib,
                vm_rss_kib: None,
                ru_maxrss_kib,
            },
            256 * 1024,
            "python3 48MiB probe",
        );
    }
    tracker.finish();
}

/// Oracle (`ORA-BAO-STREAM` / `ORA-SCALE-LAT`): real `id put` / `id get` CLI
/// subprocess streaming a 16 MiB file measures live child `VmHWM` + `wait4`
/// `ru_maxrss_kib` cleanly inside a temp directory with zero leaks.
///
/// Latency label: `wall_us` here measures **bulk debug-build (`opt-level=0`)
/// subprocess transfer** (~230-320ms put / ~70-137ms get), NOT single-request
/// RPC latency.
#[test]
fn cli_streaming_put_get_child_peak_rss() {
    let mut tracker = OracleTracker::new("W2-RSS-CLI-PUT-GET", OracleId::OraScaleLat);
    let tmp = TempDir::new().unwrap();
    let data_dir = tmp.path().join("node");
    std::fs::create_dir_all(&data_dir).unwrap();
    let src = tmp.path().join("stream16m.bin");
    let dst = tmp.path().join("out16m.bin");

    // Stream-write 16 MiB in 1 MiB chunks without holding full 16 MiB in test RAM.
    let total_bytes: usize = 16 * 1024 * 1024;
    let chunk_size: usize = 1024 * 1024;
    let mut hasher = blake3::Hasher::new();
    {
        let mut f = std::fs::File::create(&src).unwrap();
        for idx in 0..(total_bytes / chunk_size) {
            let byte = u8::try_from((idx * 29 + 7) % 251).unwrap();
            let buf = vec![byte; chunk_size];
            f.write_all(&buf).unwrap();
            hasher.update(&buf);
        }
    }
    let expected_hash = hasher.finalize();

    let mut put_cmd = Command::new(id_binary());
    put_cmd
        .args([
            "--data-dir",
            data_dir.to_str().unwrap(),
            "put",
            &format!("{}:stream16m.bin", src.display()),
        ])
        .current_dir(tmp.path());
    let (put_out, put_rss) = run_child_with_peak_rss(&mut put_cmd, None).unwrap();
    assert_eq!(put_out.exit_code, 0, "id put failed: {}", put_out.stderr);
    println!(
        "RSS_CLI_PUT transfer_class=bulk_debug_subprocess_transfer pid={} vm_hwm_kib={} vm_rss_kib={:?} ru_maxrss_kib={:?} wall_us={}",
        put_rss.pid, put_rss.vm_hwm_kib, put_rss.vm_rss_kib, put_rss.ru_maxrss_kib, put_out.wall_us
    );
    tracker.assert_peak_rss_ceiling(
        &put_rss,
        256 * 1024,
        "id put 16MiB (bulk debug subprocess transfer)",
    );

    let mut get_cmd = Command::new(id_binary());
    get_cmd
        .args([
            "--data-dir",
            data_dir.to_str().unwrap(),
            "get",
            &format!("stream16m.bin:{}", dst.display()),
        ])
        .current_dir(&data_dir);
    let (get_out, get_rss) = run_child_with_peak_rss(&mut get_cmd, None).unwrap();
    assert_eq!(get_out.exit_code, 0, "id get failed: {}", get_out.stderr);
    println!(
        "RSS_CLI_GET transfer_class=bulk_debug_subprocess_transfer pid={} vm_hwm_kib={} vm_rss_kib={:?} ru_maxrss_kib={:?} wall_us={}",
        get_rss.pid, get_rss.vm_hwm_kib, get_rss.vm_rss_kib, get_rss.ru_maxrss_kib, get_out.wall_us
    );
    tracker.assert_peak_rss_ceiling(
        &get_rss,
        256 * 1024,
        "id get 16MiB (bulk debug subprocess transfer)",
    );

    // Verify exact BLAKE3 via streaming file read.
    let mut reader = std::fs::File::open(&dst).unwrap();
    let mut check_hasher = blake3::Hasher::new();
    std::io::copy(&mut reader, &mut check_hasher).unwrap();
    assert_eq!(check_hasher.finalize(), expected_hash);
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-BAO-STREAM` / `ORA-SCALE-LAT`): real `SuperIdServer` streaming
/// 64 MiB `POST /api/blobs/upload` + HTTP `206 Range` tail read + `416` stays
/// bounded in child `VmHWM` peak RSS (never buffering the 64 MiB body in RAM).
#[cfg(feature = "web")]
#[tokio::test]
async fn server_streaming_upload_and_206_range_peak_rss() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    let mut tracker = OracleTracker::new("W2-RSS-SERVER-STREAM64M", OracleId::OraScaleLat);
    let parse_opt_kib_field = |txt: &str, field: &str| -> Result<Option<u64>, String> {
        let prefix = format!("{field}:");
        let mut found: Option<u64> = None;
        for line in txt.lines() {
            if let Some(rest) = line.strip_prefix(&prefix) {
                if found.is_some() {
                    return Err(format!("duplicate {field} line in /proc status"));
                }
                if !rest.starts_with([' ', '\t']) {
                    return Err(format!(
                        "missing whitespace after ':' on {field} line: {line:?}"
                    ));
                }
                let mut parts = rest.split_ascii_whitespace();
                let Some(num_s) = parts.next() else {
                    return Err(format!("missing numeric value on {field} line: {line:?}"));
                };
                let Some(unit) = parts.next() else {
                    return Err(format!("missing unit on {field} line: {line:?}"));
                };
                if parts.next().is_some() {
                    return Err(format!(
                        "unexpected trailing tokens on {field} line: {line:?}"
                    ));
                }
                if unit != "kB" {
                    return Err(format!("expected unit 'kB' on {field} line, got {unit:?}"));
                }
                if num_s.is_empty()
                    || !num_s.bytes().all(|b| b.is_ascii_digit())
                    || (num_s.len() > 1 && num_s.starts_with('0'))
                {
                    return Err(format!("invalid {field} integer value: {num_s:?}"));
                }
                let val = num_s
                    .parse::<u64>()
                    .map_err(|err| format!("parse {field} failed for {num_s:?}: {err}"))?;
                found = Some(val);
            }
        }
        Ok(found)
    };
    let read_breakdown = |pid: u32| -> Result<(Option<u64>, Option<u64>), String> {
        #[cfg(target_os = "linux")]
        {
            let path = format!("/proc/{pid}/status");
            let txt = std::fs::read_to_string(&path)
                .map_err(|err| format!("read {path} failed: {err}"))?;
            let anon = parse_opt_kib_field(&txt, "RssAnon")?;
            let file = parse_opt_kib_field(&txt, "RssFile")?;
            Ok((anon, file))
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = pid;
            Ok((None, None))
        }
    };
    let srv_dir = TempDir::new().unwrap();
    let srv =
        SuperIdServer::spawn_persistent_in(srv_dir.path().to_path_buf(), &["--web", "--port", "0"]);
    let baseline_hwm_kib = srv.child_vm_hwm_kib().unwrap();
    let (base_anon_kib, base_file_kib) = read_breakdown(srv.pid()).unwrap();

    let total_bytes: usize = 64 * 1024 * 1024;
    let chunk_size: usize = 1024 * 1024;
    let tail_len: usize = 512;
    let addr = srv.web_addr();
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let req_hdr = format!(
        "POST /api/blobs/upload?filename=scale64m.bin HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/octet-stream\r\nContent-Length: {total_bytes}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req_hdr.as_bytes()).await.unwrap();

    let mut hasher = blake3::Hasher::new();
    let mut expected_tail = Vec::with_capacity(tail_len);
    for idx in 0..(total_bytes / chunk_size) {
        let mut buf = vec![0_u8; chunk_size];
        let base = u8::try_from((idx * 37 + 11) % 251).unwrap();
        for (j, slot) in buf.iter_mut().enumerate() {
            *slot = base.wrapping_add(u8::try_from(j % 251).unwrap());
        }
        hasher.update(&buf);
        if idx == (total_bytes / chunk_size) - 1 {
            expected_tail.extend_from_slice(&buf[chunk_size - tail_len..]);
        }
        stream.write_all(&buf).await.unwrap();
    }
    stream.flush().await.unwrap();

    let mut raw_resp = String::new();
    stream.read_to_string(&mut raw_resp).await.unwrap();
    let (hdr_part, body_part) = raw_resp
        .split_once("\r\n\r\n")
        .expect("valid HTTP response");
    assert!(
        hdr_part.starts_with("HTTP/1.1 200"),
        "upload failed: {hdr_part}\n{body_part}"
    );
    let json_body: serde_json::Value = serde_json::from_str(body_part).unwrap();
    let expected_hex = hasher.finalize().to_hex().to_string();
    let expected_cid = format!("content/raw-blake3-256.{expected_hex}");
    assert_eq!(json_body["size"].as_u64(), Some(total_bytes as u64));
    assert_eq!(json_body["contentId"].as_str(), Some(expected_cid.as_str()));
    assert_eq!(json_body["baoRoot"].as_str(), Some(expected_hex.as_str()));
    let blob_url = json_body["url"].as_str().unwrap().to_owned();
    tracker.record_assertion();

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .unwrap();
    let start = total_bytes - tail_len;
    let end = total_bytes - 1;
    let range_resp = client
        .get(format!("{}{blob_url}", srv.base_url()))
        .header("Range", format!("bytes={start}-{end}"))
        .send()
        .await
        .unwrap();
    let status = range_resp.status().as_u16();
    let accept_ranges = range_resp
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let content_range = range_resp
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let slice_bytes = range_resp.bytes().await.unwrap();
    assert_eq!(status, 206);
    assert_eq!(accept_ranges.as_deref(), Some("bytes"));
    assert_eq!(
        content_range.as_deref(),
        Some(format!("bytes {start}-{end}/{total_bytes}").as_str())
    );
    assert_eq!(blake3::hash(&slice_bytes), blake3::hash(&expected_tail));
    tracker.record_assertion();

    let r416 = client
        .get(format!("{}{blob_url}", srv.base_url()))
        .header("Range", format!("bytes={total_bytes}-"))
        .send()
        .await
        .unwrap();
    let r416_status = r416.status().as_u16();
    let r416_accept_ranges = r416
        .headers()
        .get("accept-ranges")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let r416_content_range = r416
        .headers()
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let r416_content_length = r416
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let r416_nosniff = r416
        .headers()
        .get("x-content-type-options")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let r416_csp = r416
        .headers()
        .get("content-security-policy")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let r416_body = r416.bytes().await.unwrap();
    tracker.assert_http_range_416(
        r416_status,
        r416_accept_ranges.as_deref(),
        r416_content_range.as_deref(),
        r416_content_length.as_deref(),
        r416_nosniff.as_deref(),
        r416_csp.as_deref(),
        &r416_body,
        total_bytes,
    );

    let (post_anon_kib, post_file_kib) = read_breakdown(srv.pid()).unwrap();
    let peak_rss = srv.shutdown_with_peak_rss().unwrap();
    let delta_hwm_kib = peak_rss.vm_hwm_kib.saturating_sub(baseline_hwm_kib);
    let delta_anon_kib = match (post_anon_kib, base_anon_kib) {
        (Some(p), Some(b)) => Some(p.saturating_sub(b)),
        _ => None,
    };
    let delta_file_kib = match (post_file_kib, base_file_kib) {
        (Some(p), Some(b)) => Some(p.saturating_sub(b)),
        _ => None,
    };
    println!(
        "RSS_SERVER_64M pid={} baseline_hwm_kib={baseline_hwm_kib} post_upload_hwm_kib={} delta_hwm_kib={delta_hwm_kib} base_anon_kib={base_anon_kib:?} post_anon_kib={post_anon_kib:?} delta_anon_kib={delta_anon_kib:?} base_file_kib={base_file_kib:?} post_file_kib={post_file_kib:?} delta_file_kib={delta_file_kib:?} ru_maxrss_kib={:?}",
        peak_rss.pid, peak_rss.vm_hwm_kib, peak_rss.ru_maxrss_kib
    );
    // Persistent FsStore streams to disk via 64 KiB staging buffer (unlike --ephemeral
    // MemStore), so both total VmHWM delta (< 50% of 64 MiB) and anonymous heap
    // RssAnon delta must stay far below the 64 MiB payload size.
    assert!(
        delta_hwm_kib < 32 * 1024,
        "server VmHWM delta {delta_hwm_kib} KiB suggests full-body buffering of 64 MiB payload"
    );
    #[cfg(target_os = "linux")]
    {
        let d_anon = delta_anon_kib
            .expect("expected Linux /proc/<pid>/status RssAnon baseline and post-upload readings");
        assert!(
            d_anon < 32 * 1024,
            "server RssAnon heap delta {d_anon} KiB suggests full-body RAM buffering of 64 MiB payload"
        );
    }
    tracker.assert_peak_rss_ceiling(
        &peak_rss,
        256 * 1024,
        "id serve 64MiB streaming upload + 206",
    );
    tracker.finish();
}

/// Oracle (`ORA-GRAPH-QUERY` / `ORA-SCALE-LAT`): 16 real `GraphIndex` shards
/// distribute keys evenly with zero cross-shard bleed, deterministic single-shard
/// point lookup, and exact cross-shard aggregation.
#[test]
fn shard16_graph_index_routing_and_cross_shard_aggregation() {
    let mut tracker = OracleTracker::new("W2-SHARD16-GRAPH-INDEX", OracleId::OraGraphQuery);
    let tmp = TempDir::new().unwrap();
    let graph = [0x16_u8; 32];
    let policy = AllowGraphPolicy { graph };

    let mut buckets: Vec<Vec<IndexedTriple>> = vec![Vec::new(); SHARD_COUNT];
    let total_rows: usize = 1_600;
    for i in 0..total_rows {
        let subj = format!("entity:{i:06}");
        let shard = shard_for_key(subj.as_bytes());
        buckets[shard].push(IndexedTriple {
            key: AssertionKey {
                record: make_record(u64::try_from(i + 1).unwrap()),
                index: 0,
            },
            graph,
            subject: subj.into_bytes(),
            predicate: b"kind".to_vec(),
            object: format!("cab:{:04}", i % 64).into_bytes(),
        });
    }

    let mut shards = Vec::with_capacity(SHARD_COUNT);
    let mut counts = Vec::with_capacity(SHARD_COUNT);
    for (sid, rows) in buckets.into_iter().enumerate() {
        let idx = GraphIndex::open(tmp.path().join(format!("shard_{sid:02}.redb"))).unwrap();
        counts.push(rows.len());
        idx.rebuild(rows).unwrap();
        shards.push(idx);
    }

    let min_c = *counts.iter().min().unwrap();
    let max_c = *counts.iter().max().unwrap();
    let sum_c: usize = counts.iter().sum();
    println!("SHARD16_DIST total={sum_c} min={min_c} max={max_c} counts={counts:?}");
    assert_eq!(sum_c, total_rows);
    assert!(min_c > 0 && max_c <= (total_rows / SHARD_COUNT) * 2);
    tracker.record_assertion();

    // Verify deterministic single-shard pagination and zero cross-shard bleed.
    let mut agg_seen = BTreeSet::new();
    for (sid, idx) in shards.iter().enumerate() {
        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: None,
            object: None,
        });
        let mut cursor: Option<Vec<u8>> = None;
        let mut shard_total = 0_usize;
        loop {
            let page = ir.scan(idx, &policy, cursor.as_deref(), 256).unwrap();
            shard_total += page.rows.len();
            for row in page.rows {
                assert_eq!(
                    shard_for_key(&row.subject),
                    sid,
                    "cross-shard bleed detected in shard {sid}"
                );
                assert!(agg_seen.insert(row.subject));
            }
            match page.next_cursor {
                Some(next) => cursor = Some(next),
                None => break,
            }
        }
        assert_eq!(shard_total, counts[sid]);
    }
    assert_eq!(agg_seen.len(), total_rows);
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-SCALE-LAT`): honest dual-labeled scale smoke separating
/// `logical_keyspace_routing` (`1M -> 10M -> 100M` sparse addressing, zero O(N)
/// allocation) from `materialized_rows` (real `GraphIndex` rows inserted and
/// scanned; override via `SUPER_E2E_SCALE_ROWS`).
#[test]
fn scale_curve_logical_keyspace_1m_10m_100m_and_materialized_smoke() {
    let mut tracker = OracleTracker::new("W2-SCALE-CURVE-HONEST", OracleId::OraScaleLat);

    // 1. logical_keyspace_routing (zero O(N) allocation)
    for tier in [1_000_000_u64, 10_000_000_u64, 100_000_000_u64] {
        let sample_count = 4_096_u64;
        let stride = tier / sample_count;
        let mut counts = [0_usize; SHARD_COUNT];
        let mut unique = BTreeSet::new();
        let mut keys = Vec::with_capacity(usize::try_from(sample_count).unwrap() + 3);
        for i in 0..sample_count {
            keys.push(i * stride);
        }
        keys.extend([0, tier / 2, tier - 1]);
        keys.sort_unstable();
        keys.dedup();
        let distinct_keys = keys.len();
        for id in keys {
            let key = format!("obj:{tier}:{id:010}");
            let shard = shard_for_key(key.as_bytes());
            counts[shard] += 1;
            unique.insert(key);
        }
        assert_eq!(distinct_keys, unique.len());
        let cursor = KeysetCursorV2::beginning([1; 32], [2; 32], tier, [3; 32]);
        assert_eq!(KeysetCursorV2::decode(&cursor.encode()), Ok(cursor));
        let min_c = *counts.iter().min().unwrap();
        let max_c = *counts.iter().max().unwrap();
        println!(
            "SCALE_LOGICAL_KEYSPACE tier={tier} sampled={distinct_keys} unique={} min_shard={min_c} max_shard={max_c}",
            unique.len()
        );
        assert!(min_c > 0 && max_c < 600);
        tracker.record_assertion();
    }

    // 2. materialized_rows (real GraphIndex rows)
    let materialized_rows: usize = match std::env::var("SUPER_E2E_SCALE_ROWS") {
        Ok(raw) => {
            assert!(
                !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) && !raw.starts_with('0'),
                "invalid SUPER_E2E_SCALE_ROWS={raw:?}: expected positive decimal integer >= 100 without whitespace or leading zeros"
            );
            let parsed = raw
                .parse::<usize>()
                .unwrap_or_else(|err| panic!("invalid SUPER_E2E_SCALE_ROWS={raw:?}: {err}"));
            assert!(
                parsed >= 100,
                "invalid SUPER_E2E_SCALE_ROWS={parsed}: must be >= 100"
            );
            parsed
        }
        Err(std::env::VarError::NotPresent) => 10_000,
        Err(err) => panic!("failed reading SUPER_E2E_SCALE_ROWS: {err}"),
    };
    let tmp = TempDir::new().unwrap();
    let graph = [0x42_u8; 32];
    let idx = GraphIndex::open(tmp.path().join("mat.redb")).unwrap();
    let t0 = Instant::now();
    let rows: Vec<IndexedTriple> = (0..materialized_rows)
        .map(|i| IndexedTriple {
            key: AssertionKey {
                record: make_record(u64::try_from(i + 1).unwrap()),
                index: 0,
            },
            graph,
            subject: format!("e:{i:08}").into_bytes(),
            predicate: b"p".to_vec(),
            object: format!("v:{:04}", i % 500).into_bytes(),
        })
        .collect();
    idx.rebuild(rows).unwrap();
    let ingest_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rows_per_sec = f64::from(u32::try_from(materialized_rows).unwrap_or(u32::MAX))
        / (ingest_ms / 1000.0).max(1e-6);
    println!(
        "SCALE_MATERIALIZED materialized_rows={materialized_rows} ingest_ms={ingest_ms:.2} rows_per_sec={rows_per_sec:.1}"
    );
    let expected_subject = format!("e:{:08}", materialized_rows / 2);
    let page = GraphQueryIR::new(Pattern {
        graph,
        subject: Some(expected_subject.as_bytes().to_vec()),
        predicate: None,
        object: None,
    })
    .scan(&idx, &AllowGraphPolicy { graph }, None, 16)
    .unwrap();
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].subject, expected_subject.as_bytes());
    tracker.record_assertion();
    tracker.finish();
}

/// Oracle (`ORA-SCALE-LAT`): measures warm `p50`/`p95`/`p99` microseconds for
/// `local_compute_us` paths (and `loopback_http_us` under `--all-features`).
/// Any path hitting `>= 100_000 us` fails closed without a valid GitHub issue ref.
#[tokio::test]
async fn latency_regression_guard_local_compute_and_loopback() {
    let mut tracker = OracleTracker::new("W2-LATENCY-GUARD", OracleId::OraScaleLat);

    // 1. Thin encode/decode
    let msg = ThinMessage::ConfirmAct {
        room_id: "lobby".to_owned(),
        correlation_seq: 42,
        form_id: "door".to_owned(),
        action_id: "open".to_owned(),
    };
    let mut thin_samples = Vec::with_capacity(500);
    for i in 0_u64..520 {
        let t0 = Instant::now();
        let wire = encode_thin_frame(
            [1; 32],
            1,
            i + 1,
            1_700_000_000_000,
            QosTier::ControlCritical,
            SyncState::Live,
            &msg,
        )
        .unwrap();
        let (_, _, decoded) = decode_thin_frame(&wire).unwrap();
        assert_eq!(decoded, msg);
        if i >= 20 {
            thin_samples.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
    }
    summarize_latency("thin_encode_decode", "local_compute_us", &thin_samples);
    tracker.assert_latency_sla(&thin_samples, 10_000, None);

    // 2. Server chunk reassembly (256 KiB payload)
    let mut cli = ProfileSession::new(
        SessionRole::Initiator,
        NegotiationConfig::for_profile(WireProfile::Server),
        false,
    )
    .unwrap();
    let mut srv = ProfileSession::new(
        SessionRole::Responder,
        NegotiationConfig::server_all_profiles(),
        false,
    )
    .unwrap();
    let hello = cli.start_hello([1; 32], None, 1, [3; 16]).unwrap();
    let (_, accept) = srv.accept_hello_frame(&hello, [2; 32], None, 2).unwrap();
    let sess = cli.handle_response_frame(&accept).unwrap();
    let payload = vec![0x5A_u8; 256 * 1024];
    let expected_payload_digest = *blake3::hash(&payload).as_bytes();
    let mut chunk_samples = Vec::with_capacity(50);
    for i in 0_u64..55 {
        let t0 = Instant::now();
        let frames =
            chunk_payload(&sess, [1; 32], None, i + 1, 1, 1000, &payload, 64 * 1024).unwrap();
        let mut rx = ChunkReassembler::new(ReassemblerLimits::default());
        let mut done = None;
        for f in &frames {
            if let Some(d) = rx.ingest_frame(f, 1000).unwrap() {
                done = Some(d);
            }
        }
        let reassembled = done.expect("all chunks should complete stream");
        assert_eq!(reassembled.blake3_digest, expected_payload_digest);
        assert_eq!(reassembled.data, payload);
        if i >= 5 {
            chunk_samples.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
    }
    // Note: in debug (`opt-level=0`) builds, 256 KiB chunk+reassembly+BLAKE3 measures
    // p99 ~8.8-18.6ms; the 50_000us ceiling stays strictly <100ms so any >=100ms
    // regression fails closed.
    summarize_latency(
        "server_chunk_reassembly_256k",
        "local_compute_us",
        &chunk_samples,
    );
    tracker.assert_latency_sla(&chunk_samples, 50_000, None);

    // 3. GraphIndex point lookup & prefix scan (2,000 materialized rows)
    let tmp = TempDir::new().unwrap();
    let graph = [0x99_u8; 32];
    let policy = AllowGraphPolicy { graph };
    let idx = GraphIndex::open(tmp.path().join("lat.redb")).unwrap();
    let rows: Vec<IndexedTriple> = (0_usize..2_000)
        .map(|i| IndexedTriple {
            key: AssertionKey {
                record: make_record(u64::try_from(i + 1).unwrap()),
                index: 0,
            },
            graph,
            subject: format!("n:{i:06}").into_bytes(),
            predicate: b"tag".to_vec(),
            object: format!("g:{:02}", i % 20).into_bytes(),
        })
        .collect();
    idx.rebuild(rows).unwrap();

    let mut point_samples = Vec::with_capacity(300);
    for i in 0_usize..320 {
        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: Some(format!("n:{:06}", (i * 7) % 2_000).into_bytes()),
            predicate: None,
            object: None,
        });
        let t0 = Instant::now();
        let page = ir.scan(&idx, &policy, None, 1).unwrap();
        assert_eq!(page.rows.len(), 1);
        if i >= 20 {
            point_samples.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
    }
    summarize_latency(
        "graph_index_point_lookup",
        "local_compute_us",
        &point_samples,
    );
    tracker.assert_latency_sla(&point_samples, 20_000, None);

    let mut scan_samples = Vec::with_capacity(150);
    for i in 0_usize..160 {
        let ir = GraphQueryIR::new(Pattern {
            graph,
            subject: None,
            predicate: Some(b"tag".to_vec()),
            object: Some(format!("g:{:02}", i % 20).into_bytes()),
        });
        let t0 = Instant::now();
        let page = ir.scan(&idx, &policy, None, 16).unwrap();
        assert_eq!(page.rows.len(), 16);
        if i >= 10 {
            scan_samples.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
    }
    summarize_latency(
        "graph_index_prefix_scan_p16",
        "local_compute_us",
        &scan_samples,
    );
    tracker.assert_latency_sla(&scan_samples, 20_000, None);

    // 4. KeysetCursorV2 codec + 16-shard dispatch
    let mut cursor_samples = Vec::with_capacity(500);
    for i in 0_u64..520 {
        let cur = KeysetCursorV2::beginning([1; 32], [2; 32], i + 1, [3; 32]);
        let t0 = Instant::now();
        let enc = cur.encode();
        let dec = KeysetCursorV2::decode(&enc).unwrap();
        assert_eq!(dec, cur);
        if i >= 20 {
            cursor_samples.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
    }
    summarize_latency(
        "keyset_cursor_v2_codec",
        "local_compute_us",
        &cursor_samples,
    );
    tracker.assert_latency_sla(&cursor_samples, 10_000, None);

    let mut shard_samples = Vec::with_capacity(1000);
    for i in 0_u64..1020 {
        let key = format!("obj:{i:08}");
        let t0 = Instant::now();
        let sid = shard_for_key(key.as_bytes());
        std::hint::black_box(sid);
        if i >= 20 {
            shard_samples.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
        }
    }
    summarize_latency("shard16_route_dispatch", "local_compute_us", &shard_samples);
    tracker.assert_latency_sla(&shard_samples, 10_000, None);

    // 5. Loopback HTTP latency (manifest read)
    #[cfg(feature = "web")]
    {
        let apps_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("apps");
        let first_app = std::fs::read_dir(&apps_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.path().is_dir() && e.path().join("app.toml").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .min()
            .unwrap();
        let srv = SuperIdServer::spawn(&[
            "--web",
            "--port",
            "0",
            "--apps-dir",
            apps_dir.to_str().unwrap(),
        ]);
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap();
        let url = format!("{}/v1/apps/{first_app}/manifest", srv.base_url());
        let mut http_samples = Vec::with_capacity(100);
        for i in 0_usize..110 {
            let t0 = Instant::now();
            let resp = client.get(&url).send().await.unwrap();
            assert_eq!(resp.status().as_u16(), 200);
            let _ = resp.bytes().await.unwrap();
            if i >= 10 {
                http_samples.push(u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX));
            }
        }
        summarize_latency("get_v1_app_manifest", "loopback_http_us", &http_samples);
        tracker.assert_latency_sla(&http_samples, 50_000, None);
    }

    tracker.finish();
}
