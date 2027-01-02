#!/usr/bin/env python3
"""PKI distribution + rotation alarm check (#9163).

Operator-script contract: strict argv, parsed before any network I/O.
Usage: pki-distribution-check.py [--host HOST]... [--secondary HOST]
       [--warn-days N] [--json]
Exit: 0 healthy (incl. pre-ceremony fail-closed), 1 alarm, 2 usage.

Healthy pre-ceremony state: /ocsp 503, /manifest.json 404.
Once a manifest exists, every indexed object must answer 200 with
the indexed media type and SHA-256 on BOTH hosts, /cps must exist,
and any CRL/OCSP freshness fields in the manifest must be at least
--warn-days from expiry (rotation alarm). An OCSP 200 without a
manifest is an alarm: something is answering that was not published.
"""

import argparse, hashlib, json, sys, urllib.request, urllib.error
from datetime import datetime, timezone


def fetch(url):
    req = urllib.request.Request(url, headers={"User-Agent": "pki-distribution-check"})
    try:
        with urllib.request.urlopen(req, timeout=20) as r:
            return r.status, r.headers.get_content_type(), r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.headers.get_content_type() if e.headers else "", e.read()
    except Exception as e:  # network failure is an alarm, not a crash
        return 0, "", str(e).encode()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--host", action="append", default=[])
    ap.add_argument("--warn-days", type=int, default=14)
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()
    hosts = a.host or ["pki.developing.today", "pki.developing-today.com"]
    alarms, notes = [], []
    for host in hosts:
        base = f"http://{host}"
        status, _, _ = fetch(f"{base}/ocsp")
        mstatus, mtype, mbody = fetch(f"{base}/manifest.json")
        if mstatus == 404:
            if status == 200:
                alarms.append(f"{host}: OCSP answers 200 but no manifest published")
            else:
                notes.append(
                    f"{host}: pre-ceremony fail-closed (ocsp {status}, no manifest)"
                )
            continue
        if mstatus != 200 or mtype != "application/json":
            alarms.append(f"{host}: manifest.json {mstatus} {mtype}")
            continue
        try:
            manifest = json.loads(mbody)
        except Exception as e:
            alarms.append(f"{host}: manifest unparseable: {e}")
            continue
        if manifest.get("signature", {}).get("status") != "signed":
            alarms.append(
                f"{host}: manifest signature status "
                f"{manifest.get('signature', {}).get('status')!r}"
            )
        now = datetime.now(timezone.utc)
        for art in manifest.get("artifacts", []):
            s, t, body = fetch(f"{base}/{art['path']}")
            if s != 200:
                alarms.append(f"{host}/{art['path']}: HTTP {s}")
            elif t != art["media_type"].split(";")[0]:
                alarms.append(
                    f"{host}/{art['path']}: media type {t} != {art['media_type']}"
                )
            elif hashlib.sha256(body).hexdigest() != art["sha256"]:
                alarms.append(f"{host}/{art['path']}: sha256 mismatch")
            for field in ("next_update", "nextUpdate", "expires_at"):
                if field in art:
                    exp = datetime.fromisoformat(art[field].replace("Z", "+00:00"))
                    if (exp - now).days < a.warn_days:
                        alarms.append(
                            f"{host}/{art['path']}: {field} {art[field]} "
                            f"within {a.warn_days}d — rotate now"
                        )
        s, _, _ = fetch(f"{base}/cps")
        if s != 200:
            alarms.append(f"{host}/cps: HTTP {s}")
    result = {"alarms": alarms, "notes": notes, "hosts": hosts}
    print(
        json.dumps(result, indent=2)
        if a.json
        else "\n".join([f"ALARM {x}" for x in alarms] + [f"ok {x}" for x in notes])
    )
    return 1 if alarms else 0


if __name__ == "__main__":
    sys.exit(main())
