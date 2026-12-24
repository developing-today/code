#!/usr/bin/env python3
"""Authoritative live-DNS sweep via DNS-over-HTTPS (dns.google). Read-only."""

import json, subprocess, sys


def q(name, rtype):
    url = f"https://dns.google/resolve?name={name}&type={rtype}"
    out = subprocess.run(
        ["curl", "-s", url], capture_output=True, text=True, timeout=60
    ).stdout
    try:
        d = json.loads(out)
    except Exception:
        return {"name": name, "type": rtype, "error": out[:200]}
    ans = [{"data": a["data"], "TTL": a["TTL"]} for a in d.get("Answer", [])]
    return {"name": name, "type": rtype, "status": d.get("Status"), "answers": ans}


queries = []
for dom in ("developing.today", "developing-today.com"):
    for t in ("A", "AAAA", "MX", "TXT", "NS", "SOA", "CAA", "SRV"):
        queries.append((dom, t))
    queries.append((f"_dmarc.{dom}", "TXT"))
    for sel in ("x", "dkim", "default", "mail", "google", "selector1", "selector2"):
        queries.append((f"{sel}._domainkey.{dom}", "TXT"))
    for sub in (
        "www",
        "mail",
        "autoconfig",
        "autodiscover",
        "_autodiscover._tcp",
        "pki",
    ):
        t = "SRV" if sub.startswith("_") else "A"
        queries.append((f"{sub}.{dom}", t))
        if t == "A":
            queries.append((f"{sub}.{dom}", "CNAME"))
for sub in ("news", "static", "zettel", "archive.zulip", "code", "git", "zk", "zulip"):
    queries.append((f"{sub}.developing-today.com", "A"))
    queries.append((f"{sub}.developing-today.com", "CNAME"))
queries.append(("cutover-probe-nonexistent-7f3a.developing.today", "A"))
queries.append(("cutover-probe-nonexistent-7f3a.developing-today.com", "A"))

results = [q(n, t) for n, t in queries]
json.dump(results, open(sys.argv[1], "w"), indent=1)
for r in results:
    if r.get("answers"):
        for a in r["answers"]:
            print(f"{r['name']} {r['type']} TTL={a['TTL']} {a['data']}")
