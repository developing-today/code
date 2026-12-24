#!/usr/bin/env python3
"""Audit Kubernetes stopSignal / sleep hook / restartPolicyRules usage (#27275).

Native lifecycle sleep actions replace shell `preStop: exec: [sleep, N]`
(which distroless images cannot run at all); `seconds: 0` is the explicit
disabled override. lifecycle.stopSignal lets non-SIGTERM runtimes receive
the signal they actually handle. restartPolicyRules (KEP-3326 style
container restart rules) with RestartAllContainers trades fast termination
for whole-Pod restart, so it must be acknowledged explicitly.
"""

import re
import sys

VALID_SIGNALS = {
    "SIGTERM",
    "SIGINT",
    "SIGQUIT",
    "SIGHUP",
    "SIGUSR1",
    "SIGUSR2",
    "SIGPIPE",
    "SIGALRM",
    "SIGWINCH",
    "SIGSTKFLT",
    "SIGPWR",
    "SIGURG",
    "SIGIO",
    "SIGPROF",
    "SIGVTALRM",
    "SIGXCPU",
    "SIGXFSZ",
}
# Signals a process cannot handle: never valid as a graceful stop signal.
UNHANDLEABLE = {"SIGKILL", "SIGSTOP"}
ACK_ANNOTATION = "restart-all-containers-acknowledged"


def _is_sleep_exec(command):
    if not command:
        return False
    joined = " ".join(str(c) for c in command)
    return bool(re.search(r"(^|[/\s])sleep(\s+\d+)?(\s|$)", joined))


def audit_container(container, pod=None):
    """Return findings for one container spec dict."""
    pod = pod or {}
    findings = []
    name = container.get("name", "<unnamed>")
    lifecycle = container.get("lifecycle") or {}
    pre_stop = lifecycle.get("preStop") or {}

    exec_hook = pre_stop.get("exec") or {}
    if exec_hook:
        if _is_sleep_exec(exec_hook.get("command")):
            findings.append(
                f"{name}: shell preStop sleep; use native lifecycle sleep action"
            )
        if container.get("distroless"):
            findings.append(
                f"{name}: exec preStop in distroless image has no shell/binary to run"
            )

    sleep = pre_stop.get("sleep")
    if sleep is not None:
        seconds = sleep.get("seconds")
        if not isinstance(seconds, int) or isinstance(seconds, bool):
            findings.append(f"{name}: sleep hook seconds must be an integer")
        elif seconds < 0:
            findings.append(f"{name}: sleep hook seconds must be >= 0 (0 disables)")

    stop_signal = lifecycle.get("stopSignal")
    if stop_signal is not None:
        if stop_signal in UNHANDLEABLE:
            findings.append(f"{name}: stopSignal {stop_signal} cannot be handled")
        elif stop_signal not in VALID_SIGNALS:
            findings.append(f"{name}: unknown stopSignal {stop_signal!r}")

    runtime_signal = container.get("runtimeStopSignal")
    if runtime_signal and runtime_signal != "SIGTERM":
        if stop_signal is None:
            findings.append(
                f"{name}: runtime expects {runtime_signal} but stopSignal unset (SIGTERM sent)"
            )
        elif stop_signal != runtime_signal:
            findings.append(
                f"{name}: stopSignal {stop_signal} != runtime expectation {runtime_signal}"
            )

    for rule in container.get("restartPolicyRules") or []:
        action = rule.get("action")
        if action not in ("Restart", "RestartAllContainers"):
            findings.append(f"{name}: unknown restartPolicyRules action {action!r}")
            continue
        codes = rule.get("exitCodes") or {}
        operator = codes.get("operator")
        if operator not in ("In", "NotIn"):
            findings.append(f"{name}: restart rule exitCodes operator must be In/NotIn")
        values = codes.get("values") or []
        if not values:
            findings.append(f"{name}: restart rule exitCodes values must be non-empty")
        for v in values:
            if not isinstance(v, int) or not 0 <= v <= 255:
                findings.append(f"{name}: exit code {v!r} outside 0..255")
        if action == "RestartAllContainers":
            annotations = pod.get("annotations") or {}
            if annotations.get(ACK_ANNOTATION) != "true":
                findings.append(
                    f"{name}: RestartAllContainers needs {ACK_ANNOTATION}=true "
                    "(fast-termination trade-off acknowledged)"
                )
    return findings


def audit_pod(pod):
    findings = []
    for container in pod.get("containers") or []:
        findings.extend(audit_container(container, pod))
    return findings


def self_check():
    good = {
        "annotations": {ACK_ANNOTATION: "true"},
        "containers": [
            {
                "name": "app",
                "distroless": True,
                "runtimeStopSignal": "SIGQUIT",
                "lifecycle": {
                    "stopSignal": "SIGQUIT",
                    "preStop": {"sleep": {"seconds": 0}},
                },
                "restartPolicyRules": [
                    {
                        "action": "RestartAllContainers",
                        "exitCodes": {"operator": "In", "values": [42]},
                    }
                ],
            }
        ],
    }
    assert audit_pod(good) == [], audit_pod(good)
    return True


if __name__ == "__main__":
    if "--self-check" in sys.argv:
        self_check()
        print("k8s_stop_signal_audit self-check ok")
