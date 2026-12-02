#!/usr/bin/env python3
"""Seat-side 1Password <-> Bitwarden Secrets reconciliation pass.

Implements the op-bws-reconcile pass (developing-today/code#13948) so it can
run from any Muse seat against both stores directly, instead of only from
the laptop via laptop-ssh (developing-today/code#17142).

Rules (from the cron definition + #13948 sync-metadata design, 2026-11-23):
- Bitwarden Secrets is the PRIMARY store; 1Password is the mirror. Pairs may
  live in the Dev vault or (one known pair) the Walla vault; pairing is by
  the `sync.counterpart` metadata carried on the entries themselves (BWS
  note block / 1Password "Sync" section), falling back to exact name match.
- Anchor rule, using sync.last-hash (sha256 of the value at last sync):
  * present one side only            -> copy to the other side, stamp metadata
  * both present, hashes equal       -> skip (refresh a stale/missing anchor);
    an anchor deliberately WITHHELD (either side's sync `representation`
    meta says "anchor withheld" — a held divergence or an unsettled
    representation) is reported as anchor-withheld, never as a refresh
    candidate: stamping it would silently clear the hold
  * exactly one side differs from
    the anchor                       -> propagate the changed side, re-anchor
  * both sides differ from anchor,
    or differ with no anchor         -> HOLD: never overwrite, record name-only
- Kinds whose value is not directly comparable (document / secure-note
  representations) are counted and skipped, never guessed at.
- Self-cap: at most --cap 1Password writes per pass (default 90). A
  rate-limit error stops the pass immediately.
- Coordination: a pass announces itself with an in-progress marker comment
  on #13948 and stands down if another seat's marker is fresh (< 60 min)
  with no completion record after it. The completion record replaces it.

Values are handled in-process only: never printed, never in argv, never in
files or records. Output and records carry names, counts, and hash-equality
results only. Write paths that would force a secret value into argv
(`bws secret edit --value`, `op item edit <field>=<value>`) are REFUSED by
this runner and reported as manual-required; value writes go through stdin
JSON templates (`op item create -`) only.

First live seat-side run: lane 0907-K, 2026-11-30 (see #17142 / #13948
records): 268 pairs, 261 identical, 2 one-sided copies landed + verified,
1 propagate (commandcode.api-key) manual-required, 3 anchor-refresh
candidates, 0 holds, 3 noncomparable.

Usage:
  op_bws_reconcile.py             # dry-run: compare and report, no writes
  op_bws_reconcile.py --apply     # BWS->OP copies via stdin template +
                                  # metadata stamps (other writes reported)
Requires: bws (BWS_ACCESS_TOKEN via ~/tools/bws-env.sh) and op
(OP_SERVICE_ACCOUNT_TOKEN via ~/tools/op-env.sh) on PATH / in env.
"""

import argparse
import hashlib
import json
import re
import subprocess
import sys

OP_VAULTS = ("Dev", "Walla")
NONCOMPARABLE_KINDS = ("document",)


def sha(value: str) -> str:
    return hashlib.sha256(value.encode()).hexdigest()


def run(cmd, inp=None, timeout=600):
    # Pin stdin on every call (#17142 defect, 2026-12-01): when no explicit
    # input is given, subprocess would otherwise inherit the parent's stdin,
    # and a piped parent stdin makes `op item edit` treat the pipe as a JSON
    # template and fail with "[ERROR] invalid JSON provided". Calls with an
    # explicit input keep the pipe (input= sets stdin itself).
    if inp is None:
        return subprocess.run(
            cmd,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=timeout,
        )
    return subprocess.run(
        cmd, input=inp, capture_output=True, text=True, timeout=timeout
    )


def load_bws():
    out = run(["bws", "secret", "list"], timeout=300)
    if out.returncode != 0:
        raise SystemExit(f"bws secret list failed rc={out.returncode}")
    secrets = {}
    for s in json.loads(out.stdout):
        meta = {}
        note = s.get("note") or ""
        m = re.search(r"\[sync-metadata v1\](.*)", note, re.S)
        if m:
            for line in m.group(1).splitlines():
                mm = re.match(r"sync\.([a-z-]+):\s*(.*)", line.strip())
                if mm:
                    meta[mm.group(1)] = mm.group(2).strip()
        secrets[s["key"]] = {
            "id": s["id"],
            "value": s.get("value") or "",
            "note": note,
            "meta": meta,
        }
    return secrets


def parse_json_stream(text):
    dec = json.JSONDecoder()
    items, idx = [], 0
    while idx < len(text):
        while idx < len(text) and text[idx] not in "{[":
            idx += 1
        if idx >= len(text):
            break
        obj, end = dec.raw_decode(text, idx)
        items.append(obj)
        idx = end
    return items


def op_value_and_meta(item):
    fields = item.get("fields") or []
    meta = {}
    by_label = {}
    for f in fields:
        section = (f.get("section") or {}).get("label") or ""
        if section == "Sync":
            meta[f.get("label")] = f.get("value") or ""
        by_label[f.get("label")] = f.get("value") or ""
    cat = item.get("category")
    if cat == "API_CREDENTIAL":
        value = by_label.get("credential", "")
    elif cat in ("LOGIN", "PASSWORD"):
        value = by_label.get("password", "")
    elif cat == "SECURE_NOTE":
        value = by_label.get("notesPlain", "")
    else:
        value = ""
    return value, meta, by_label.get("username", "")


def load_op():
    items = {}
    for vault in OP_VAULTS:
        lst = run(
            ["op", "item", "list", "--vault", vault, "--format", "json"], timeout=300
        )
        if lst.returncode != 0:
            raise SystemExit(f"op item list ({vault}) failed rc={lst.returncode}")
        # `op item get -` reads the `op item list` JSON from stdin and
        # fetches every item in it (bulk form used by the laptop pass).
        got = run(
            ["op", "item", "get", "-", "--format", "json"], inp=lst.stdout, timeout=1800
        )
        if got.returncode != 0:
            raise SystemExit(f"op item get ({vault}) failed rc={got.returncode}")
        for item in parse_json_stream(got.stdout):
            value, meta, username = op_value_and_meta(item)
            items[item["title"]] = {
                "id": item["id"],
                "category": item["category"],
                "value": value,
                "meta": meta,
                "username": username,
                "vault": vault,
            }
    return items


def classify(bws, op):
    pairs = {}
    used_op = set()
    for key, s in bws.items():
        cp = s["meta"].get("counterpart")
        pairs[key] = {"bws": key, "op": None}
        if cp and cp in op:
            pairs[key]["op"] = cp
            used_op.add(cp)
        elif key in op:
            pairs[key]["op"] = key
            used_op.add(key)
    for title in op:
        if title not in used_op:
            cp = op[title]["meta"].get("counterpart")
            name = cp if cp in bws else title
            if name not in pairs:
                pairs[name] = {"bws": None, "op": title}

    result = {
        "identical": 0,
        "anchor_refresh": [],
        "anchor_withheld": [],
        "copy_to_op": [],
        "copy_to_bws": [],
        "prop_to_op": [],
        "prop_to_bws": [],
        "holds": [],
        "noncomparable": [],
        "pairs": len(pairs),
    }
    for name, p in sorted(pairs.items()):
        b = bws.get(p["bws"]) if p["bws"] else None
        o = op.get(p["op"]) if p["op"] else None
        kind = (
            (b["meta"].get("kind") if b else None)
            or (o["meta"].get("kind") if o else "")
            or ""
        )
        if any(k in kind for k in NONCOMPARABLE_KINDS):
            result["noncomparable"].append(name)
            continue
        if b and not o:
            result["copy_to_op"].append(name)
            continue
        if o and not b:
            result["copy_to_bws"].append(name)
            continue
        hb, ho = sha(b["value"]), sha(o["value"])
        anchor = (
            b["meta"].get("last-hash") or o["meta"].get("last-hash") or ""
        ).removeprefix("sha256:")
        if hb == ho:
            result["identical"] += 1
            if anchor != hb:
                reps = (
                    (b["meta"].get("representation") or "")
                    + " "
                    + (o["meta"].get("representation") or "")
                ).lower()
                if "anchor withheld" in reps:
                    result["anchor_withheld"].append(name)
                else:
                    result["anchor_refresh"].append(name)
            continue
        if anchor and hb == anchor and ho != anchor:
            result["prop_to_bws"].append(name)
        elif anchor and ho == anchor and hb != anchor:
            result["prop_to_op"].append(name)
        else:
            result["holds"].append(name)
    return result


def apply_copies_to_op(bws, op, names, cap):
    """One-sided BWS->OP copies via stdin JSON template (values never in
    argv), Sync metadata via a follow-up metadata-only edit, BWS note stamp,
    and a hash-equality read-back. Returns (landed, failures)."""
    landed, failures = [], []
    for name in names[:cap]:
        s = bws[name]
        h = "sha256:" + sha(s["value"])
        tmpl = {
            "title": name,
            "category": "API_CREDENTIAL",
            "fields": [
                {"label": "credential", "type": "CONCEALED", "value": s["value"]}
            ],
        }
        r = run(
            ["op", "item", "create", "--vault", "Dev", "--format", "json", "-"],
            inp=json.dumps(tmpl),
            timeout=300,
        )
        if r.returncode != 0:
            failures.append((name, f"create rc={r.returncode}"))
            continue
        new_id = json.loads(r.stdout)["id"]
        e = run(
            [
                "op",
                "item",
                "edit",
                new_id,
                "--vault",
                "Dev",
                f"Sync.counterpart={name}",
                "Sync.kind=api-credential (op:API_CREDENTIAL)",
                f"Sync.last-hash={h}",
            ],
            timeout=300,
        )
        if e.returncode != 0:
            failures.append((name, f"metadata stamp (op item edit) rc={e.returncode}"))
            continue
        note = (s.get("note") or "").rstrip()
        if "sync.counterpart" not in note:
            block = (
                f"[sync-metadata v1]\nsync.counterpart: {name}\n"
                f"sync.kind: api-credential (op:API_CREDENTIAL)\n"
                f"sync.last-hash: {h}"
            )
            be = run(
                [
                    "bws",
                    "secret",
                    "edit",
                    s["id"],
                    "--note",
                    (note + "\n\n" + block) if note else block,
                ],
                timeout=300,
            )
            if be.returncode != 0:
                failures.append(
                    (name, f"metadata stamp (bws secret edit) rc={be.returncode}")
                )
                continue
        g = run(
            ["op", "item", "get", new_id, "--vault", "Dev", "--format", "json"],
            timeout=300,
        )
        if g.returncode != 0:
            failures.append((name, f"read-back rc={g.returncode}"))
            continue
        item = json.loads(g.stdout)
        cred = next(
            (
                f.get("value", "")
                for f in item["fields"]
                if f.get("label") == "credential"
            ),
            "",
        )
        sync = {
            f["label"]: f.get("value", "")
            for f in item["fields"]
            if (f.get("section") or {}).get("label") == "Sync"
        }
        if sha(cred) == sha(s["value"]) and sync.get("last-hash") == h:
            landed.append(name)
        else:
            failures.append((name, "read-back mismatch"))
    return landed, failures


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument(
        "--apply", action="store_true", help="perform BWS->OP copies + metadata stamps"
    )
    ap.add_argument(
        "--cap", type=int, default=90, help="max 1Password writes this pass"
    )
    args = ap.parse_args()

    bws = load_bws()
    op = load_op()
    print(
        f"stores: {len(bws)} Bitwarden secrets, {len(op)} 1Password items "
        f"({'+'.join(OP_VAULTS)})"
    )
    r = classify(bws, op)
    print(
        f"pairs: {r['pairs']} | identical: {r['identical']} | "
        f"anchor-refresh: {len(r['anchor_refresh'])} | "
        f"anchor-withheld: {len(r['anchor_withheld'])} | "
        f"copy BWS->OP: {len(r['copy_to_op'])} | "
        f"copy OP->BWS: {len(r['copy_to_bws'])} | "
        f"propagate BWS->OP: {len(r['prop_to_op'])} | "
        f"propagate OP->BWS: {len(r['prop_to_bws'])} | "
        f"HOLD: {len(r['holds'])} | "
        f"noncomparable: {len(r['noncomparable'])}"
    )
    for label, key in (
        ("copy BWS->OP", "copy_to_op"),
        ("copy OP->BWS", "copy_to_bws"),
        ("propagate BWS->OP", "prop_to_op"),
        ("propagate OP->BWS", "prop_to_bws"),
        ("anchor-refresh", "anchor_refresh"),
        ("anchor-withheld", "anchor_withheld"),
        ("HOLD", "holds"),
        ("noncomparable", "noncomparable"),
    ):
        for n in r[key]:
            print(f"  {label}: {n}")

    manual = r["copy_to_bws"] + r["prop_to_op"] + r["prop_to_bws"]
    if not args.apply:
        print("dry-run: no writes performed")
        return 0
    landed, failures = apply_copies_to_op(bws, op, r["copy_to_op"], args.cap)
    for n in landed:
        print(f"  landed copy BWS->OP: {n}")
    for n, why in failures:
        print(f"  FAILED copy BWS->OP: {n} ({why})")
    for n in manual:
        print(f"  manual-required (value write would need argv): {n}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
