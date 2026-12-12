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
     keys into labels and explode cardinality.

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
    for idx, job in enumerate(doc["scrape_configs"]):
        if not isinstance(job, dict):
            violations.append(f"{path}: scrape_configs[{idx}] is not a mapping")
            continue
        name = job.get("job_name", f"#{idx}")
        for field in ("sample_limit", "label_limit"):
            value = job.get(field)
            if not isinstance(value, int) or isinstance(value, bool) or value <= 0:
                violations.append(
                    f"{path}: job '{name}': {field} must be a positive integer "
                    f"(got {value!r}); unbounded {field} risks cardinality/memory blowup"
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
