#!/usr/bin/env python3
"""Validate VM benchmark results and check repeated-p95 regressions (#31724).

Operator script argument contract (#3352):
  Every argument is declared below and parsed strictly BEFORE opening files.
  Unknown flags, stray positionals, duplicate flags, `--opt=value` forms,
  valueless options, and missing required options exit 2 naming the offending
  argument.

Usage:
  check_regression.py --results PATH --baseline PATH --thresholds PATH [--strict-budgets] [--help]

Exit codes:
  0  Valid schema, privacy clean, deterministic, no repeated-p95 regression
     (physical-pending targets are reported as PHYSICAL-PENDING, never failed)
  1  Validation failure, privacy violation, determinism mismatch, silent tick
     skip, budget exceeded, or repeated-p95 regression (>10% across consecutive
     samples exceeding minAbsoluteDeltaMs)
  2  CLI usage error
"""

from __future__ import annotations

import json
import math
import re
import sys
from pathlib import Path
from typing import Any

SHA256_RE = re.compile(r"^sha256:[0-9a-f]{64}$")
ISO_UTC_RE = re.compile(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]+)?Z$")

VALID_TIERS = frozenset({
    "browser-wasm",
    "wasmtime-aot",
    "wasmtime-interp",
    "wasmi",
    "native",
    "tui",
    "android-webview",
})
VALID_ISOLATIONS = frozenset({"isolated", "emulated", "physical"})
VALID_LOCALITIES = frozenset({"local", "remote-hosted", "offline", "native"})
VALID_SUPPORT_MODES = frozenset({"full", "degraded"})
VALID_REMOTE_STATES = frozenset({"measured", "unknown"})
VALID_BUDGET_CLASSES = frozenset({"60hz", "30hz", "turn"})
VALID_STATUSES = frozenset({
    "ok",
    "budget-exceeded",
    "physical-pending",
    "unsupported-runtime",
    "quota-refused",
})

FORBIDDEN_PRIVACY_KEYS = frozenset({
    "rombytes",
    "romcontents",
    "inputtranscript",
    "savepayload",
    "privatesave",
    "apikey",
    "accesstoken",
    "token",
    "secret",
    "password",
    "username",
    "userid",
    "email",
    "replaydata",
    "privatekey",
    "sessiontoken",
    "authheader",
    "__proto__",
    "constructor",
    "prototype",
})

TOP_LEVEL_KEYS = frozenset({
    "schema",
    "schemaVersion",
    "workload",
    "target",
    "environment",
    "timings",
    "remotePhases",
    "budget",
    "repetitions",
    "p95SamplesMs",
    "privacy",
    "status",
})

OPTIONAL_TOP_LEVEL_KEYS = frozenset({"hostSensors"})

HOST_SENSORS_KEYS = frozenset({
    "cpuTempC",
    "batteryDischargeW",
    "thermalStatus",
})

VALID_THERMAL_STATUSES = frozenset({
    "none",
    "light",
    "moderate",
    "severe",
    "critical",
    "emergency",
    "shutdown",
})

SUITE_KEYS = frozenset({
    "schema",
    "schemaVersion",
    "generatedAtUtc",
    "results",
    "physicalPending",
})

PENDING_KEYS = frozenset({
    "targetId",
    "tier",
    "isolation",
    "status",
    "reason",
    "measured",
})

WORKLOAD_KEYS = frozenset({
    "id",
    "systemId",
    "profileId",
    "fixtureDigest",
    "seed",
    "inputStreamHash",
    "expectedFinalDigest",
    "actualFinalDigest",
    "frameCount",
    "ticksExecuted",
    "ticksSkipped",
})

TARGET_KEYS = frozenset({
    "tier",
    "isolation",
    "locality",
    "runtimeName",
    "runtimeVersion",
    "buildId",
    "guestHash",
    "supportedMode",
    "degradedReason",
})

ENV_KEYS = frozenset({
    "hardwareModel",
    "cpuCount",
    "memoryBytes",
    "osKernel",
    "runnerVersion",
    "gitRevision",
    "startTimeUtc",
})

TIMINGS_KEYS = frozenset({
    "coldLaunchMs",
    "validateMs",
    "compileMs",
    "warmFrameP50Ms",
    "warmFrameP95Ms",
    "warmFrameP99Ms",
    "warmFrameMaxMs",
    "guestMs",
    "guestP95Ms",
    "abiMs",
    "renderMs",
    "snapshotMs",
    "restoreMs",
    "inputToVisibleMs",
    "audioUnderruns",
    "frameDeadlineMisses",
    "peakMemoryBytes",
    "fuelUsed",
    "fuelLimit",
    "artifactBytes",
    "firstPlayableMs",
    "cpuWallRatio",
})

REMOTE_KEYS = frozenset({
    "state",
    "workerMs",
    "doMs",
    "d1Ms",
    "queueMs",
    "networkMs",
    "wallEqualsCpuClaimed",
})

REMOTE_PHASE_FIELDS = ("workerMs", "doMs", "d1Ms", "queueMs", "networkMs")

BUDGET_KEYS = frozenset({
    "budgetClass",
    "targetFrameMs",
    "maxGuestP95Ms",
    "maxActionLatencyMs",
    "passed",
    "noSilentTickSkip",
    "reasons",
})

PRIVACY_KEYS = frozenset({"sanitized", "strippedFieldCount"})

FLOAT_TIMING_FIELDS = (
    "coldLaunchMs",
    "validateMs",
    "compileMs",
    "warmFrameP50Ms",
    "warmFrameP95Ms",
    "warmFrameP99Ms",
    "warmFrameMaxMs",
    "guestMs",
    "guestP95Ms",
    "abiMs",
    "renderMs",
    "snapshotMs",
    "restoreMs",
    "inputToVisibleMs",
    "firstPlayableMs",
)

INT_TIMING_FIELDS = (
    "audioUnderruns",
    "frameDeadlineMisses",
    "peakMemoryBytes",
    "fuelUsed",
    "fuelLimit",
    "artifactBytes",
)


class UsageError(ValueError):
    pass


class ValidationError(ValueError):
    pass


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValidationError(message)


def is_strict_int(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool)


def is_strict_number(value: Any) -> bool:
    return isinstance(value, (int, float)) and not isinstance(value, bool) and math.isfinite(value)


def normalize_privacy_key(key: str) -> str:
    return re.sub(r"[^a-zA-Z0-9]", "", key).lower()


def check_exact_keys(obj: Any, expected: frozenset[str], label: str) -> None:
    require(isinstance(obj, dict), f"{label} must be an object")
    actual = set(obj.keys())
    extra = sorted(actual - expected)
    missing = sorted(expected - actual)
    require(not extra, f"{label} contains unexpected keys: {extra}")
    require(not missing, f"{label} is missing required keys: {missing}")


def require_nonempty_str(obj: dict[str, Any], field: str, label: str) -> str:
    value = obj.get(field)
    require(isinstance(value, str) and len(value) > 0, f"{label}.{field} must be a non-empty string")
    return value


def require_sha256(obj: dict[str, Any], field: str, label: str) -> str:
    value = obj.get(field)
    require(isinstance(value, str) and SHA256_RE.match(value) is not None,
            f"{label}.{field} must match ^sha256:[0-9a-f]{{64}}$")
    return value


def check_privacy_recursive(node: Any, path_str: str = "$") -> None:
    if isinstance(node, dict):
        for key, value in node.items():
            require(isinstance(key, str), f"non-string key at {path_str}")
            require(key not in ("__proto__", "constructor", "prototype"),
                    f"privacy violation: forbidden key {key!r} at {path_str}.{key}")
            norm = normalize_privacy_key(key)
            require(norm not in FORBIDDEN_PRIVACY_KEYS,
                    f"privacy violation: forbidden key {key!r} at {path_str}.{key}")
            check_privacy_recursive(value, f"{path_str}.{key}")
    elif isinstance(node, list):
        for idx, item in enumerate(node):
            check_privacy_recursive(item, f"{path_str}[{idx}]")


def validate_result(record: Any, label: str = "result") -> None:
    check_privacy_recursive(record, label)
    require(isinstance(record, dict), f"{label} must be an object")
    actual_top = set(record.keys())
    extra_top = sorted(actual_top - (TOP_LEVEL_KEYS | OPTIONAL_TOP_LEVEL_KEYS))
    missing_top = sorted(TOP_LEVEL_KEYS - actual_top)
    require(not extra_top, f"{label} contains unexpected keys: {extra_top}")
    require(not missing_top, f"{label} is missing required keys: {missing_top}")
    require(record["schema"] == "id.vm-bench-result/v1", f"{label}.schema must be 'id.vm-bench-result/v1'")
    require(is_strict_int(record["schemaVersion"]) and record["schemaVersion"] == 1,
            f"{label}.schemaVersion must be integer 1")

    workload = record["workload"]
    check_exact_keys(workload, WORKLOAD_KEYS, f"{label}.workload")
    for field in ("id", "systemId", "profileId"):
        require_nonempty_str(workload, field, f"{label}.workload")
    for field in ("fixtureDigest", "inputStreamHash", "expectedFinalDigest", "actualFinalDigest"):
        require_sha256(workload, field, f"{label}.workload")
    require(is_strict_int(workload["seed"]) and workload["seed"] >= 0,
            f"{label}.workload.seed must be an integer >= 0")
    require(is_strict_int(workload["frameCount"]) and workload["frameCount"] >= 1,
            f"{label}.workload.frameCount must be an integer >= 1")
    for field in ("ticksExecuted", "ticksSkipped"):
        require(is_strict_int(workload[field]) and workload[field] >= 0,
                f"{label}.workload.{field} must be an integer >= 0")

    target = record["target"]
    check_exact_keys(target, TARGET_KEYS, f"{label}.target")
    require(target["tier"] in VALID_TIERS, f"{label}.target.tier invalid: {target['tier']!r}")
    require(target["isolation"] in VALID_ISOLATIONS, f"{label}.target.isolation invalid: {target['isolation']!r}")
    require(target["locality"] in VALID_LOCALITIES, f"{label}.target.locality invalid: {target['locality']!r}")
    for field in ("runtimeName", "runtimeVersion", "buildId"):
        require_nonempty_str(target, field, f"{label}.target")
    require_sha256(target, "guestHash", f"{label}.target")
    require(target["supportedMode"] in VALID_SUPPORT_MODES,
            f"{label}.target.supportedMode invalid: {target['supportedMode']!r}")
    degraded = target["degradedReason"]
    require(degraded is None or (isinstance(degraded, str) and len(degraded) > 0),
            f"{label}.target.degradedReason must be null or a non-empty string")
    if target["supportedMode"] == "degraded":
        require(degraded is not None,
                f"{label}.target.degradedReason must be non-null when supportedMode == 'degraded'")

    env = record["environment"]
    check_exact_keys(env, ENV_KEYS, f"{label}.environment")
    for field in ("hardwareModel", "osKernel", "runnerVersion", "gitRevision"):
        require_nonempty_str(env, field, f"{label}.environment")
    for field in ("cpuCount", "memoryBytes"):
        require(is_strict_int(env[field]) and env[field] >= 1,
                f"{label}.environment.{field} must be an integer >= 1")
    ts = require_nonempty_str(env, "startTimeUtc", f"{label}.environment")
    require(ISO_UTC_RE.match(ts) is not None,
            f"{label}.environment.startTimeUtc must be an ISO 8601 UTC timestamp")

    timings = record["timings"]
    check_exact_keys(timings, TIMINGS_KEYS, f"{label}.timings")
    for field in FLOAT_TIMING_FIELDS:
        val = timings[field]
        require(is_strict_number(val) and val >= 0,
                f"{label}.timings.{field} must be a finite number >= 0")
    for field in INT_TIMING_FIELDS:
        val = timings[field]
        require(is_strict_int(val) and val >= 0,
                f"{label}.timings.{field} must be an integer >= 0")
    cwr = timings["cpuWallRatio"]
    require(cwr is None or (is_strict_number(cwr) and cwr >= 0),
            f"{label}.timings.cpuWallRatio must be null or a finite number >= 0")
    require(
        timings["warmFrameP50Ms"] <= timings["warmFrameP95Ms"]
        <= timings["warmFrameP99Ms"] <= timings["warmFrameMaxMs"],
        f"{label}.timings percentiles must satisfy p50 <= p95 <= p99 <= max",
    )

    remote = record["remotePhases"]
    check_exact_keys(remote, REMOTE_KEYS, f"{label}.remotePhases")
    require(remote["state"] in VALID_REMOTE_STATES,
            f"{label}.remotePhases.state invalid: {remote['state']!r}")
    require(remote["wallEqualsCpuClaimed"] is False,
            f"{label}.remotePhases.wallEqualsCpuClaimed must be false")
    for field in REMOTE_PHASE_FIELDS:
        val = remote[field]
        require(val is None or (is_strict_number(val) and val >= 0),
                f"{label}.remotePhases.{field} must be null or a finite number >= 0 (never empty string)")
        if remote["state"] == "unknown":
            require(val is None,
                    f"{label}.remotePhases.{field} must be null when state == 'unknown'")

    budget = record["budget"]
    check_exact_keys(budget, BUDGET_KEYS, f"{label}.budget")
    require(budget["budgetClass"] in VALID_BUDGET_CLASSES,
            f"{label}.budget.budgetClass invalid: {budget['budgetClass']!r}")
    require(is_strict_number(budget["targetFrameMs"]) and budget["targetFrameMs"] > 0,
            f"{label}.budget.targetFrameMs must be a finite number > 0")
    require(is_strict_number(budget["maxGuestP95Ms"]) and budget["maxGuestP95Ms"] > 0,
            f"{label}.budget.maxGuestP95Ms must be a finite number > 0")
    mal = budget["maxActionLatencyMs"]
    require(mal is None or (is_strict_number(mal) and mal > 0),
            f"{label}.budget.maxActionLatencyMs must be null or a finite number > 0")
    require(isinstance(budget["passed"], bool), f"{label}.budget.passed must be a boolean")
    require(isinstance(budget["noSilentTickSkip"], bool), f"{label}.budget.noSilentTickSkip must be a boolean")
    require(isinstance(budget["reasons"], list) and all(isinstance(r, str) and len(r) > 0 for r in budget["reasons"]),
            f"{label}.budget.reasons must be a list of non-empty strings")

    require(is_strict_int(record["repetitions"]) and record["repetitions"] >= 1,
            f"{label}.repetitions must be an integer >= 1")
    samples = record["p95SamplesMs"]
    require(isinstance(samples, list) and len(samples) >= 1,
            f"{label}.p95SamplesMs must be a non-empty list")
    require(len(samples) == record["repetitions"],
            f"{label}.p95SamplesMs length {len(samples)} must equal repetitions {record['repetitions']}")
    for idx, s in enumerate(samples):
        require(is_strict_number(s) and s >= 0,
                f"{label}.p95SamplesMs[{idx}] must be a finite number >= 0")

    privacy = record["privacy"]
    check_exact_keys(privacy, PRIVACY_KEYS, f"{label}.privacy")
    require(privacy["sanitized"] is True, f"{label}.privacy.sanitized must be true")
    require(is_strict_int(privacy["strippedFieldCount"]) and privacy["strippedFieldCount"] >= 0,
            f"{label}.privacy.strippedFieldCount must be an integer >= 0")

    if "hostSensors" in record:
        sensors = record["hostSensors"]
        check_exact_keys(sensors, HOST_SENSORS_KEYS, f"{label}.hostSensors")
        temp = sensors["cpuTempC"]
        require(temp is None or (is_strict_number(temp) and -40 <= temp <= 150),
                f"{label}.hostSensors.cpuTempC must be null or a finite number in [-40, 150]")
        power = sensors["batteryDischargeW"]
        require(power is None or (is_strict_number(power) and power >= 0),
                f"{label}.hostSensors.batteryDischargeW must be null or a finite number >= 0")
        thermal = sensors["thermalStatus"]
        require(thermal is None or thermal in VALID_THERMAL_STATUSES,
                f"{label}.hostSensors.thermalStatus invalid: {thermal!r}")

    require(record["status"] in VALID_STATUSES, f"{label}.status invalid: {record['status']!r}")


def validate_pending_entry(entry: Any, label: str) -> None:
    check_privacy_recursive(entry, label)
    check_exact_keys(entry, PENDING_KEYS, label)
    require_nonempty_str(entry, "targetId", label)
    require(entry["tier"] in VALID_TIERS, f"{label}.tier invalid")
    require(entry["isolation"] in VALID_ISOLATIONS, f"{label}.isolation invalid")
    require(entry["status"] == "physical-pending", f"{label}.status must be 'physical-pending'")
    require_nonempty_str(entry, "reason", label)
    require(entry["measured"] is None, f"{label}.measured must be null")


def unpack_document(doc: Any, label: str) -> tuple[list[dict[str, Any]], list[dict[str, Any]]]:
    require(isinstance(doc, dict), f"{label} must be a JSON object")
    schema = doc.get("schema")
    if schema == "id.vm-bench-result/v1":
        validate_result(doc, label)
        return [doc], []
    if schema == "id.vm-bench-suite/v1":
        check_privacy_recursive(doc, label)
        check_exact_keys(doc, SUITE_KEYS, label)
        require(is_strict_int(doc["schemaVersion"]) and doc["schemaVersion"] == 1,
                f"{label}.schemaVersion must be integer 1")
        ts = require_nonempty_str(doc, "generatedAtUtc", label)
        require(ISO_UTC_RE.match(ts) is not None,
                f"{label}.generatedAtUtc must be an ISO 8601 UTC timestamp")
        results = doc["results"]
        pending = doc["physicalPending"]
        require(isinstance(results, list) and len(results) >= 1,
                f"{label}.results must be a non-empty list")
        require(isinstance(pending, list), f"{label}.physicalPending must be a list")
        for idx, rec in enumerate(results):
            validate_result(rec, f"{label}.results[{idx}]")
        for idx, entry in enumerate(pending):
            validate_pending_entry(entry, f"{label}.physicalPending[{idx}]")
        return results, pending
    raise ValidationError(f"{label}.schema must be 'id.vm-bench-result/v1' or 'id.vm-bench-suite/v1'")


def validate_thresholds(doc: Any) -> dict[str, Any]:
    require(isinstance(doc, dict), "thresholds must be an object")
    require(doc.get("schema") == "id.vm-alerting-thresholds/v1",
            "thresholds.schema must be 'id.vm-alerting-thresholds/v1'")
    reg = doc.get("regression")
    require(isinstance(reg, dict), "thresholds.regression must be an object")
    for key in ("repeatedP95ThresholdPct", "minAbsoluteDeltaMs"):
        require(is_strict_number(reg.get(key)) and reg[key] >= 0,
                f"thresholds.regression.{key} must be a finite number >= 0")
    require(is_strict_int(reg.get("minConsecutiveSamples")) and reg["minConsecutiveSamples"] >= 1,
            "thresholds.regression.minConsecutiveSamples must be an integer >= 1")
    return doc


def max_consecutive_above(samples: list[float], threshold: float) -> int:
    best = 0
    current = 0
    for s in samples:
        if s > threshold:
            current += 1
            if current > best:
                best = current
        else:
            current = 0
    return best


def check_comparability(current: dict[str, Any], baseline: dict[str, Any]) -> list[str]:
    mismatches: list[str] = []
    if current["target"]["tier"] != baseline["target"]["tier"]:
        mismatches.append(f"tier {current['target']['tier']} != {baseline['target']['tier']}")
    if current["target"]["isolation"] != baseline["target"]["isolation"]:
        mismatches.append(f"isolation {current['target']['isolation']} != {baseline['target']['isolation']}")
    if current["target"]["locality"] != baseline["target"]["locality"]:
        mismatches.append(f"locality {current['target']['locality']} != {baseline['target']['locality']}")
    if current["target"]["runtimeName"] != baseline["target"]["runtimeName"]:
        mismatches.append(f"runtimeName {current['target']['runtimeName']} != {baseline['target']['runtimeName']}")
    if current["workload"]["id"] != baseline["workload"]["id"]:
        mismatches.append(f"workload.id {current['workload']['id']} != {baseline['workload']['id']}")
    if current["workload"]["profileId"] != baseline["workload"]["profileId"]:
        mismatches.append(f"profileId {current['workload']['profileId']} != {baseline['workload']['profileId']}")
    if current["workload"]["frameCount"] != baseline["workload"]["frameCount"]:
        mismatches.append(f"frameCount {current['workload']['frameCount']} != {baseline['workload']['frameCount']}")
    if current["workload"]["fixtureDigest"] != baseline["workload"]["fixtureDigest"]:
        mismatches.append("fixtureDigest mismatch")
    if current["workload"]["inputStreamHash"] != baseline["workload"]["inputStreamHash"]:
        mismatches.append("inputStreamHash mismatch")
    for field in ("systemId", "seed", "expectedFinalDigest"):
        if current["workload"][field] != baseline["workload"][field]:
            mismatches.append(f"{field} mismatch")
    for field in ("runtimeVersion", "guestHash", "supportedMode"):
        if current["target"][field] != baseline["target"][field]:
            mismatches.append(f"{field} mismatch")
    # The fixed WASM-4 control executes update instructions in every frame.
    # Both historical native and metered interpreters advertised "adapter-v1".
    # The native implementation reported zero fuel. Never compare that path
    # with an instruction-metered reference, even for identical guest bytes.
    if current["workload"]["id"] == baseline["workload"]["id"] == "adapter-wasm4":
        if (current["timings"]["fuelUsed"] > 0) != (baseline["timings"]["fuelUsed"] > 0):
            mismatches.append("WASM-4 metering mode mismatch")
    if current["environment"]["runnerVersion"] != baseline["environment"]["runnerVersion"]:
        mismatches.append("runnerVersion mismatch")
    # JVM/WebView devices must match the recorded OS build. For isolated
    # hosts, retain OS family and ISA without discarding kernel patch updates.
    def system(rec):
        kernel = rec["environment"]["osKernel"].split()
        if rec["target"]["isolation"] == "physical":
            return kernel, rec["target"]["buildId"]
        return kernel[:1], kernel[-1:]

    if system(current) != system(baseline):
        mismatches.append("OS, architecture or physical build mismatch")
    if any("unknown" in r["environment"]["hardwareModel"].lower() for r in (current, baseline)):
        mismatches.append("hardwareModel unknown")
    if current["environment"]["hardwareModel"] != baseline["environment"]["hardwareModel"]:
        mismatches.append(
            f"hardwareModel {current['environment']['hardwareModel']!r} != {baseline['environment']['hardwareModel']!r}"
        )
    if current["environment"]["cpuCount"] != baseline["environment"]["cpuCount"]:
        mismatches.append(
            f"cpuCount {current['environment']['cpuCount']} != {baseline['environment']['cpuCount']}"
        )
    return mismatches


def evaluate_suite(
    results_doc: Any,
    baseline_doc: Any,
    thresholds_doc: Any,
    *,
    strict_budgets: bool = False,
) -> tuple[list[str], list[str]]:
    """Returns (failures, notices). Non-empty failures means exit 1."""
    results, res_pending = unpack_document(results_doc, "results")
    baselines, base_pending = unpack_document(baseline_doc, "baseline")
    thresholds = validate_thresholds(thresholds_doc)

    reg_cfg = thresholds["regression"]
    pct = float(reg_cfg["repeatedP95ThresholdPct"])
    min_consec = int(reg_cfg["minConsecutiveSamples"])
    min_abs = float(reg_cfg["minAbsoluteDeltaMs"])

    phase_caps = thresholds.get("phaseThresholdsMs", {})
    mem_caps = thresholds.get("memoryAndFuel", {})

    # A workload can have multiple approved host references. Never let
    # file order choose an unrelated CPU (or a more permissive threshold).
    base_by_id: dict[str, list[dict[str, Any]]] = {}
    for rec in baselines:
        base_by_id.setdefault(rec["workload"]["id"], []).append(rec)
    failures: list[str] = []
    notices: list[str] = []

    seen_pending: set[str] = set()
    for entry in [*res_pending, *base_pending]:
        tid = entry["targetId"]
        if tid not in seen_pending:
            seen_pending.add(tid)
            notices.append(f"PHYSICAL-PENDING: {tid} ({entry['tier']}/{entry['isolation']}): {entry['reason']}")

    for rec in results:
        wid = rec["workload"]["id"]
        if rec["status"] == "physical-pending":
            notices.append(f"PHYSICAL-PENDING: {wid} ({rec['target']['tier']}/{rec['target']['isolation']})")
            continue

        # Determinism & silent tick skip
        if rec["workload"]["actualFinalDigest"] != rec["workload"]["expectedFinalDigest"]:
            failures.append(
                f"determinism mismatch for {wid}: "
                f"actual {rec['workload']['actualFinalDigest']} != expected {rec['workload']['expectedFinalDigest']}"
            )
        ticks_skipped = rec["workload"]["ticksSkipped"]
        if ticks_skipped != 0:
            failures.append(
                f"silent tick skip violated for {wid}: ticksSkipped={ticks_skipped}"
            )
            if rec["budget"]["noSilentTickSkip"]:
                failures.append(
                    f"inconsistent budget for {wid}: noSilentTickSkip=true while ticksSkipped={ticks_skipped}"
                )
            if rec["budget"]["passed"]:
                failures.append(
                    f"inconsistent budget for {wid}: budget.passed=true while ticksSkipped={ticks_skipped}"
                )

        # Budget verdict
        if rec["status"] == "budget-exceeded" or not rec["budget"]["passed"]:
            reasons = "; ".join(rec["budget"]["reasons"]) or "budget.passed is false"
            failures.append(f"budget exceeded for {wid}: {reasons}")

        if strict_budgets:
            timings = rec["timings"]
            for field, cap in phase_caps.items():
                if field in timings and is_strict_number(cap) and timings[field] > cap:
                    failures.append(f"strict budget exceeded for {wid}: {field} {timings[field]} > {cap}")
            if "maxModuleBytes" in mem_caps and timings["artifactBytes"] > mem_caps["maxModuleBytes"]:
                failures.append(f"strict budget exceeded for {wid}: artifactBytes {timings['artifactBytes']} > {mem_caps['maxModuleBytes']}")
            if "maxMemoryBytes" in mem_caps and timings["peakMemoryBytes"] > mem_caps["maxMemoryBytes"]:
                failures.append(f"strict budget exceeded for {wid}: peakMemoryBytes {timings['peakMemoryBytes']} > {mem_caps['maxMemoryBytes']}")
            if "maxFuelPerFrame" in mem_caps and timings["fuelUsed"] > mem_caps["maxFuelPerFrame"]:
                failures.append(f"strict budget exceeded for {wid}: fuelUsed {timings['fuelUsed']} > {mem_caps['maxFuelPerFrame']}")
            if "maxAudioUnderruns" in mem_caps and timings["audioUnderruns"] > mem_caps["maxAudioUnderruns"]:
                failures.append(f"strict budget exceeded for {wid}: audioUnderruns {timings['audioUnderruns']} > {mem_caps['maxAudioUnderruns']}")

        candidates = base_by_id.get(wid, [])
        if not candidates:
            notices.append(f"NO-BASELINE: {wid} (not present in baseline)")
            continue
        compared = [(check_comparability(rec, base), base) for base in candidates]
        compatible = [base for reasons, base in compared if not reasons]
        if not compatible:
            mismatches = min((why for why, _ in compared), key=lambda why: (len(why), why))
            notices.append(f"INCOMPARABLE: {wid} ({', '.join(mismatches)})")
            continue
        if len(compatible) != 1:
            failures.append(f"ambiguous comparable baselines for {wid}: {len(compatible)}")
            continue
        baseline = compatible[0]
        base_p95 = float(baseline["timings"]["warmFrameP95Ms"])
        rel_limit = base_p95 * (1.0 + pct / 100.0)
        abs_limit = base_p95 + min_abs
        limit = max(rel_limit, abs_limit)
        samples = [float(s) for s in rec["p95SamplesMs"]]
        streak = max_consecutive_above(samples, limit)

        if streak >= min_consec:
            failures.append(
                f"regression detected for {wid}: {streak} consecutive p95 samples > "
                f"{limit:.6f}ms (baseline={base_p95:.6f}ms, +{pct:.1f}% / +{min_abs:.3f}ms, samples={samples})"
            )
        else:
            notices.append(
                f"OK: {wid} (baseline_p95={base_p95:.6f}ms, limit={limit:.6f}ms, "
                f"max_consec_above={streak}/{min_consec}, current_p95={rec['timings']['warmFrameP95Ms']:.6f}ms)"
            )

    return failures, notices


def usage_text() -> str:
    return (
        "usage: check_regression.py --results PATH --baseline PATH "
        "--thresholds PATH [--strict-budgets] [--help]"
    )


def parse_args(argv: list[str]) -> dict[str, Any]:
    opts: dict[str, Any] = {
        "results": None,
        "baseline": None,
        "thresholds": None,
        "strict_budgets": False,
        "help": False,
    }
    seen: set[str] = set()
    value_opts = {
        "--results": "results",
        "--baseline": "baseline",
        "--thresholds": "thresholds",
    }

    i = 0
    while i < len(argv):
        arg = argv[i]
        if arg == "--help":
            if "--help" in seen:
                raise UsageError(f"duplicate flag: {arg}")
            seen.add("--help")
            opts["help"] = True
            i += 1
            continue
        if arg == "--strict-budgets":
            if "--strict-budgets" in seen:
                raise UsageError(f"duplicate flag: {arg}")
            seen.add("--strict-budgets")
            opts["strict_budgets"] = True
            i += 1
            continue
        if arg.startswith("--") and "=" in arg:
            raise UsageError(f"--opt=value syntax is refused; use separate arguments: {arg}")
        if arg not in value_opts:
            if arg.startswith("-"):
                raise UsageError(f"unknown flag: {arg}")
            raise UsageError(f"unexpected positional argument: {arg}")
        if arg in seen:
            raise UsageError(f"duplicate option: {arg}")
        seen.add(arg)
        if i + 1 >= len(argv):
            raise UsageError(f"option requires a value: {arg}")
        val = argv[i + 1]
        if not val or val.startswith("--"):
            raise UsageError(f"option requires a non-empty value (got {val!r}): {arg}")
        opts[value_opts[arg]] = Path(val)
        i += 2

    if opts["help"]:
        return opts

    for flag, key in value_opts.items():
        if opts[key] is None:
            raise UsageError(f"missing required option: {flag}")
    return opts


def load_json_strict(path: Path) -> Any:
    def reject_constant(token: str) -> Any:
        raise ValidationError(f"invalid non-finite JSON constant in {path}: {token}")

    return json.loads(path.read_text(encoding="utf-8"), parse_constant=reject_constant)


def main(argv: list[str]) -> int:
    try:
        opts = parse_args(argv)
    except UsageError as exc:
        print(f"usage error: {exc}", file=sys.stderr)
        print(usage_text(), file=sys.stderr)
        return 2

    if opts["help"]:
        print(usage_text())
        return 0

    try:
        results_doc = load_json_strict(opts["results"])
        baseline_doc = load_json_strict(opts["baseline"])
        thresholds_doc = load_json_strict(opts["thresholds"])
        failures, notices = evaluate_suite(
            results_doc,
            baseline_doc,
            thresholds_doc,
            strict_budgets=opts["strict_budgets"],
        )
    except (OSError, json.JSONDecodeError, ValidationError) as exc:
        print(f"validation error: {exc}", file=sys.stderr)
        return 1

    for line in notices:
        print(line)
    if failures:
        for line in failures:
            print(f"FAIL: {line}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
