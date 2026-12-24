#!/usr/bin/env python3
"""Validate prometheusremotewriteexporter config (#27478).

Grounded in the PRW translation/WAL research supplement (batch
21513-b317, cells G418-G420). ``validate_config`` returns
``(errors, warnings)`` for one exporter config mapping:

* Reserved remote-write headers must not appear in
  ``include_metadata_keys``: those keys become HTTP headers on the
  remote-write request, and a metadata key colliding with a reserved
  header (Content-Type, Content-Encoding, X-Prometheus-Remote-Write-
  Version, User-Agent, Authorization, Host, Content-Length) either
  breaks the request or smuggles a header past the exporter.
* With the WAL (sending_queue storage) enabled, metadata is not
  persisted with queued batches, so ``include_metadata_keys`` is
  silently dropped for WAL-replayed data: warn, do not error.
* ``translation_strategy`` must be a known strategy; precedence:
  an explicit ``resource_constant_labels`` entry wins over the
  strategy's default label handling for the same label, and setting
  ``UnderscoreEscapingWithSuffixes`` while also disabling suffixes
  via ``add_metric_suffixes: false`` is contradictory. Unknown
  strategies are errors (a typo silently falls back upstream).
* WAL enabled without a storage directory is an error: the queue
  would have nowhere durable to write.
"""

RESERVED_HEADERS = {
    "content-type",
    "content-encoding",
    "content-length",
    "x-prometheus-remote-write-version",
    "user-agent",
    "authorization",
    "host",
}
STRATEGIES = {
    "UnderscoreEscapingWithSuffixes",
    "UnderscoreEscapingWithoutSuffixes",
    "NoUTF8EscapingWithSuffixes",
    "NoTranslation",
}


def validate_config(config):
    errors = []
    warnings = []
    config = dict(config or {})

    keys = config.get("include_metadata_keys") or []
    for key in keys:
        if str(key).strip().lower() in RESERVED_HEADERS:
            errors.append(
                f"include_metadata_keys contains reserved remote-write "
                f"header {key!r}"
            )
    if len({str(k).lower() for k in keys}) != len(keys):
        errors.append("include_metadata_keys contains duplicates")

    queue = config.get("sending_queue") or {}
    wal = queue.get("storage") or config.get("wal") or {}
    wal_enabled = bool(wal) and wal.get("enabled", True)
    if wal_enabled:
        if keys:
            warnings.append(
                "WAL enabled: include_metadata_keys metadata is not "
                "persisted with queued batches and will be dropped on "
                "WAL replay"
            )
        if not (wal.get("directory") or wal.get("dir")):
            errors.append("WAL enabled without a storage directory")

    strategy = config.get("translation_strategy")
    if strategy is not None and strategy not in STRATEGIES:
        errors.append(
            f"unknown translation_strategy {strategy!r}; expected one of "
            f"{sorted(STRATEGIES)}"
        )
    if strategy == "UnderscoreEscapingWithSuffixes" and (
        config.get("add_metric_suffixes") is False
    ):
        errors.append(
            "translation_strategy UnderscoreEscapingWithSuffixes "
            "contradicts add_metric_suffixes: false; use "
            "UnderscoreEscapingWithoutSuffixes"
        )
    if strategy == "NoTranslation" and config.get("resource_constant_labels"):
        warnings.append(
            "resource_constant_labels take precedence over "
            "translation_strategy NoTranslation for the labels they name; "
            "other resource attributes are not translated"
        )
    labels = config.get("resource_constant_labels") or {}
    if isinstance(labels, dict):
        for name in labels:
            if str(name).strip().lower() in RESERVED_HEADERS:
                errors.append(
                    f"resource_constant_labels name {name!r} collides with "
                    "a reserved remote-write header"
                )
    return errors, warnings


def main(argv=None):
    print("otel-prw-exporter-lint: import validate_config; no tree scan")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
