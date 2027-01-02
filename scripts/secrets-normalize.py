#!/usr/bin/env python3
"""Normalize Bitwarden Secrets Manager names to the canonical scheme.

Contract (operator-script argument contract, #3352): the whole
command line is declared below and parsed strictly before any
subprocess runs. Exactly one of --plan / --apply.

  --plan   read-only census: non-conforming names, missing
           canonical copies, missing runbook note footers.
  --apply  create canonical copies (same value, note + alias line
           + runbook footer) and append the footer where missing.
           Never deletes or renames in place; never prints values.

Scheme + alias table: pkgs/fleet/doc/secrets-naming.md and
pkgs/fleet/crates/fleet-secrets/src/aliases.rs (keep in sync).
Writes go through `bws` with ~/tools/bws-env.sh sourced by caller.
"""
import json
import re
import subprocess
import sys

ALIASES = [
    ("android-signing.key-alias", "android-key-alias"),
    ("android-signing.key-password", "android-key-password"),
    ("android-signing.keystore-base64", "android-keystore-base64"),
    ("android-signing.keystore-password", "android-keystore-password"),
    ("exaone.drewrypope.account-id", "exaone-id"),
    ("github.dezren39.account-password", "GitHub"),
    ("google.0x111dev.oauth.refresh-token", "google.backup-0x111dev.refresh-token"),
    ("google.drewrypope.drive.caller-token", "drive-door.caller-token"),
    ("google.drewrypope.drive.service-account-key", "drive-door.service-account-key"),
    ("google.drewrypope.oauth.client-id", "google.cold-store-reaper.client-id"),
    ("google.drewrypope.oauth.client-secret", "google.cold-store-reaper.client-secret"),
    ("google.drewrypope.oauth.refresh-token", "google.cold-store-reaper.refresh-token"),
    ("google.popesdrew.account-password", "popesdrew@gmail.com"),
    ("onepassword.muse-rw.service-account-token",
     "op museRW service account auth token 1password"),
    ("onepassword.muse.service-account-token",
     "op muse service account auth token 1password"),
    ("opencode.0x111dev.api-key", "opencode.0x111dev_api_key"),
    ("ssh.amd.muse-password", "muse@amd"),
    ("ssh.amd.user-password", "user@amd"),
]
FOOTER = ("runbook: https://github.com/developing-today/code/blob/main/"
          "pkgs/fleet/doc/secrets-naming.md")
CANON = re.compile(r"^[a-z0-9]+(-[a-z0-9]+)*(\.[a-z0-9]+(-[a-z0-9]+)*)+$")


def with_footer(note, extra=""):
    """Insert runbook footer before any [sync-metadata] block."""
    head, sep, tail = note.partition("[sync-metadata")
    lines = [head.rstrip(), extra, FOOTER]
    out = "\n".join(x for x in lines if x)
    return out + ("\n" + sep + tail if sep else "")


def bws(*args, stdin=None):
    r = subprocess.run(["bws", *args], capture_output=True, text=True,
                       input=stdin)
    if r.returncode != 0:
        raise SystemExit(f"bws {' '.join(args[:2])} failed: {r.stderr.strip()[:300]}")
    return r.stdout


def main(argv):
    if argv not in (["--plan"], ["--apply"]):
        print(__doc__)
        return 2
    apply = argv == ["--apply"]
    items = json.loads(bws("secret", "list"))
    by_name = {i["key"]: i for i in items}
    print(f"items: {len(items)}")
    bad = sorted(n for n in by_name if not CANON.match(n))
    print(f"non-conforming: {len(bad)}")
    for n in bad:
        print(f"  {n}")
    created = footered = 0
    for canonical, legacy in ALIASES:
        if canonical in by_name:
            continue
        if legacy not in by_name:
            print(f"missing both: {canonical} (legacy {legacy})")
            continue
        print(f"{'create' if apply else 'would create'}: {canonical} <- {legacy}")
        if apply:
            src = by_name[legacy]
            note = with_footer(src.get("note") or "",
                               f"canonical-name: {canonical}\nalias-of: {legacy}")
            bws("secret", "create", canonical, src["value"],
                src["projectId"], "--note", note)
            created += 1
    missing_footer = [i for i in items if FOOTER not in (i.get("note") or "")]
    print(f"missing runbook footer: {len(missing_footer)}")
    if apply:
        for i in missing_footer:
            note = with_footer(i.get("note") or "")
            bws("secret", "edit", i["id"], "--note", note)
            footered += 1
    print(f"created: {created}  footered: {footered}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
