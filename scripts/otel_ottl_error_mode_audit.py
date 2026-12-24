#!/usr/bin/env python3
"""OTel Collector OTTL error_mode + context-scoping audit (#25387).

A transform processor without an explicit error_mode silently
inherits the Collector default, so a statement error can drop or
pass telemetry nobody chose; and an OTTL statement written against
the wrong context (span.* inside a log statement, resource.* inside
a datapoint statement) either fails at runtime or reads empty.
This audit pins the contract over a parsed Collector config:
every transform processor declares error_mode in
{ignore, propagate, silent} (silent must be justified in the
processor name or a sibling `error_mode_reason`), and every
statement's context-qualified paths match its declared context.
Pure stdlib; takes the already-parsed config mapping.
"""

from __future__ import annotations

import re

CONTEXTS = ("resource", "scope", "span", "spanevent", "metric", "datapoint", "log")
ERROR_MODES = ("ignore", "propagate", "silent")
_PATH = re.compile(r"\b(" + "|".join(CONTEXTS) + r")\.[A-Za-z_]")


def _statements(proc):
    """Yield (context, statement) from a transform processor body."""
    for key, value in proc.items():
        if key in CONTEXTS and isinstance(value, list):
            for stmt in value:
                yield key, stmt
        if key == "log_statements" or key.endswith("_statements"):
            context = key[: -len("_statements")]
            if isinstance(value, list):
                for group in value:
                    if isinstance(group, dict):
                        ctx = group.get("context", context)
                        for stmt in group.get("statements", []):
                            yield ctx, stmt


def audit_config(config):
    findings = []
    processors = config.get("processors") or {}
    for name, proc in sorted(processors.items()):
        if not (name == "transform" or name.startswith("transform/")):
            continue
        proc = proc or {}
        mode = proc.get("error_mode")
        if mode is None:
            findings.append(f"{name}:error-mode-not-explicit")
        elif mode not in ERROR_MODES:
            findings.append(f"{name}:unknown-error-mode:{mode}")
        elif mode == "silent" and not proc.get("error_mode_reason"):
            findings.append(f"{name}:silent-error-mode-unjustified")
        for context, stmt in _statements(proc):
            if context not in CONTEXTS:
                findings.append(f"{name}:unknown-context:{context}")
                continue
            for used in sorted(set(_PATH.findall(str(stmt)))):
                # resource/scope are readable from narrower contexts;
                # anything else must be the statement's own context.
                if used not in (context, "resource", "scope"):
                    findings.append(f"{name}:{context}-statement-reads-{used}")
    return sorted(findings)


def _self_check():
    good = {
        "processors": {
            "transform": {
                "error_mode": "ignore",
                "span_statements": [
                    {
                        "context": "span",
                        "statements": [
                            'set(span.attributes["a"], resource.attributes["b"])'
                        ],
                    }
                ],
            }
        }
    }
    assert audit_config(good) == []
    bad = {
        "processors": {
            "transform": {
                "log_statements": [
                    {
                        "context": "log",
                        "statements": ['set(log.attributes["a"], span.name)'],
                    }
                ],
            }
        }
    }
    assert len(audit_config(bad)) == 2
    print("otel_ottl_error_mode_audit self-check ok")


if __name__ == "__main__":
    _self_check()
