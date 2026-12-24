#!/usr/bin/env python3
"""Inspect, delete, or (re)create a domain's DNSSEC DS record at Porkbun.

Companion to update_ns.py; same operator-script contract (#3352):
every flag is declared below with allow_abbrev=False and validated
before any network call. Unknown flags, stray positionals, or missing
values exit 2.

Credentials come from the environment only (PORKBUN_API_KEY,
PORKBUN_SECRET_KEY); they are never printed and never taken from argv.

Endpoints (Porkbun API v3):
  POST /dns/getDnssecRecords/<domain>
       -> {"records": {"<id>": {"keyTag", "alg", "digestType",
       "digest", "pubKey"}}}
  POST /dns/deleteDnssecRecord/<domain>/<id>
  POST /dns/createDnssecRecord/<domain>
       body: {"keyTag", "algorithm", "digestType", "digest"}

Modes:
  check   List DS records for --domain. Read-only. Exit 0 on a
          successful read, 1 otherwise.
  delete  Delete every DS record whose key tag equals --keytag, then
          poll getDnssecRecords until none remain or --timeout
          expires. Exit 0 on verified absence, 1 otherwise. A domain
          with no matching record is already in the desired state
          and exits 0.
  create  Create the DS record described by --keytag / --algorithm /
          --digest-type / --digest (unless an identical record is
          already present), then poll until it appears. Exit 0 on
          verified presence, 1 otherwise. This is the rollback half:
          it restores developing.today's pre-flip DS (key tag 2371,
          digest in the cutover plan record, section 4).

The API key used MUST be allow-listed for the domain at
porkbun.com/account/api.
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
        prog="update_ds.py",
        description="Inspect, delete, or create a Porkbun DNSSEC DS record.",
        allow_abbrev=False,
    )
    p.add_argument("--mode", choices=("check", "delete", "create"), required=True)
    p.add_argument("--domain", required=True)
    p.add_argument("--keytag", type=int, help="DS key tag (delete/create).")
    p.add_argument("--algorithm", type=int, help="DS algorithm (create).")
    p.add_argument("--digest-type", type=int, help="DS digest type (create).")
    p.add_argument("--digest", help="DS digest, hex (create).")
    p.add_argument(
        "--timeout",
        type=int,
        default=900,
        help="Seconds to poll for read-back verification (default 900).",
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


def get_records(domain: str, key: str, secret: str) -> dict | None:
    res = api(f"/dns/getDnssecRecords/{domain}", key, secret)
    if res.get("status") != "SUCCESS":
        print(
            f"getDnssecRecords failed: {res.get('message', res)}",
            file=sys.stderr,
        )
        return None
    records = res.get("records") or {}
    if isinstance(records, list):  # tolerate a list-shaped response
        return {str(r.get("id", i)): r for i, r in enumerate(records)}
    return records


def describe(record_id: str, rec: dict) -> str:
    return (
        f"id={record_id} keyTag={rec.get('keyTag')} alg={rec.get('alg')} "
        f"digestType={rec.get('digestType')} digest={rec.get('digest')}"
    )


def matching(records: dict, keytag: int) -> list[tuple[str, dict]]:
    return [
        (rid, rec)
        for rid, rec in records.items()
        if str(rec.get("keyTag")) == str(keytag)
    ]


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    key = os.environ.get("PORKBUN_API_KEY", "")
    secret = os.environ.get("PORKBUN_SECRET_KEY", "")
    if not key or not secret:
        print("PORKBUN_API_KEY / PORKBUN_SECRET_KEY not set", file=sys.stderr)
        return 2

    if args.mode == "check":
        records = get_records(args.domain, key, secret)
        if records is None:
            return 1
        if not records:
            print(f"{args.domain}: no DS records")
            return 0
        for rid, rec in records.items():
            print(f"{args.domain}: {describe(rid, rec)}")
        return 0

    if args.keytag is None:
        print(f"--keytag is required for mode {args.mode}", file=sys.stderr)
        return 2

    if args.mode == "delete":
        records = get_records(args.domain, key, secret)
        if records is None:
            return 1
        targets = matching(records, args.keytag)
        if not targets:
            print(
                f"{args.domain}: no DS record with keyTag {args.keytag}; "
                "already absent"
            )
            return 0
        for rid, rec in targets:
            res = api(
                f"/dns/deleteDnssecRecord/{args.domain}/{rid}", key, secret
            )
            if res.get("status") != "SUCCESS":
                print(
                    f"deleteDnssecRecord failed for {describe(rid, rec)}: "
                    f"{res.get('message', res)}",
                    file=sys.stderr,
                )
                return 1
            print(f"deleted: {describe(rid, rec)}")
        deadline = time.time() + args.timeout
        while time.time() < deadline:
            records = get_records(args.domain, key, secret)
            if records is not None and not matching(records, args.keytag):
                print(
                    f"verified: no DS record with keyTag {args.keytag} "
                    f"on {args.domain}"
                )
                return 0
            time.sleep(20)
        print(
            f"timeout: DS record with keyTag {args.keytag} still present "
            f"on {args.domain}",
            file=sys.stderr,
        )
        return 1

    # mode == "create"
    missing = [
        name
        for name, val in (
            ("--algorithm", args.algorithm),
            ("--digest-type", args.digest_type),
            ("--digest", args.digest),
        )
        if val is None
    ]
    if missing:
        print(f"{', '.join(missing)} required for mode create", file=sys.stderr)
        return 2
    want_digest = str(args.digest).upper()
    records = get_records(args.domain, key, secret)
    if records is None:
        return 1
    for rid, rec in matching(records, args.keytag):
        if str(rec.get("digest", "")).upper() == want_digest:
            print(f"already present: {describe(rid, rec)}")
            return 0
    res = api(
        f"/dns/createDnssecRecord/{args.domain}",
        key,
        secret,
        {
            "keyTag": args.keytag,
            "algorithm": args.algorithm,
            "digestType": args.digest_type,
            "digest": want_digest,
        },
    )
    if res.get("status") != "SUCCESS":
        print(
            f"createDnssecRecord failed: {res.get('message', res)}",
            file=sys.stderr,
        )
        return 1
    print(f"createDnssecRecord accepted for {args.domain}; polling read-back...")
    deadline = time.time() + args.timeout
    while time.time() < deadline:
        records = get_records(args.domain, key, secret)
        if records is not None:
            for rid, rec in matching(records, args.keytag):
                if str(rec.get("digest", "")).upper() == want_digest:
                    print(f"verified: {describe(rid, rec)}")
                    return 0
        time.sleep(20)
    print(
        f"timeout: DS record keyTag {args.keytag} digest {want_digest} "
        f"not visible on {args.domain}",
        file=sys.stderr,
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
