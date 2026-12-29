#!/usr/bin/env python3
"""pg_dumpall backup/restore runbook checks (#27314).

Validates an ordered runbook (list of command strings) for the rules
named in the issue:
- ``--globals-only`` / ``--roles-only`` / ``--tablespaces-only`` are
  mutually exclusive dump scopes,
- globals/roles dumps must carry ``--no-role-passwords`` so password
  hashes never land in a plain-SQL artifact,
- plain-SQL globals output is replayed with psql *before* any
  ``pg_restore`` of per-database custom-format dumps (roles and
  tablespaces must exist first).
"""

from __future__ import annotations

import shlex
import sys

SCOPE_FLAGS = ("--globals-only", "--roles-only", "--tablespaces-only")


def _tokens(cmd: str) -> list[str]:
    try:
        return shlex.split(cmd)
    except ValueError:
        return cmd.split()


def validate_runbook(steps: list[str]) -> list[str]:
    errors: list[str] = []
    globals_dump_at: int | None = None
    globals_replay_at: int | None = None
    first_restore_at: int | None = None

    for i, step in enumerate(steps):
        toks = _tokens(step)
        if not toks:
            continue
        prog = toks[0].rsplit("/", 1)[-1]
        if prog == "pg_dumpall":
            scopes = [f for f in SCOPE_FLAGS if f in toks]
            if len(scopes) > 1:
                errors.append(
                    f"step {i}: pg_dumpall scope flags {scopes} are mutually exclusive"
                )
            if scopes and "--no-role-passwords" not in toks:
                errors.append(
                    f"step {i}: pg_dumpall {scopes[0]} without "
                    "--no-role-passwords leaks role password hashes"
                )
            if scopes and globals_dump_at is None:
                globals_dump_at = i
        elif prog == "psql" and globals_replay_at is None:
            globals_replay_at = i
        elif prog == "pg_restore" and first_restore_at is None:
            first_restore_at = i

    if first_restore_at is not None:
        if globals_dump_at is None:
            errors.append(
                "pg_restore present but no pg_dumpall globals/"
                "roles/tablespaces dump in runbook"
            )
        elif globals_replay_at is None:
            errors.append("globals dump is never replayed (psql) before pg_restore")
        elif globals_replay_at > first_restore_at:
            errors.append(
                "plain-SQL globals replay must precede pg_restore "
                f"(replay step {globals_replay_at} after restore "
                f"step {first_restore_at})"
            )
    return errors


def main() -> int:
    good = [
        "pg_dumpall --globals-only --no-role-passwords -f globals.sql",
        "psql -f globals.sql postgres",
        "pg_restore -d app app.dump",
    ]
    errs = validate_runbook(good)
    print("pg_dumpall_runbook_check self-check:", errs or "ok")
    return 1 if errs else 0


if __name__ == "__main__":
    sys.exit(main())
