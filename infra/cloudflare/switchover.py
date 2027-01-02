#!/usr/bin/env python3
"""Dual-account DNS switchover: flip a subzone's parent NS records.

Operator script argument contract (#3352): every flag is declared
in argparse with allow_abbrev=False and validated before any
network call. Unknown/abbreviated flags and stray positionals
exit 2. Dry-run is the default; --execute is required to change
DNS. The API token is read from the environment variable named
by --token-env (default CLOUDFLARE_API_TOKEN); its value is
never printed. See DUAL-ACCOUNT.md (#37268).

Exit codes: 0 ok/dry-run printed, 2 usage, 3 refused (target
nameservers not answering, or parent zone/records not found).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import socket
import sys
import urllib.request

API = "https://api.cloudflare.com/client/v4"
SUBZONE_RE = re.compile(
    r"^[a-z0-9-]+\.(developing\.today|developing-today\.com|security\.cab)$"
)
NS_RE = re.compile(r"^[a-z0-9-]+\.ns\.cloudflare\.com$")


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("--subzone", required=True,
                        help="delegated subzone, e.g. ai.developing.today")
    parser.add_argument("--parent-zone-id", required=True,
                        help="Cloudflare zone id of the parent zone")
    parser.add_argument("--nameserver", action="append", required=True,
                        dest="nameservers",
                        help="target nameserver (repeat, at least two)")
    parser.add_argument("--token-env", default="CLOUDFLARE_API_TOKEN",
                        help="env var holding the API token (name only)")
    parser.add_argument("--execute", action="store_true",
                        help="apply the NS flip (default: dry-run)")
    args = parser.parse_args(argv)
    if not SUBZONE_RE.match(args.subzone):
        parser.error(f"--subzone {args.subzone!r} is not a delegatable subzone")
    if len(args.nameservers) < 2:
        parser.error("at least two --nameserver values are required")
    for ns in args.nameservers:
        if not NS_RE.match(ns):
            parser.error(f"--nameserver {ns!r} is not a Cloudflare nameserver")
    if not re.fullmatch(r"[0-9a-f]{32}", args.parent_zone_id):
        parser.error("--parent-zone-id must be a 32-char hex zone id")
    return args


def plan(args: argparse.Namespace) -> dict:
    """The exact change, as data. Oracle for the unit tests."""
    return {
        "subzone": args.subzone,
        "parent_zone_id": args.parent_zone_id,
        "set_ns_records": sorted(args.nameservers),
        "execute": bool(args.execute),
    }


def nameservers_answer(nameservers: list[str]) -> bool:
    return all(_resolves(ns) for ns in nameservers)


def _resolves(host: str) -> bool:
    try:
        socket.getaddrinfo(host, 53, proto=socket.IPPROTO_UDP)
        return True
    except OSError:
        return False


def api(token: str, method: str, path: str, body: dict | None = None) -> dict:
    req = urllib.request.Request(
        API + path,
        method=method,
        data=json.dumps(body).encode() if body else None,
        headers={"Authorization": f"Bearer {token}",
                 "Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read())


def execute(args: argparse.Namespace, token: str) -> int:
    if not nameservers_answer(args.nameservers):
        print("refused: target nameservers do not resolve", file=sys.stderr)
        return 3
    label = args.subzone.split(".")[0]
    existing = api(token, "GET",
                   f"/zones/{args.parent_zone_id}/dns_records"
                   f"?type=NS&name={args.subzone}")
    if not existing.get("success"):
        print("refused: parent NS lookup failed", file=sys.stderr)
        return 3
    for record in existing.get("result", []):
        api(token, "DELETE",
            f"/zones/{args.parent_zone_id}/dns_records/{record['id']}")
    for ns in sorted(args.nameservers):
        created = api(token, "POST",
                      f"/zones/{args.parent_zone_id}/dns_records",
                      {"type": "NS", "name": label, "content": ns, "ttl": 3600})
        if not created.get("success"):
            print(f"refused: creating NS {ns} failed", file=sys.stderr)
            return 3
    print(json.dumps(plan(args), indent=2))
    return 0


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    if not args.execute:
        print(json.dumps(plan(args), indent=2))
        print("dry-run: pass --execute to flip the parent NS records")
        return 0
    token = os.environ.get(args.token_env, "")
    if not token:
        print(f"refused: ${args.token_env} is empty", file=sys.stderr)
        return 3
    return execute(args, token)


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
