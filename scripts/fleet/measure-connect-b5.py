#!/usr/bin/env python3
"""B5 (#15423) remote-only latency probe. CLI: no arguments, or --help.

argparse rejects all other arguments before subprocesses or writes. Run only
inside a dispatched GitHub Actions job with laptop-tier provisioning enabled.
Oracle: successful no-op calls return the exact marker and announce their tier;
failed calls are observations, never successful-call latency measurements.
"""

import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import time


def main():
    argparse.ArgumentParser(description=__doc__, allow_abbrev=False).parse_args()
    if os.environ.get("GITHUB_ACTIONS") != "true":
        raise SystemExit("measurement requires a dispatched GitHub Actions job")
    marker = "fleet-b5-noop-ok"
    forms = {"t1": "commander", "t2": "http", "t3": "ssh"}
    samples = []
    for tier, form in forms.items():
        # First-call latency is process-cold, not proof of a cold server/cache.
        for phase, count in (("first", 1), ("warm", 5), ("batch", 10)):
            for index in range(count):
                argv = ["fleet", form, "exec", "--timeout", "15"]
                if tier == "t2":
                    argv += ["--grace", "0"]
                # NixOS has /bin/sh, not /bin/echo; resolve echo via PATH.
                argv += ["--", "echo", marker]
                start = time.perf_counter_ns()
                failure_kind = None
                outer_timeout = False
                try:
                    result = subprocess.run(
                        argv,
                        stdin=subprocess.DEVNULL,
                        capture_output=True,
                        text=True,
                        timeout=120,
                        check=False,
                    )
                    exit_code = result.returncode
                    stdout, stderr = result.stdout, result.stderr
                except subprocess.TimeoutExpired as error:
                    outer_timeout = True
                    failure_kind = "outer_deadline"
                    exit_code = 124
                    stdout = (error.stdout or b"").decode(errors="replace")
                    stderr = (error.stderr or b"").decode(errors="replace")
                except OSError as error:
                    exit_code, stdout, stderr = 127, "", ""
                    failure_kind = f"launch_errno_{error.errno}"
                elapsed = (time.perf_counter_ns() - start) / 1_000_000
                # T1's MCP line framing may append an extra terminal newline
                # (commander.rs parse_read_chunk). Reject any other payload;
                # normalize only trailing CR/LF, never arbitrary whitespace.
                exact_marker = stdout.endswith("\n") and stdout.rstrip("\r\n") == marker
                announced = f"fleet: form T{tier[1]} {form}" in stderr
                ok = exit_code == 0 and exact_marker and announced
                if not ok and failure_kind is None:
                    # Allowlisted categories, never raw errors or credentials.
                    failure_kind = "command_or_oracle_failure"
                    for needle, category in (
                        ("unresolved", "credential_unresolved"),
                        ("token file", "token_file_unavailable"),
                        ("HTTPS_PROXY is not set", "proxy_env_missing"),
                        ("Connection refused", "connection_refused"),
                        ("timed out", "transport_timeout"),
                    ):
                        if needle in stderr:
                            failure_kind = category
                            break
                row = {
                    "tier": tier,
                    "phase": phase,
                    "index": index,
                    "elapsed_ms": round(elapsed, 3),
                    "exit_code": exit_code,
                    "failure_kind": failure_kind,
                    "outer_timeout": outer_timeout,
                    "stdout_bytes": len(stdout.encode()),
                    "stderr_bytes": len(stderr.encode()),
                    "marker_seen": exact_marker,
                    "form_announced": announced,
                    "ok": ok,
                }
                samples.append(row)
                print(json.dumps(row), flush=True)
    summaries = {}
    for tier in forms:
        summaries[tier] = {}
        for phase in ("first", "warm", "batch"):
            rows = [r for r in samples if r["tier"] == tier and r["phase"] == phase]
            good = [r["elapsed_ms"] for r in rows if r["ok"]]
            summaries[tier][phase] = {
                "successes": len(good),
                "calls": len(rows),
                "attempt_total_ms": round(sum(r["elapsed_ms"] for r in rows), 3),
                "successful_min_ms": min(good) if good else None,
                "successful_median_ms": statistics.median(good) if good else None,
                "successful_max_ms": max(good) if good else None,
            }
    checks = {
        "b5_t1_latency": all(
            r["ok"] and r["form_announced"] for r in samples if r["tier"] == "t1"
        ),
        "b5_all_tiers_batch": all(
            r["ok"] and r["form_announced"] for r in samples if r["phase"] == "batch"
        ),
    }
    report = {
        "run_url": f"https://github.com/{os.environ['GITHUB_REPOSITORY']}/actions/runs/{os.environ['GITHUB_RUN_ID']}",
        "oracle": "exit 0 + exact marker with terminal CR/LF normalization + tier announced; failed latency excluded",
        "samples": samples,
        "summary": summaries,
        "checks": checks,
    }
    output = Path(os.environ.get("FLEET_OUTPUT_DIR", "target/fleet-output"))
    output.mkdir(parents=True, exist_ok=True)
    (output / "b5-connect-measurements.json").write_text(
        json.dumps(report, indent=2) + "\n"
    )
    print(json.dumps({"summary": summaries, "checks": checks}), flush=True)
    return 0 if all(checks.values()) else 1


if __name__ == "__main__":
    raise SystemExit(main())
