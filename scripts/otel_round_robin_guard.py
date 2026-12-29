#!/usr/bin/env python3
"""OTel Collector round_robin migration / trace-affinity guard (#27133).

The connector formerly named ``roundrobin`` was renamed
``round_robin``; configs still using the old name break on upgrade
(or silently pin an old Collector).  The subtler failure is
placement: ``round_robin`` fan-out is non-sticky, so a stateful
trace-grouping processor (``tail_sampling``, ``groupbytrace``)
downstream of it sees only a slice of each trace and makes sampling
decisions on partial data.  Trace-affinity fan-out belongs on the
``loadbalancing`` connector with ``routing_key: traceID``.  This
guard flags the deprecated name and the non-sticky placement, in
structured pipeline descriptions and in raw Collector YAML.
"""

from __future__ import annotations

import re

# Processors whose correctness needs every span of a trace together.
STATEFUL_PROCESSORS = ("tail_sampling", "groupbytrace", "groupbyattrs")
DEPRECATED = re.compile(r"\broundrobin\b")


def _base(name):
    return str(name).split("/")[0].strip()


def check_pipeline(receivers, processors, exporters=()):
    """Findings for one pipeline given component name lists."""
    f = []
    for group in (receivers, processors, exporters):
        for name in group or ():
            if _base(name) == "roundrobin":
                f.append(
                    (
                        "error",
                        f"component {name!r} uses the deprecated "
                        "roundrobin name; rename it to round_robin",
                    )
                )
    recv = [_base(r) for r in receivers or ()]
    proc = [_base(p) for p in processors or ()]
    if "round_robin" in recv:
        for p in proc:
            if p in STATEFUL_PROCESSORS:
                f.append(
                    (
                        "error",
                        f"stateful processor {p} sits downstream "
                        "of non-sticky round_robin fan-out and "
                        "will see partial traces; use the "
                        "loadbalancing connector with "
                        "routing_key: traceID for trace affinity",
                    )
                )
    exp = [_base(e) for e in exporters or ()]
    if "round_robin" in exp and len(exp) < 2:
        f.append(
            (
                "warning",
                "round_robin exporter with a single downstream "
                "exporter fans out to nothing; remove it or add "
                "the second backend",
            )
        )
    return f


def check_config(text):
    """Findings for raw Collector YAML text."""
    f = []
    for m in DEPRECATED.finditer(text):
        line = text[: m.start()].count("\n") + 1
        f.append(
            (
                "error",
                f"line {line}: deprecated roundrobin component "
                "name; rename to round_robin",
            )
        )
    # A pipeline whose receivers include round_robin and whose
    # processors include a stateful processor, in YAML list form.
    pipelines = re.split(r"\n(?=\s{4}\w[\w/]*:\s*\n)", text)
    for chunk in pipelines:
        recv = re.search(r"receivers:\s*\[([^\]]*)\]", chunk)
        proc = re.search(r"processors:\s*\[([^\]]*)\]", chunk)
        if recv and proc:
            receivers = [r.strip() for r in recv.group(1).split(",")]
            processors = [p.strip() for p in proc.group(1).split(",")]
            # deprecated-name findings already reported per line
            f.extend(
                x
                for x in check_pipeline(receivers, processors)
                if "deprecated" not in x[1]
            )
    if (
        "round_robin" in text
        and "tail_sampling" in text
        and not any("partial traces" in m for _, m in f)
    ):
        # Components defined but pipeline wiring not in list form:
        # still worth a human look, not a hard error.
        f.append(
            (
                "warning",
                "config defines both round_robin and "
                "tail_sampling; verify tail_sampling is not "
                "downstream of the non-sticky fan-out",
            )
        )
    if re.search(r"routing_key:\s*service\b", text) and "tail_sampling" in text:
        f.append(
            (
                "warning",
                "loadbalancing routing_key: service groups by "
                "service, not trace; tail_sampling needs "
                "routing_key: traceID",
            )
        )
    return f


def _self_check():
    assert check_pipeline(["otlp"], ["batch"], ["otlp"]) == []
    assert check_pipeline(["round_robin"], ["tail_sampling"])
    assert check_pipeline(["roundrobin"], ["batch"])
    assert check_pipeline(["loadbalancing"], ["tail_sampling"]) == []
    cfg = (
        "connectors:\n  round_robin:\n"
        "service:\n  pipelines:\n    traces:\n"
        "      receivers: [round_robin]\n"
        "      processors: [tail_sampling, batch]\n"
        "      exporters: [otlp]\n"
    )
    assert any("partial traces" in m for _, m in check_config(cfg))
    assert check_config("connectors:\n  roundrobin:\n")
    print("otel_round_robin_guard self-check ok")


if __name__ == "__main__":
    _self_check()
