#!/usr/bin/env python3
"""Lint Prometheus scrape configs for bounded ingestion (code#24133).

Oracle: a scrape config is compliant iff every job in `scrape_configs`
  1. sets a positive integer `sample_limit` (bounds samples per scrape), and
  2. sets a positive integer `label_limit` (bounds labels per sample), and
  3. has no `labelmap` relabel rule (in `relabel_configs` or
     `metric_relabel_configs`, at job level or inside any discovery block)
     whose `regex` is a catch-all (`.*`, `(.+)`, ...) applied to
     unconstrained cloud/Kubernetes annotation label families
     (`__meta_kubernetes_*_annotation_*`, `__meta_ec2_*`, `__meta_gce_*`)
     without a narrowing `regex` — such rules copy arbitrary annotation
     keys into labels and explode cardinality,
  4. sets a positive `body_size_limit` (bounds response bytes per scrape)
     and a positive integer `label_value_length_limit` (bounds label
     value length) — code#24881,
  5. does not set `honor_labels: true` unless the job is a federation or
     Pushgateway job (honored labels can overwrite the job/instance
     identity labels and collide with local series) — code#24881, and
  6. has an effective `scrape_timeout` no larger than its effective
     `scrape_interval` (job value, else the `global:` value, else the
     Prometheus defaults 10s / 1m) — Prometheus rejects a config whose
     timeout exceeds its interval — code#24881.

Usage: check_prometheus_limits.py <prometheus.yml> [more.yml ...]
Exit 0 = all files compliant; 1 = violations found; 2 = parse/usage error.
Requires PyYAML.
"""

import re
import sys

try:
    import yaml
except ImportError:  # pragma: no cover
    print("error: PyYAML is required (pip install pyyaml)", file=sys.stderr)
    sys.exit(2)

CATCH_ALL = re.compile(r"^\(?\.[\*\+]\)?$")
ANNOTATION_FAMILY = re.compile(
    r"__meta_(kubernetes_\w+_annotation|ec2|gce|azure|openstack)_"
)


def iter_relabel_rules(node, path=""):
    """Yield (path, rule) for every relabel rule dict under node."""
    if isinstance(node, dict):
        for key, value in node.items():
            if key in ("relabel_configs", "metric_relabel_configs") and isinstance(
                value, list
            ):
                for i, rule in enumerate(value):
                    if isinstance(rule, dict):
                        yield f"{path}.{key}[{i}]", rule
            else:
                yield from iter_relabel_rules(value, f"{path}.{key}")
    elif isinstance(node, list):
        for i, item in enumerate(node):
            yield from iter_relabel_rules(item, f"{path}[{i}]")


DURATION_RE = re.compile(r"^(\d+)(ms|s|m|h|d|w|y)$")
DURATION_SCALE = {
    "ms": 0.001,
    "s": 1.0,
    "m": 60.0,
    "h": 3600.0,
    "d": 86400.0,
    "w": 604800.0,
    "y": 31536000.0,
}
SIZE_RE = re.compile(r"^(\d+(?:\.\d+)?)\s*(B|KB|MB|GB|kB|KiB|MiB|GiB)?$", re.I)
SIZE_SCALE = {
    "b": 1.0,
    "kb": 1000.0,
    "kib": 1024.0,
    "mb": 1000.0**2,
    "mib": 1024.0**2,
    "gb": 1000.0**3,
    "gib": 1024.0**3,
}
DEFAULT_SCRAPE_INTERVAL = 60.0
DEFAULT_SCRAPE_TIMEOUT = 10.0


def parse_duration(value):
    """Seconds for a Prometheus duration (bare number = seconds)."""
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    if isinstance(value, str):
        m = DURATION_RE.match(value.strip())
        if m:
            return int(m.group(1)) * DURATION_SCALE[m.group(2)]
    return None


def parse_size(value):
    """Bytes for a Prometheus size limit (bare number = bytes)."""
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return float(value)
    if isinstance(value, str):
        m = SIZE_RE.match(value.strip())
        if m:
            unit = (m.group(2) or "B").lower()
            return float(m.group(1)) * SIZE_SCALE[unit]
    return None


def is_federation_or_pushgateway(job):
    name = str(job.get("job_name", "")).lower()
    if "federat" in name or "pushgateway" in name:
        return True
    if str(job.get("metrics_path", "")).rstrip("/").endswith("/federate"):
        return True
    for block in job.get("static_configs") or []:
        if isinstance(block, dict):
            for target in block.get("targets") or []:
                if "pushgateway" in str(target).lower():
                    return True
    return False


def check_file(path):
    violations = []
    try:
        with open(path, encoding="utf-8") as fh:
            doc = yaml.safe_load(fh)
    except Exception as exc:  # parse error is a lint failure with exit 2 semantics
        print(f"{path}: PARSE ERROR: {exc}")
        return None
    if not isinstance(doc, dict) or not isinstance(doc.get("scrape_configs"), list):
        return [f"{path}: no scrape_configs list found"]
    global_cfg = doc.get("global") or {}
    global_interval = parse_duration(global_cfg.get("scrape_interval"))
    if global_interval is None:
        global_interval = DEFAULT_SCRAPE_INTERVAL
    global_timeout = parse_duration(global_cfg.get("scrape_timeout"))
    if global_timeout is None:
        global_timeout = DEFAULT_SCRAPE_TIMEOUT
    if global_timeout > global_interval:
        violations.append(
            f"{path}: global: scrape_timeout ({global_timeout:g}s) exceeds "
            f"scrape_interval ({global_interval:g}s); Prometheus rejects "
            "timeout > interval"
        )
    for idx, job in enumerate(doc["scrape_configs"]):
        if not isinstance(job, dict):
            violations.append(f"{path}: scrape_configs[{idx}] is not a mapping")
            continue
        name = job.get("job_name", f"#{idx}")
        for field in ("sample_limit", "label_limit", "label_value_length_limit"):
            value = job.get(field)
            if not isinstance(value, int) or isinstance(value, bool) or value <= 0:
                violations.append(
                    f"{path}: job '{name}': {field} must be a positive integer "
                    f"(got {value!r}); unbounded {field} risks cardinality/memory blowup"
                )
        body_size = parse_size(job.get("body_size_limit"))
        if body_size is None or body_size <= 0:
            violations.append(
                f"{path}: job '{name}': body_size_limit must be a positive size "
                f"(got {job.get('body_size_limit')!r}); an unbounded response "
                "body risks memory blowup on a hostile or broken target"
            )
        if job.get("honor_labels") is True and not is_federation_or_pushgateway(job):
            violations.append(
                f"{path}: job '{name}': honor_labels: true is only allowed on "
                "federation/Pushgateway jobs; elsewhere it lets target labels "
                "overwrite job/instance identity labels"
            )
        interval = parse_duration(job.get("scrape_interval"))
        if interval is None:
            interval = global_interval
        timeout = parse_duration(job.get("scrape_timeout"))
        if timeout is None:
            timeout = global_timeout
        if timeout > interval:
            violations.append(
                f"{path}: job '{name}': scrape_timeout ({timeout:g}s) exceeds "
                f"scrape_interval ({interval:g}s); Prometheus rejects "
                "timeout > interval"
            )
        for rpath, rule in iter_relabel_rules(job, f"job '{name}'"):
            if rule.get("action", "replace") != "labelmap":
                continue
            regex = str(rule.get("regex", "(.*)"))
            labels = rule.get("source_labels") or []
            broad = any(ANNOTATION_FAMILY.search(str(l)) for l in labels)
            if broad and CATCH_ALL.match(regex.strip()):
                violations.append(
                    f"{path}: {rpath}: labelmap with catch-all regex {regex!r} over "
                    f"unconstrained annotation labels {labels!r} copies arbitrary "
                    "annotation keys into labels; narrow the regex or drop the rule"
                )
    return violations


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 2
    failed = False
    for path in argv[1:]:
        violations = check_file(path)
        if violations is None:
            return 2
        for v in violations:
            print(v)
        if violations:
            failed = True
        else:
            print(f"{path}: OK")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
