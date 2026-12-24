#!/usr/bin/env python3
"""OTel Collector otlpexporter config guard (#27339).

Validates two failure classes from the b305 research supplement:
- ``tls.insecure: true`` on a non-loopback endpoint silently downgrades
  exporter traffic to plaintext; only loopback endpoints may use it.
- ``sending_queue`` bounds unchecked against the collector memory limit:
  a full queue (queue_size x per-item bytes) must fit inside a bounded
  fraction of the memory limit, and consumer count must be sane.
"""

from __future__ import annotations

import ipaddress
import sys
from urllib.parse import urlparse

LOOPBACK_HOSTS = {"localhost"}
MAX_QUEUE_MEMORY_FRACTION = 0.5
MAX_CONSUMERS = 64


def _is_loopback(host: str) -> bool:
    if host in LOOPBACK_HOSTS:
        return True
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return False


def validate_exporter(cfg: dict, memory_limit_bytes: int) -> list[str]:
    """Return a list of violation strings; empty means the config passes."""
    errors: list[str] = []
    endpoint = cfg.get("endpoint", "")
    if not endpoint:
        errors.append("endpoint is required")
        host = ""
    else:
        parsed = urlparse(endpoint if "://" in endpoint else f"//{endpoint}")
        host = parsed.hostname or ""
        if not host:
            errors.append(f"endpoint {endpoint!r} has no host")

    tls = cfg.get("tls") or {}
    if tls.get("insecure") and host and not _is_loopback(host):
        errors.append(
            f"tls.insecure: true on non-loopback endpoint host {host!r} "
            "downgrades exporter traffic to plaintext"
        )
    if tls.get("insecure_skip_verify") and host and not _is_loopback(host):
        errors.append(f"tls.insecure_skip_verify: true on non-loopback host {host!r}")

    queue = cfg.get("sending_queue") or {}
    if queue.get("enabled", True):
        queue_size = queue.get("queue_size")
        item_bytes = queue.get("avg_item_bytes")
        if queue_size is None:
            errors.append("sending_queue.queue_size must be set explicitly")
        elif not isinstance(queue_size, int) or queue_size <= 0:
            errors.append("sending_queue.queue_size must be a positive int")
        elif item_bytes is not None:
            if not isinstance(item_bytes, int) or item_bytes <= 0:
                errors.append("sending_queue.avg_item_bytes must be positive")
            elif memory_limit_bytes <= 0:
                errors.append("memory limit must be positive to bound queue")
            else:
                worst = queue_size * item_bytes
                budget = int(memory_limit_bytes * MAX_QUEUE_MEMORY_FRACTION)
                if worst > budget:
                    errors.append(
                        f"sending_queue worst case {worst} bytes exceeds "
                        f"{MAX_QUEUE_MEMORY_FRACTION:.0%} of memory limit "
                        f"({budget} bytes)"
                    )
        consumers = queue.get("num_consumers", 10)
        if not isinstance(consumers, int) or not 1 <= consumers <= MAX_CONSUMERS:
            errors.append(
                f"sending_queue.num_consumers must be within 1..{MAX_CONSUMERS}"
            )
    return errors


def main() -> int:
    good = {
        "endpoint": "https://collector.example.com:4317",
        "tls": {"insecure": False},
        "sending_queue": {
            "queue_size": 1000,
            "avg_item_bytes": 4096,
            "num_consumers": 10,
        },
    }
    errs = validate_exporter(good, memory_limit_bytes=512 * 1024 * 1024)
    print("otel_otlp_exporter_guard self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
