#!/usr/bin/env python3
"""Set or verify a domain's registrar nameservers at Porkbun.

Operator script argument contract (#3352): every flag is declared
below with allow_abbrev=False and validated before any network call.
Unknown flags, stray positionals, or missing values exit 2.

Credentials come from the environment only (PORKBUN_API_KEY,
PORKBUN_SECRET_KEY); they are never printed and never taken from argv.

Modes:
  apply  POST /domain/updateNs/<domain> with the --ns list,
         sending an Idempotency-Key, then poll /domain/getNs/<domain>
         until the read-back set equals the requested set or
         --timeout expires. Exit 0 on verified match, 1 otherwise.
  check  POST /domain/getNs/<domain> and compare against --ns.
         Exit 0 on match, 1 on mismatch. No writes.

Nameserver lists are compared as SETS: an NS RRset is unordered
(RFC 2181) and Porkbun's getNs read-back order is not the order the
nameservers were submitted in (observed live 2026-12-24: the
four Porkbun servers read back rotated on both cutover domains).
An ordered comparison would report a successful flip as a timeout.

The API key used MUST be allow-listed for the domain at
porkbun.com/account/api; the fleet's staged key was scoped to
security.cab only until Drew extended it to both cutover domains on
2026-12-24 (read access verified live the same day).
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
import urllib.request
import urllib.error
import uuid

API_BASE = "https://api.porkbun.com/api/json/v3"


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(
        prog="update_ns.py",
        description="Set or verify registrar nameservers via the Porkbun API.",
        allow_abbrev=False,
    )
    p.add_argument("--mode", choices=("apply", "check"), required=True)
    p.add_argument("--domain", required=True)
    p.add_argument(
        "--ns",
        action="append",
        required=True,
        help="Nameserver hostname; repeat once per server, in order.",
    )
    p.add_argument(
        "--timeout",
        type=int,
        default=900,
        help="Seconds to poll for read-back match in apply mode (default 900).",
    )
    return p


def api(path: str, key: str, secret: str, extra: dict | None = None) -> dict:
    body = {"apikey": key, "secretapikey": secret}
    if extra:
        body.update(extra)
    req = urllib.request.Request(
        f"{API_BASE}{path}",
        data=json.dumps(body).encode(),
        headers={
            "Content-Type": "application/json",
            "Idempotency-Key": str(uuid.uuid4()),
        },
    )
    try:
        with urllib.request.urlopen(req, timeout=60) as r:
            return json.loads(r.read().decode())
    except urllib.error.HTTPError as e:
        try:
            return json.loads(e.read().decode())
        except Exception:
            return {"status": "ERROR", "message": f"HTTP {e.code}"}


def get_ns(domain: str, key: str, secret: str) -> list[str] | None:
    res = api(f"/domain/getNs/{domain}", key, secret)
    if res.get("status") != "SUCCESS":
        print(f"getNs failed: {res.get('message', res)}", file=sys.stderr)
        return None
    return [str(x).lower().rstrip(".") for x in res.get("ns", [])]


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    key = os.environ.get("PORKBUN_API_KEY", "")
    secret = os.environ.get("PORKBUN_SECRET_KEY", "")
    if not key or not secret:
        print("PORKBUN_API_KEY / PORKBUN_SECRET_KEY not set", file=sys.stderr)
        return 2
    want = [s.lower().rstrip(".") for s in args.ns]

    if args.mode == "check":
        got = get_ns(args.domain, key, secret)
        if got is None:
            return 1
        print(f"{args.domain} nameservers: {got}")
        return 0 if sorted(got) == sorted(want) else 1

    res = api(f"/domain/updateNs/{args.domain}", key, secret, {"ns": want})
    if res.get("status") != "SUCCESS":
        print(f"updateNs failed: {res.get('message', res)}", file=sys.stderr)
        return 1
    print(f"updateNs accepted for {args.domain}; polling read-back...")
    deadline = time.time() + args.timeout
    while time.time() < deadline:
        got = get_ns(args.domain, key, secret)
        if got is not None and sorted(got) == sorted(want):
            print(f"verified: {args.domain} nameservers = {got}")
            return 0
        time.sleep(20)
    print(
        f"timeout: read-back {got} != requested {want}", file=sys.stderr
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
