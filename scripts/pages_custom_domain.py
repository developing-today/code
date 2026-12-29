#!/usr/bin/env python3
"""GitHub Pages custom-domain cutover checker (code#1943 slice).

Pure core of the mcpx docs hostname cutover: an explicit CNAME takes
precedence over a wildcard, a wildcard pointed at Pages is a
takeover risk, account domain verification covers immediate
subdomains only, and HTTPS is enforced only once the certificate is
ready.  The DNS clicks themselves stay with the umbrella; this
module only judges a recorded DNS/Pages state and orders the steps.
"""

from __future__ import annotations

from dataclasses import dataclass


@dataclass(frozen=True)
class Record:
    name: str
    kind: str  # "CNAME", "A", "AAAA", "TXT"
    value: str

    def __post_init__(self) -> None:
        if not self.name or not self.value:
            raise ValueError("record needs name and value")
        if self.kind not in ("CNAME", "A", "AAAA", "TXT"):
            raise ValueError(f"unknown record kind {self.kind!r}")


def _norm(host: str) -> str:
    return host.strip().lower().rstrip(".")


def _wildcard_covering(host: str, records: list[Record]) -> Record | None:
    labels = host.split(".")
    for record in records:
        name = _norm(record.name)
        if name.startswith("*.") and host.endswith(name[1:]):
            # A wildcard covers exactly one label level.
            if len(labels) == len(name.split(".")):
                return record
    return None


def assess(
    hostname: str,
    records: list[Record],
    pages_target: str,
    verified_domains: list[str],
    cert_ready: bool = False,
    enforce_https: bool = False,
) -> dict:
    host = _norm(hostname)
    target = _norm(pages_target)
    explicit = [r for r in records if _norm(r.name) == host]
    errors: list[str] = []
    steps: list[str] = []

    is_apex = len(host.split(".")) == 2
    if is_apex:
        if any(r.kind == "CNAME" for r in explicit):
            errors.append("apex cannot carry a CNAME; use A/AAAA to Pages")
        elif not any(r.kind in ("A", "AAAA") for r in explicit):
            steps.append("add A/AAAA records for the apex")
    else:
        cname = next((r for r in explicit if r.kind == "CNAME"), None)
        if cname is not None:
            if _norm(cname.value) != target:
                errors.append(
                    f"explicit CNAME points at {_norm(cname.value)}, not {target}"
                )
        else:
            wildcard = _wildcard_covering(host, records)
            if wildcard is not None and _norm(wildcard.value).endswith(".github.io"):
                errors.append(
                    "wildcard points at GitHub Pages: subdomain takeover risk"
                )
            elif wildcard is not None:
                steps.append("add explicit CNAME (wildcard parking currently answers)")
            else:
                steps.append("add explicit CNAME to the Pages target")

    verified = {_norm(d) for d in verified_domains}
    parent = ".".join(host.split(".")[1:])
    if host in verified or parent in verified:
        pass  # verification covers the domain and immediate subdomains
    else:
        steps.append("verify the domain for the account (TXT challenge)")

    if enforce_https and not cert_ready:
        errors.append("enforce HTTPS only after the certificate is ready")
    elif cert_ready and not enforce_https:
        steps.append("enforce HTTPS")

    return {
        "hostname": host,
        "ready": not errors and not steps,
        "errors": errors,
        "steps": steps,
    }


def _self_check() -> None:
    records = [
        Record("*.drewrypope.com", "CNAME", "uixie.porkbun.com"),
        Record("mcpx.drewrypope.com", "CNAME", "dezren39.github.io"),
    ]
    result = assess(
        "mcpx.drewrypope.com",
        records,
        "dezren39.github.io",
        ["drewrypope.com"],
        cert_ready=True,
        enforce_https=True,
    )
    assert result["ready"], result
    print("pages_custom_domain self-check ok")


if __name__ == "__main__":
    _self_check()
