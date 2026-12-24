"""OpenTelemetry Collector prometheusexporter config lint (#27447).

Grounded in doc/20261217202804_research_supplement-otel-prometheus-
exporter-scrape-target-info/README.md: scrape intervals must be
strictly shorter than metric_expiration (default 5m) or series go
stale between scrapes; exemplars require enable_open_metrics and only
exist for histograms and monotonic sums; resource attributes land on
target_info by default, while resource_to_telemetry_conversion
promotes them onto every series (cardinality cost), and const_labels
never applies to target_info.
"""

import re

DEFAULT_METRIC_EXPIRATION = "5m"
EXEMPLAR_TYPES = {"histogram", "monotonic_sum"}
_LABEL_RE = re.compile(r"^[a-zA-Z_][a-zA-Z0-9_]*$")
_NAMESPACE_RE = re.compile(r"^[a-zA-Z_:][a-zA-Z0-9_:]*$")
_DURATION_RE = re.compile(r"^(\d+(?:\.\d+)?)(ms|s|m|h)$")
_UNIT_SECONDS = {"ms": 0.001, "s": 1.0, "m": 60.0, "h": 3600.0}


def parse_duration(value):
    """Parse a Go-style single-unit duration into seconds (float)."""
    if isinstance(value, (int, float)):
        return float(value)
    m = _DURATION_RE.match(str(value).strip())
    if not m:
        raise ValueError(f"invalid duration: {value!r}")
    return float(m.group(1)) * _UNIT_SECONDS[m.group(2)]


def lint_exporter(config, *, scrape_interval=None, exemplar_types=()):
    """Lint a prometheusexporter config mapping.

    Returns [(level, code, message), ...] with level "error"/"warning".
    ``scrape_interval`` (duration string or seconds) is the Prometheus
    scrape interval for this exporter; ``exemplar_types`` names the
    metric types the pipeline expects exemplars for.
    """
    findings = []

    def error(code, msg):
        findings.append(("error", code, msg))

    def warn(code, msg):
        findings.append(("warning", code, msg))

    endpoint = config.get("endpoint")
    if not endpoint:
        error("endpoint-required", "endpoint is required (host:port)")
    else:
        host, sep, port = str(endpoint).rpartition(":")
        if not sep or not host or not port.isdigit() or not 1 <= int(port) <= 65535:
            error(
                "endpoint-invalid",
                f"endpoint must be host:port with a valid port: {endpoint!r}",
            )

    expiration_raw = config.get("metric_expiration", DEFAULT_METRIC_EXPIRATION)
    try:
        expiration = parse_duration(expiration_raw)
    except ValueError:
        error(
            "metric-expiration-invalid",
            f"metric_expiration is not a duration: {expiration_raw!r}",
        )
        expiration = None
    if expiration is not None and expiration <= 0:
        error("metric-expiration-invalid", "metric_expiration must be positive")
        expiration = None
    if scrape_interval is not None and expiration is not None:
        scrape = parse_duration(scrape_interval)
        if scrape >= expiration:
            error(
                "scrape-vs-expiration",
                f"scrape interval ({scrape:g}s) must be strictly "
                f"shorter than metric_expiration ({expiration:g}s) "
                "or series expire between scrapes",
            )
        elif scrape * 2 > expiration:
            warn(
                "scrape-vs-expiration-tight",
                f"scrape interval ({scrape:g}s) leaves less than one "
                f"missed scrape before metric_expiration "
                f"({expiration:g}s) evicts series",
            )

    open_metrics = bool(config.get("enable_open_metrics", False))
    if exemplar_types and not open_metrics:
        error(
            "exemplars-require-open-metrics",
            "exemplars are only exported with enable_open_metrics: true",
        )
    bad_types = sorted(set(exemplar_types) - EXEMPLAR_TYPES)
    if bad_types:
        error(
            "exemplar-types",
            "exemplars only exist for histograms and monotonic "
            f"sums, not: {', '.join(bad_types)}",
        )

    conversion = config.get("resource_to_telemetry_conversion") or {}
    conversion_on = (
        bool(conversion.get("enabled", False))
        if isinstance(conversion, dict)
        else bool(conversion)
    )
    const_labels = config.get("const_labels") or {}
    if conversion_on:
        warn(
            "resource-promotion-cardinality",
            "resource_to_telemetry_conversion promotes resource "
            "attributes onto every series instead of target_info; "
            "budget the label cardinality",
        )
    if const_labels:
        for key in const_labels:
            if not _LABEL_RE.match(str(key)):
                error(
                    "const-label-name",
                    f"const_labels key is not a valid Prometheus label name: {key!r}",
                )
            if key in ("job", "instance"):
                error(
                    "const-label-reserved",
                    f"const_labels must not shadow the scrape "
                    f"label {key!r} (target_info joins key on it)",
                )
        if not conversion_on:
            warn(
                "const-labels-exclude-target-info",
                "const_labels applies to every metric except "
                "target_info; do not expect it on the join target",
            )

    namespace = config.get("namespace")
    if namespace and not _NAMESPACE_RE.match(str(namespace)):
        error(
            "namespace-invalid",
            f"namespace is not a valid metric-name prefix: {namespace!r}",
        )
    return findings
