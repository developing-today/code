#!/usr/bin/env python3
"""PostgreSQL cluster bootstrap audit (#27267).

Provisioning templates and container entrypoints must make the cluster
shape explicit at ``initdb`` time instead of inheriting whatever the
image or host locale happens to default to:

* data checksums on (``--data-checksums`` / ``-k``), never opted out;
* ``--encoding=UTF8``;
* ``--locale-provider=icu`` with a non-empty ``--icu-locale``;
* an explicit ``--wal-segsize`` (MiB, power of two, 1..1024).

For legacy clusters initialized without checksums, the offline
``pg_checksums --enable`` runbook must stop the server first, enable,
verify, and only then start again.  This module audits argument lists,
template text, and runbook step lists; it never runs initdb itself.
"""

from __future__ import annotations

import shlex
import sys

_VALUE_FLAGS = {
    "--encoding": "encoding",
    "-E": "encoding",
    "--locale-provider": "locale_provider",
    "--icu-locale": "icu_locale",
    "--wal-segsize": "wal_segsize",
    "--locale": "locale",
    "--lc-collate": "lc_collate",
    "--lc-ctype": "lc_ctype",
    "-D": "pgdata",
    "--pgdata": "pgdata",
    "-U": "username",
    "--username": "username",
}


def parse_initdb_args(args):
    """Parse an initdb argument list (or shell string) into options."""
    if isinstance(args, str):
        args = shlex.split(args)
    options = {}
    positional = []
    i = 0
    while i < len(args):
        arg = args[i]
        if arg in ("--data-checksums", "-k"):
            options["data_checksums"] = True
        elif arg == "--no-data-checksums":
            options["data_checksums"] = False
        elif arg.startswith("--data-checksums="):
            options["data_checksums"] = arg.split("=", 1)[1].lower() in {
                "true",
                "yes",
                "on",
                "1",
            }
        elif "=" in arg and arg.split("=", 1)[0] in _VALUE_FLAGS:
            flag, value = arg.split("=", 1)
            options[_VALUE_FLAGS[flag]] = value
        elif arg in _VALUE_FLAGS:
            if i + 1 >= len(args):
                raise ValueError("flag {} requires a value".format(arg))
            options[_VALUE_FLAGS[arg]] = args[i + 1]
            i += 1
        elif arg.startswith("-"):
            options.setdefault("unknown_flags", []).append(arg)
        else:
            positional.append(arg)
        i += 1
    if positional:
        options["positional"] = positional
    return options


def validate_initdb_args(args):
    """Return findings for one initdb invocation's arguments."""
    try:
        options = parse_initdb_args(args)
    except ValueError as exc:
        return [str(exc)]
    findings = []
    if options.get("data_checksums") is not True:
        findings.append(
            "initdb must pass --data-checksums explicitly; checksums "
            "cannot be enabled online later"
        )
    encoding = options.get("encoding")
    if encoding is None:
        findings.append("initdb must pass --encoding=UTF8 explicitly")
    elif encoding.replace("-", "").upper() != "UTF8":
        findings.append(
            "initdb --encoding={!r}; cluster encoding must be UTF8".format(
                encoding
            )
        )
    provider = options.get("locale_provider")
    if provider is None:
        findings.append(
            "initdb must pass --locale-provider=icu explicitly so "
            "collation does not depend on the host libc"
        )
    elif provider.lower() != "icu":
        findings.append(
            "initdb --locale-provider={!r}; must be icu".format(provider)
        )
    elif not (options.get("icu_locale") or "").strip():
        findings.append(
            "initdb --locale-provider=icu requires a non-empty "
            "--icu-locale"
        )
    wal = options.get("wal_segsize")
    if wal is None:
        findings.append(
            "initdb must pass --wal-segsize explicitly (MiB) instead "
            "of inheriting the build default"
        )
    else:
        try:
            size = int(wal)
        except (TypeError, ValueError):
            findings.append(
                "initdb --wal-segsize={!r} is not an integer MiB "
                "value".format(wal)
            )
        else:
            if size < 1 or size > 1024 or size & (size - 1):
                findings.append(
                    "initdb --wal-segsize={} must be a power of two "
                    "between 1 and 1024 MiB".format(size)
                )
    return findings


def audit_template(text):
    """Audit every initdb invocation found in template/entrypoint text."""
    findings = []
    found = 0
    for line in text.splitlines():
        stripped = line.strip()
        if "initdb" not in stripped or stripped.startswith("#"):
            continue
        # Take everything from the initdb token onward; drop shell
        # continuations and trailing comments/commands.
        tail = stripped[stripped.index("initdb") :]
        tail = tail.split("&&")[0].split(";")[0].rstrip("\\").strip()
        try:
            tokens = shlex.split(tail)
        except ValueError:
            findings.append("unparseable initdb line: {!r}".format(line))
            continue
        if not tokens or not tokens[0].endswith("initdb"):
            continue
        found += 1
        findings.extend(validate_initdb_args(tokens[1:]))
    if found == 0:
        findings.append(
            "no initdb invocation found; bootstrap shape is not "
            "auditable from this template"
        )
    return findings


def legacy_enablement_plan(pgdata):
    """Ordered offline pg_checksums enablement steps for a legacy cluster."""
    if not pgdata or not str(pgdata).strip():
        raise ValueError("pgdata path is required")
    return [
        "stop-server",
        "pg_checksums --enable --pgdata={}".format(pgdata),
        "pg_checksums --pgdata={}".format(pgdata),
        "start-server",
    ]


def validate_enablement_plan(steps):
    """Check a legacy checksum-enablement runbook's step ordering."""
    findings = []
    text = [str(step) for step in steps]

    def index_of(predicate):
        for idx, step in enumerate(text):
            if predicate(step):
                return idx
        return None

    stop = index_of(lambda s: "stop" in s)
    enable = index_of(lambda s: "pg_checksums" in s and "--enable" in s)
    verify = index_of(
        lambda s: "pg_checksums" in s and "--enable" not in s
    )
    start = index_of(lambda s: "start" in s)
    if enable is None:
        findings.append("runbook never runs pg_checksums --enable")
        return findings
    if stop is None or stop > enable:
        findings.append(
            "server must be stopped before pg_checksums --enable; "
            "it cannot run against a live cluster"
        )
    if verify is None or verify < enable:
        findings.append(
            "runbook must verify with a plain pg_checksums pass after "
            "--enable"
        )
    if start is None or (verify is not None and start < verify):
        findings.append(
            "server must start only after checksum verification passes"
        )
    return findings


def _self_check():
    good = [
        "--data-checksums",
        "--encoding=UTF8",
        "--locale-provider=icu",
        "--icu-locale=en-US",
        "--wal-segsize=64",
        "-D",
        "/var/lib/postgresql/data",
    ]
    assert validate_initdb_args(good) == []
    assert validate_initdb_args(["-D", "/data"])
    assert audit_template("exec initdb " + " ".join(good)) == []
    assert validate_enablement_plan(legacy_enablement_plan("/data")) == []
    print("pg_cluster_bootstrap_audit self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
