#!/usr/bin/env python3
"""OTel Collector otlphttp -> otlp_http migration audit (#27372).

The Collector renamed the ``otlphttp`` exporter to ``otlp_http``;
the old alias is deprecated.  This audit flags any remaining alias
(exporter definitions and pipeline references) and requires the
renamed exporter to state its encoding, compression, and
sending_queue bounds explicitly instead of inheriting defaults
that can silently buffer without limit.
"""

import re
import sys

_ENCODINGS = {"proto", "json"}
_COMPRESSIONS = {"gzip", "none", "snappy", "zstd", "lz4", "deflate"}
_MAX_QUEUE_SIZE = 100_000
_MAX_CONSUMERS = 64
_DEPRECATED = re.compile(r"\botlphttp\b")


def _is_deprecated_name(name):
    return name == "otlphttp" or name.startswith("otlphttp/")


def _is_current_name(name):
    return name == "otlp_http" or name.startswith("otlp_http/")


def audit_exporter(name, config):
    """Return violations for one exporter definition."""
    errors = []
    if _is_deprecated_name(name):
        errors.append(
            f"exporter {name!r}: deprecated otlphttp alias; rename to otlp_http"
        )
        return errors
    if not _is_current_name(name):
        return errors
    config = config or {}
    if not isinstance(config, dict):
        return [f"exporter {name!r}: config must be a mapping"]
    encoding = config.get("encoding")
    if encoding is None:
        errors.append(f"exporter {name!r}: encoding must be explicit (proto or json)")
    elif str(encoding).lower() not in _ENCODINGS:
        errors.append(f"exporter {name!r}: encoding {encoding!r} must be proto or json")
    compression = config.get("compression")
    if compression is None:
        errors.append(f"exporter {name!r}: compression must be explicit")
    elif str(compression).lower() not in _COMPRESSIONS:
        errors.append(
            f"exporter {name!r}: compression {compression!r} "
            f"must be one of {sorted(_COMPRESSIONS)}"
        )
    queue = config.get("sending_queue")
    if not isinstance(queue, dict):
        errors.append(
            f"exporter {name!r}: sending_queue bounds must be "
            "explicit (enabled, num_consumers, queue_size)"
        )
        return errors
    if queue.get("enabled") is not True:
        errors.append(
            f"exporter {name!r}: sending_queue.enabled must be "
            "explicitly true so backpressure is bounded"
        )
    consumers = queue.get("num_consumers")
    if (
        isinstance(consumers, bool)
        or not isinstance(consumers, int)
        or not 1 <= consumers <= _MAX_CONSUMERS
    ):
        errors.append(
            f"exporter {name!r}: sending_queue.num_consumers "
            f"must be an integer in [1, {_MAX_CONSUMERS}]"
        )
    size = queue.get("queue_size")
    if (
        isinstance(size, bool)
        or not isinstance(size, int)
        or not 1 <= size <= _MAX_QUEUE_SIZE
    ):
        errors.append(
            f"exporter {name!r}: sending_queue.queue_size "
            f"must be an integer in [1, {_MAX_QUEUE_SIZE}]"
        )
    return errors


def audit_config(config):
    """Audit a parsed Collector config mapping."""
    errors = []
    config = config or {}
    exporters = config.get("exporters") or {}
    for name, exporter_config in exporters.items():
        errors += audit_exporter(str(name), exporter_config)
    pipelines = (config.get("service") or {}).get("pipelines") or {}
    for pipeline, body in pipelines.items():
        for ref in (body or {}).get("exporters") or []:
            if _is_deprecated_name(str(ref)):
                errors.append(
                    f"pipeline {pipeline!r}: references deprecated "
                    f"otlphttp exporter {ref!r}; rename to otlp_http"
                )
            elif _is_current_name(str(ref)) and str(ref) not in exporters:
                errors.append(f"pipeline {pipeline!r}: exporter {ref!r} is not defined")
    return errors


def audit_text(text):
    """Flag deprecated alias spellings in raw template text."""
    errors = []
    for lineno, line in enumerate(str(text).splitlines(), 1):
        if _DEPRECATED.search(line):
            errors.append(
                f"line {lineno}: deprecated otlphttp alias; rename to otlp_http"
            )
    return errors


def main():
    good = {
        "exporters": {
            "otlp_http": {
                "encoding": "proto",
                "compression": "gzip",
                "sending_queue": {
                    "enabled": True,
                    "num_consumers": 4,
                    "queue_size": 1000,
                },
            }
        },
        "service": {"pipelines": {"traces": {"exporters": ["otlp_http"]}}},
    }
    assert audit_config(good) == []
    assert audit_text("exporters:\n  otlphttp:\n")
    assert audit_text("exporters:\n  otlp_http:\n") == []
    print("otel_otlphttp_migration_audit: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
