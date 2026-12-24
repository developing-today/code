#!/usr/bin/env python3
"""OpenTelemetry forwardconnector topology validation (#27143).

The ``forward`` connector is zero-configuration: it forwards data
from the pipeline(s) where it appears as an exporter to the
pipeline(s) where it appears as a receiver, without changing the
signal type.  A topology validator must therefore

* accept a missing definition, ``forward:`` (null), and
  ``forward: {}`` alike -- there is no config block to require,
  and any actual config keys are an error;
* accept fan-in (several exporter pipelines, one receiver
  pipeline) and fan-out (one exporter pipeline, several receiver
  pipelines) for the same signal (traces/metrics/logs/profiles);
* reject signal changes (traces in, metrics out is a different
  connector's job), dangling ends (exporter-only drops data,
  receiver-only has no source), and forwarding cycles.
"""

SIGNALS = ("traces", "metrics", "logs", "profiles")


def _is_forward(name):
    name = str(name)
    return name == "forward" or name.startswith("forward/")


def _signal(pipeline_name):
    return str(pipeline_name).split("/", 1)[0]


def topology_edges(config):
    """Return sorted (from_pipeline, to_pipeline, connector) edges."""
    pipelines = dict((config or {}).get("service", {}).get("pipelines") or {})
    exporters, receivers = {}, {}
    for name, pipeline in pipelines.items():
        pipeline = pipeline or {}
        for component in pipeline.get("exporters") or []:
            if _is_forward(component):
                exporters.setdefault(str(component), []).append(name)
        for component in pipeline.get("receivers") or []:
            if _is_forward(component):
                receivers.setdefault(str(component), []).append(name)
    edges = []
    for connector in sorted(set(exporters) & set(receivers)):
        for source in sorted(exporters[connector]):
            for target in sorted(receivers[connector]):
                edges.append((source, target, connector))
    return sorted(edges)


def _find_cycle(edges):
    graph = {}
    for source, target, _ in edges:
        graph.setdefault(source, []).append(target)
    visiting, done = set(), set()

    def visit(node, path):
        if node in visiting:
            return path[path.index(node):] + [node]
        if node in done:
            return None
        visiting.add(node)
        for nxt in graph.get(node, []):
            found = visit(nxt, path + [node])
            if found:
                return found
        visiting.discard(node)
        done.add(node)
        return None

    for node in sorted(graph):
        found = visit(node, [])
        if found:
            return found
    return None


def validate_config(config):
    """Return (errors, warnings) for a parsed Collector config."""
    errors, warnings = [], []
    config = dict(config or {})
    connectors = dict(config.get("connectors") or {})
    pipelines = dict((config.get("service") or {}).get("pipelines") or {})
    if not pipelines:
        errors.append("no service.pipelines defined")
        return errors, warnings

    for name, definition in sorted(connectors.items()):
        if _is_forward(name) and definition:
            errors.append(
                f"{name}: forward connector is zero-configuration; "
                f"unexpected config keys {sorted(definition)}"
            )

    exporters, receivers = {}, {}
    for name, pipeline in sorted(pipelines.items()):
        if _signal(name) not in SIGNALS:
            errors.append(f"pipeline {name}: unknown signal {_signal(name)!r}")
        pipeline = pipeline or {}
        for component in pipeline.get("exporters") or []:
            if _is_forward(component):
                exporters.setdefault(str(component), []).append(name)
        for component in pipeline.get("receivers") or []:
            if _is_forward(component):
                receivers.setdefault(str(component), []).append(name)

    for connector in sorted(set(exporters) | set(receivers)):
        sources = exporters.get(connector, [])
        targets = receivers.get(connector, [])
        if sources and not targets:
            errors.append(
                f"{connector}: used as exporter in {sources} but as "
                "receiver nowhere; forwarded data would be dropped"
            )
        if targets and not sources:
            errors.append(
                f"{connector}: used as receiver in {targets} but as "
                "exporter nowhere; it has no source pipeline"
            )
        signals = {_signal(p) for p in sources + targets}
        if len(signals) > 1:
            errors.append(
                f"{connector}: forward connector cannot change signal "
                f"type, but connects {sorted(signals)} pipelines"
            )
        if set(sources) & set(targets):
            errors.append(
                f"{connector}: pipeline(s) {sorted(set(sources) & set(targets))} "
                "both export to and receive from it (self-loop)"
            )

    cycle = _find_cycle(topology_edges(config))
    if cycle:
        errors.append("forwarding cycle: " + " -> ".join(cycle))
    return errors, warnings
