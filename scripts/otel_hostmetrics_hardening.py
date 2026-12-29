#!/usr/bin/env python3
"""OTel hostmetricsreceiver containerized-agent hardening (#27215).

In a container the hostmetrics receiver must read the host through
one shared ``root_path`` (conventionally ``/hostfs``) on every
instance, filesystem scraping belongs in its own instance so its
mount churn does not stall the other scrapers, ``autofs`` mounts
must be excluded (scraping one triggers a mount storm), and the
``hwmon`` scraper is only meaningful when ``/sys`` is mounted in
full -- a partial ``/sys`` silently reports no sensors.
"""

from __future__ import annotations

import sys

EXPECTED_ROOT_PATH = "/hostfs"


def _scrapers(body: dict) -> dict:
    return body.get("scrapers") or {}


def validate_config(config: dict, mounts: list[str]) -> list[str]:
    findings: list[str] = []
    receivers = config.get("receivers") or {}
    instances = {
        n: (b or {})
        for n, b in receivers.items()
        if n == "hostmetrics" or n.startswith("hostmetrics/")
    }
    if not instances:
        return ["no hostmetrics receiver in config"]
    root_paths = {b.get("root_path") for b in instances.values()}
    if root_paths != {EXPECTED_ROOT_PATH}:
        findings.append(
            f"root_path must be {EXPECTED_ROOT_PATH} on every instance, "
            f"got {sorted(str(p) for p in root_paths)}"
        )
    for name, body in instances.items():
        scrapers = _scrapers(body)
        fs = scrapers.get("filesystem")
        if fs is not None:
            if len(scrapers) > 1:
                findings.append(
                    f"{name}: filesystem scraper shares an instance with "
                    f"{sorted(set(scrapers) - {'filesystem'})}; split it into "
                    "its own hostmetrics/disk instance"
                )
            excluded = fs.get("exclude_fs_types") or []
            if "autofs" not in excluded:
                findings.append(
                    f"{name}: filesystem scraper does not exclude autofs; "
                    "scraping an autofs mount triggers a mount storm"
                )
        if "hwmon" in scrapers and "/sys" not in mounts:
            findings.append(
                f"{name}: hwmon scraper enabled without a full /sys mount; "
                "sensors silently report nothing"
            )
    return findings


def main() -> int:
    good = {
        "receivers": {
            "hostmetrics": {
                "root_path": "/hostfs",
                "scrapers": {"cpu": {}, "memory": {}},
            },
            "hostmetrics/disk": {
                "root_path": "/hostfs",
                "scrapers": {"filesystem": {"exclude_fs_types": ["autofs", "tmpfs"]}},
            },
        }
    }
    assert validate_config(good, ["/hostfs", "/sys"]) == []
    bad = {"receivers": {"hostmetrics": {"scrapers": {"filesystem": {}, "cpu": {}}}}}
    assert len(validate_config(bad, [])) == 3
    print("otel_hostmetrics_hardening self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
