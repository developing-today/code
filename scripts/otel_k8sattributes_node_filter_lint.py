#!/usr/bin/env python3
"""OTel k8sattributesprocessor DaemonSet node-filter lint (#25566).

A DaemonSet Collector normally runs one pod per node.  When the
k8sattributes processor enriches telemetry itself (``passthrough`` is
false, which is also the default), it watches Pods through the
Kubernetes API.  Without ``filter.node`` or
``filter.node_from_env_var`` every Collector can watch/cache Pods from
the whole cluster instead of only its own node, multiplying API and
memory load by the node count.

Passthrough mode is exempt: the processor does not perform the Pod
association/watch itself in that mode.
"""

from __future__ import annotations

import json
import re
import sys

ENV_NAME_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")


def _processor_instances(config):
    processors = config.get("processors") if isinstance(config, dict) else None
    if not isinstance(processors, dict):
        return []
    return [
        (name, value)
        for name, value in processors.items()
        if name == "k8sattributes" or name.startswith("k8sattributes/")
    ]


def validate_config(config, workload_kind="DaemonSet", env_names=None):
    """Return findings for a parsed Collector config mapping.

    ``env_names`` optionally names environment variables known to exist
    on the Collector container.  When supplied, a
    ``node_from_env_var`` reference to an absent variable is flagged.
    """
    findings = []
    if workload_kind != "DaemonSet":
        return findings
    if not isinstance(config, dict):
        return ["collector config must be a mapping"]

    for name, processor in _processor_instances(config):
        if processor is None:
            processor = {}
        if not isinstance(processor, dict):
            findings.append("processor {!r} must be a mapping".format(name))
            continue
        passthrough = processor.get("passthrough", False)
        if passthrough is True:
            continue
        if passthrough is not False:
            findings.append(
                "processor {!r} passthrough must be true or false".format(name)
            )
            continue

        filter_config = processor.get("filter") or {}
        if not isinstance(filter_config, dict):
            findings.append("processor {!r} filter must be a mapping".format(name))
            continue
        node = filter_config.get("node")
        node_env = filter_config.get("node_from_env_var")
        has_node = isinstance(node, str) and bool(node.strip())
        has_node_env = isinstance(node_env, str) and bool(node_env.strip())

        if node is not None and not has_node:
            findings.append(
                "processor {!r} filter.node must be a non-empty string".format(name)
            )
        if node_env is not None and not has_node_env:
            findings.append(
                "processor {!r} filter.node_from_env_var must be a "
                "non-empty string".format(name)
            )
        if has_node and has_node_env:
            findings.append(
                "processor {!r} sets both filter.node and "
                "filter.node_from_env_var; choose one node source".format(name)
            )
        if not has_node and not has_node_env:
            findings.append(
                "DaemonSet processor {!r} uses k8sattributes with "
                "passthrough=false but no filter.node or "
                "filter.node_from_env_var; each Collector may watch Pods "
                "cluster-wide".format(name)
            )
        if has_node_env:
            if not ENV_NAME_RE.match(node_env):
                findings.append(
                    "processor {!r} filter.node_from_env_var {!r} is not "
                    "a valid environment variable name".format(name, node_env)
                )
            elif env_names is not None and node_env not in env_names:
                findings.append(
                    "processor {!r} filter.node_from_env_var {!r} is not "
                    "defined on the Collector container".format(name, node_env)
                )
    return findings


def _self_check():
    good = {
        "processors": {
            "k8sattributes": {
                "passthrough": False,
                "filter": {"node_from_env_var": "K8S_NODE_NAME"},
            }
        }
    }
    bad = {"processors": {"k8sattributes": {"passthrough": False}}}
    assert validate_config(good, env_names={"K8S_NODE_NAME"}) == []
    assert len(validate_config(bad)) == 1
    assert validate_config(bad, workload_kind="Deployment") == []
    print("ok: k8sattributes node-filter lint self-check passed")
    return 0


def main(argv):
    paths = [arg for arg in argv[1:] if not arg.startswith("--")]
    if not paths:
        return _self_check()
    if len(paths) != 1:
        print("usage: otel_k8sattributes_node_filter_lint.py [CONFIG.json]")
        return 2
    with open(paths[0], encoding="utf-8") as handle:
        config = json.load(handle)
    findings = validate_config(config)
    for finding in findings:
        print("ERROR: {}".format(finding))
    if not findings:
        print("ok: DaemonSet k8sattributes config is node-filtered")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
