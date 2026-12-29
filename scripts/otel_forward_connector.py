#!/usr/bin/env python3
"""OTel forwardconnector pipeline-topology validation (#27143).

The OpenTelemetry Collector `forward` connector is a zero-configuration,
same-signal connector: it appears as an exporter in one pipeline and a
receiver in another pipeline of the *same* signal (traces, metrics,
logs, profiles), enabling fan-in/fan-out routing. Topology validators
must therefore (a) not flag its missing config block, (b) reject any
config supplied for it, (c) reject cross-signal wiring, and (d) still
catch cycles and dangling connector references.
"""

SIGNALS = ("traces", "metrics", "logs", "profiles")
FORWARD = "forward"


def _connector_type(name: str) -> str:
    """Connector instance name -> type ('forward/2' -> 'forward')."""
    return name.split("/", 1)[0]


def validate_topology(pipelines: dict, connectors: dict) -> list[str]:
    """pipelines: {pipeline_name: {signal, receivers, exporters}};
    connectors: {connector_name: config-or-None}. Returns violations."""
    violations = []
    for name, config in connectors.items():
        if _connector_type(name) == FORWARD and config:
            violations.append(
                f"connector {name!r}: forward is zero-configuration; "
                "remove its config block"
            )
    # signal(s) each connector is exported from / received into
    exported_from: dict[str, set] = {}
    received_into: dict[str, set] = {}
    edges: dict[str, set] = {name: set() for name in pipelines}
    for pname, pipe in pipelines.items():
        signal = pipe.get("signal")
        if signal not in SIGNALS:
            violations.append(f"pipeline {pname!r}: unknown signal {signal!r}")
            continue
        for ref in pipe.get("exporters", []):
            if _connector_type(ref) == FORWARD or ref in connectors:
                exported_from.setdefault(ref, set()).add(signal)
        for ref in pipe.get("receivers", []):
            if _connector_type(ref) == FORWARD or ref in connectors:
                received_into.setdefault(ref, set()).add(signal)
    for ref in sorted(set(exported_from) | set(received_into)):
        if _connector_type(ref) != FORWARD and ref not in connectors:
            violations.append(f"connector {ref!r} is not defined")
        out_signals = exported_from.get(ref, set())
        in_signals = received_into.get(ref, set())
        if _connector_type(ref) == FORWARD:
            if out_signals and in_signals and out_signals != in_signals:
                violations.append(
                    f"connector {ref!r}: forward is same-signal only; "
                    f"exported from {sorted(out_signals)} but received "
                    f"into {sorted(in_signals)}"
                )
            if not out_signals or not in_signals:
                violations.append(
                    f"connector {ref!r}: forward must appear as an "
                    "exporter in one pipeline and a receiver in another"
                )
    # cycle detection over pipeline -> pipeline edges via connectors
    for src, pipe in pipelines.items():
        for ref in pipe.get("exporters", []):
            for dst, other in pipelines.items():
                if ref in other.get("receivers", []):
                    edges[src].add(dst)
    visiting, done = set(), set()

    def visit(node, trail):
        if node in done:
            return
        if node in visiting:
            violations.append(
                "pipeline cycle via connectors: " + " -> ".join(trail + [node])
            )
            return
        visiting.add(node)
        for nxt in sorted(edges.get(node, ())):
            visit(nxt, trail + [node])
        visiting.discard(node)
        done.add(node)

    for pname in sorted(pipelines):
        visit(pname, [])
    return violations
