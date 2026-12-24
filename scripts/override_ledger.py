#!/usr/bin/env python3
"""Home Manager override ledger — record + fail-closed validation (#18342 slice 1).

Oracle: the design of record
`doc/2026-11-24T06-25-30Z_design_auto-update-system/` section 3.2 (U4).
Applying a home-manager override writes a ledger entry in the same action;
the entry states what changed (unit / package / config), where (host,
user, path), why, the issue link, when, and a verification probe that
proves the fix is live.

This CLI provides record validation, a record-before-apply wrapper and a
conservative production guard that holds for open local overrides. It does
not execute probes or prove absorption/reapply. Cooperative apply/switch
locking uses the fixed root-owned inode /run/fleet-overrides/activation.lock;
manifest integration and lifecycle automation remain follow-up work.

Form: one small JSON file per override in the persistent live directory
`/home/user/.local/state/fleet/overrides`, named
`<timestamp>-<slug>.json`. A single ledger file was rejected: concurrent
applies from two hosts would rewrite the same file, and a malformed entry
must not be able to hide inside an otherwise-parseable document.

Fail-closed contract:
  - `validate_record` rejects any record that is missing a required
    field, carries an unknown field, has a wrong-typed or out-of-enum
    value, a non-ISO-8601 timestamp, an issue reference that is neither
    a `#N` nor a GitHub issue URL, or a probe that cannot in principle
    verify anything (unknown kind, empty target, empty expected value).
  - `append_record` validates BEFORE writing, refuses to overwrite an
    existing entry file, and writes via a temp file + rename so a
    crashed apply never leaves a half-written entry.
  - `load_ledger` parses every `*.json` entry in the ledger directory;
    ANY malformed file or invalid record raises `LedgerError` — entries
    are never silently skipped, because a skipped entry is exactly how a
    live fix gets silently reverted later.

CLI:
  override_ledger.py record --ledger-dir PATH --record PATH|-
      Validate a JSON record and append it as a new entry file.
  override_ledger.py apply --ledger-dir PATH --record PATH -- switch [ARGS...]
      Validate and record before running `home-manager switch`.
  override_ledger.py validate --ledger-dir PATH
      Load the whole ledger fail-closed; print the entry count.
  override_ledger.py list --ledger-dir PATH [--open-only]
      Load fail-closed and print entries as JSON lines.
  override_ledger.py guard --ledger-dir PATH --host HOST --user USER
      Unprivileged, read-only conservative hold for open local records.

Exit codes: 0 ok, 1 ledger/validation failure, 2 usage error (argparse).
"""

from __future__ import annotations

import argparse
import contextlib
import fcntl
import grp
import json
import os
import pathlib
import pwd
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from datetime import datetime

# Shared with amd-agent-rebuild.nix; never resolve relative to a checkout or
# root's HOME. Deployment deliberately does not create an empty ledger.
DEFAULT_LEDGER_DIR = pathlib.Path("/home/user/.local/state/fleet/overrides")
DEFAULT_LOCK_PATH = pathlib.Path("/run/fleet-overrides/activation.lock")

CHANGED_KINDS = ("unit", "package", "config")
PROBE_KINDS = ("version", "file-hash", "behaviour")
STATUSES = ("open", "closed")

REQUIRED_FIELDS = {
    "changed",
    "host",
    "user",
    "path",
    "reason",
    "issue",
    "timestamp",
    "probe",
}
OPTIONAL_FIELDS = {"status", "cycles_open", "closed_reason"}
ALL_FIELDS = REQUIRED_FIELDS | OPTIONAL_FIELDS

_ISSUE_RE = re.compile(r"^#\d+$")
_ISSUE_URL_RE = re.compile(r"^https://github\.com/[^/]+/[^/]+/issues/\d+$")
_SLUG_RE = re.compile(r"[^a-z0-9]+")


class LedgerError(Exception):
    """Any ledger problem. Always fatal to the caller (fail closed)."""


def _require_str(record: dict, field: str) -> str:
    value = record.get(field)
    if not isinstance(value, str) or not value.strip():
        raise LedgerError(f"record field {field!r} must be a non-empty string")
    return value


def validate_record(record: object) -> dict:
    """Return the record unchanged if valid; raise LedgerError otherwise."""
    if not isinstance(record, dict):
        raise LedgerError("record must be a JSON object")
    unknown = set(record) - ALL_FIELDS
    if unknown:
        raise LedgerError(f"record has unknown fields: {sorted(unknown)}")
    missing = REQUIRED_FIELDS - set(record)
    if missing:
        raise LedgerError(f"record is missing required fields: {sorted(missing)}")

    changed = record["changed"]
    if not isinstance(changed, dict):
        raise LedgerError("record field 'changed' must be an object")
    if set(changed) - {"kind", "name", "detail"}:
        raise LedgerError("changed has unknown fields")
    if changed.get("kind") not in CHANGED_KINDS:
        raise LedgerError(
            f"changed.kind must be one of {CHANGED_KINDS}, got {changed.get('kind')!r}"
        )
    if not isinstance(changed.get("name"), str) or not changed["name"].strip():
        raise LedgerError("changed.name must be a non-empty string")
    if "detail" in changed and not isinstance(changed["detail"], str):
        raise LedgerError("changed.detail must be a string when present")

    for field in ("host", "user", "path", "reason"):
        _require_str(record, field)
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", record["host"]):
        raise LedgerError("host must be a hostname, not a path")

    issue = _require_str(record, "issue")
    if not (_ISSUE_RE.match(issue) or _ISSUE_URL_RE.match(issue)):
        raise LedgerError(
            f"issue must be a '#N' reference or a GitHub issue URL, got {issue!r}"
        )

    timestamp = _require_str(record, "timestamp")
    try:
        parsed = datetime.fromisoformat(timestamp.replace("Z", "+00:00"))
    except ValueError as exc:
        raise LedgerError(f"timestamp is not ISO-8601: {timestamp!r}") from exc
    if parsed.tzinfo is None:
        raise LedgerError("timestamp must carry a timezone offset")

    probe = record["probe"]
    if not isinstance(probe, dict):
        raise LedgerError("record field 'probe' must be an object")
    if set(probe) - {"kind", "target", "expected"}:
        raise LedgerError("probe has unknown fields")
    if probe.get("kind") not in PROBE_KINDS:
        raise LedgerError(
            f"probe.kind must be one of {PROBE_KINDS}, got {probe.get('kind')!r}"
        )
    for field in ("target", "expected"):
        value = probe.get(field)
        if not isinstance(value, str) or not value.strip():
            raise LedgerError(f"probe.{field} must be a non-empty string")

    status = record.get("status", "open")
    if status not in STATUSES:
        raise LedgerError(f"status must be one of {STATUSES}, got {status!r}")
    cycles = record.get("cycles_open", 0)
    if not isinstance(cycles, int) or isinstance(cycles, bool) or cycles < 0:
        raise LedgerError("cycles_open must be a non-negative integer")
    if "closed_reason" in record and not isinstance(record["closed_reason"], str):
        raise LedgerError("closed_reason must be a string when present")
    return record


def entry_filename(record: dict) -> str:
    """Deterministic entry filename for a validated record."""
    stamp = datetime.fromisoformat(
        record["timestamp"].replace("Z", "+00:00")
    ).isoformat()
    stamp = stamp.replace(":", "").replace("+0000", "Z")
    slug = _SLUG_RE.sub("-", record["changed"]["name"].lower()).strip("-")
    return f"{stamp}-{record['host']}-{slug}.json"


def append_record(
    ledger_dir: pathlib.Path,
    record: object,
    *,
    _before_publish=None,
    _link=os.link,
    _fsync=os.fsync,
) -> pathlib.Path:
    """Validate and atomically publish a complete new entry without replace.

    A unique same-directory temporary is fully written and fsynced first.
    `link(2)` publishes it atomically and fails with EEXIST instead of
    replacing a competing writer's entry. A directory fsync is required
    before reporting durable success; unsupported/failed fsync raises.
    Private hooks are deterministic test seams, not CLI options.
    """
    validate_record(record)
    ledger_dir.mkdir(parents=True, exist_ok=True)
    target = ledger_dir / entry_filename(record)
    payload = (json.dumps(record, indent=2, sort_keys=True) + "\n").encode("utf-8")
    fd, temp_name = tempfile.mkstemp(
        prefix=f".{target.name}.", suffix=".tmp", dir=ledger_dir
    )
    temp_path = pathlib.Path(temp_name)
    published = False
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(payload)
            stream.flush()
            _fsync(stream.fileno())
        if _before_publish is not None:
            _before_publish(temp_path, target)
        try:
            _link(temp_path, target)
        except FileExistsError as exc:
            raise LedgerError(f"ledger entry already exists: {target.name}") from exc
        published = True
        try:
            dir_fd = os.open(ledger_dir, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
            try:
                _fsync(dir_fd)
            finally:
                os.close(dir_fd)
        except OSError as exc:
            raise LedgerError(
                f"entry published at {target}, but directory durability could not be confirmed: {exc}"
            ) from exc
        return target
    except LedgerError:
        raise
    except OSError as exc:
        stage = "after publication" if published else "before publication"
        raise LedgerError(
            f"could not publish ledger entry {target.name} ({stage}): {exc}"
        ) from exc
    finally:
        try:
            temp_path.unlink()
        except FileNotFoundError:
            pass
        except OSError:
            # The unique owned temporary may remain, but is never parsed as an entry.
            pass


def load_ledger(ledger_dir: pathlib.Path) -> list[dict]:
    """Load every entry fail-closed: any bad file raises LedgerError."""
    if not ledger_dir.is_dir():
        raise LedgerError(f"ledger directory does not exist: {ledger_dir}")
    records = []
    try:
        # glob can suppress scandir errors; an unreadable ledger is not empty.
        paths = sorted(
            path for path in ledger_dir.iterdir() if path.name.endswith(".json")
        )
    except OSError as exc:
        raise LedgerError(f"cannot enumerate ledger {ledger_dir}: {exc}") from exc
    for path in paths:
        try:
            record = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeError, json.JSONDecodeError) as exc:
            raise LedgerError(f"unparseable ledger entry {path.name}: {exc}") from exc
        try:
            validate_record(record)
        except LedgerError as exc:
            raise LedgerError(f"invalid ledger entry {path.name}: {exc}") from exc
        records.append(record)
    return records


def conservative_guard(ledger_dir: pathlib.Path, host: str, user: str) -> None:
    """Hold forward activation for every open local override; never run probes.

    No production manifest yet proves absorption or safe reapply. Validate the
    entire directory before scope filtering, including foreign records.
    """
    records = load_ledger(ledger_dir)
    pending = [
        record
        for record in records
        if record["host"] == host
        and record["user"] == user
        and record.get("status", "open") == "open"
    ]
    if pending:
        report = "; ".join(
            f"{record['changed']['name']} ({record['issue']})" for record in pending
        )
        raise LedgerError(f"conservative override hold for {host}/{user}: {report}")


@contextlib.contextmanager
def activation_lock(lock_path: pathlib.Path = DEFAULT_LOCK_PATH, *, owner=None):
    """Existing stable inode only: no create, truncate, unlink or fallback.

    Production identity is root:users and a root:root 0755 parent. `owner`
    is an explicit in-process fixture seam, never a CLI/environment option.
    """
    fd = None
    try:
        uid, gid = owner if owner is not None else (0, grp.getgrnam("users").gr_gid)
        parent_gid = owner[1] if owner is not None else 0
        parent = lock_path.parent.lstat()
        if not (
            stat.S_ISDIR(parent.st_mode)
            and parent.st_uid == uid
            and parent.st_gid == parent_gid
            and stat.S_IMODE(parent.st_mode) == 0o755
        ):
            raise LedgerError(
                "unsafe activation lock parent; expected trusted 0755 directory"
            )
        fd = os.open(
            lock_path, os.O_RDWR | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC
        )
        info = os.fstat(fd)
        if not (
            stat.S_ISREG(info.st_mode)
            and info.st_uid == uid
            and info.st_gid == gid
            and stat.S_IMODE(info.st_mode) == 0o660
            and info.st_nlink == 1
        ):
            raise LedgerError(
                "malformed activation lock; expected stable root:users 0660 regular file"
            )
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as exc:
            raise LedgerError(
                "activation lock busy; apply/rebuild already running"
            ) from exc
    except (OSError, KeyError) as exc:
        if fd is not None:
            os.close(fd)
        raise LedgerError(f"activation lock unavailable: {lock_path}: {exc}") from exc
    except BaseException:
        if fd is not None:
            os.close(fd)
        raise
    try:
        yield fd
    finally:
        os.close(fd)


def apply_with_home_manager(
    ledger_dir: pathlib.Path,
    record: object,
    switch_args: list[str],
    *,
    lock_factory=None,
) -> tuple[pathlib.Path, int]:
    # CLI parsing finishes before this point. Validation, publication and the
    # foreground HM process all run under the same lock as the system wrapper.
    with (lock_factory or activation_lock)() as lock_fd:
        return _apply_with_home_manager_locked(
            ledger_dir, record, switch_args, lock_fd=lock_fd
        )


def _trusted_local_scope() -> tuple[str, str]:
    """Return host and account identity from kernel/passwd state, not environment."""
    try:
        return os.uname().nodename, pwd.getpwuid(os.geteuid()).pw_name
    except (KeyError, OSError) as exc:
        raise LedgerError(f"cannot determine trusted local scope: {exc}") from exc


def _apply_with_home_manager_locked(
    ledger_dir: pathlib.Path,
    record: object,
    switch_args: list[str],
    *,
    lock_fd: int | None,
) -> tuple[pathlib.Path, int]:
    """Record first so a partial or uncertain switch cannot go untracked.

    A failed switch retains the open record. Home Manager can apply some
    changes before returning non-zero, so deleting the record here could
    make a live fix invisible to the later rebuild gate.
    """
    if not switch_args or switch_args[0] != "switch":
        raise LedgerError("apply requires a Home Manager 'switch' command")
    validate_record(record)
    if record.get("status", "open") != "open":
        raise LedgerError(
            "apply requires an open record; closed overrides cannot protect activation"
        )
    local_host, local_user = _trusted_local_scope()
    if record["host"] != local_host or record["user"] != local_user:
        raise LedgerError(
            f"apply record scope {record['host']}/{record['user']} does not match "
            f"local scope {local_host}/{local_user}"
        )
    if ledger_dir.exists():
        load_ledger(ledger_dir)
    executable = shutil.which("home-manager")
    if executable is None:
        raise LedgerError(
            "home-manager is not available on PATH; no override was applied"
        )
    written = append_record(ledger_dir, record)
    try:
        # Retain the same open description in foreground HM as well, so a
        # killed recorder cannot unlock while its HM child is still applying.
        inherited_lock = {"pass_fds": (lock_fd,)} if lock_fd is not None else {}
        result = subprocess.run(
            [executable, *switch_args], check=False, **inherited_lock
        )
    except OSError as exc:
        raise LedgerError(
            f"could not start Home Manager switch; record retained at {written}: {exc}"
        ) from exc
    return written, result.returncode


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    raw_argv = list(sys.argv[1:] if argv is None else argv)
    parse_argv = raw_argv
    switch_args: list[str] = []
    if raw_argv and raw_argv[0] == "apply":
        if "--" not in raw_argv:
            if "--help" not in raw_argv and "-h" not in raw_argv:
                parser.error("apply requires '--' before Home Manager switch arguments")
        else:
            separator = raw_argv.index("--")
            parse_argv = raw_argv[:separator]
            switch_args = raw_argv[separator + 1 :]
            if not switch_args or switch_args[0] != "switch":
                parser.error(
                    "apply requires a Home Manager 'switch' command after '--'"
                )

    p_record = sub.add_parser("record", help="validate + append one record")
    p_record.add_argument("--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR)
    p_record.add_argument("--record", required=True, help="JSON file, or - for stdin")

    p_apply = sub.add_parser(
        "apply",
        help="record an override, then run Home Manager switch",
        allow_abbrev=False,
    )
    p_apply.add_argument("--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR)
    p_apply.add_argument(
        "--record", required=True, help="JSON record file to validate and append"
    )

    p_validate = sub.add_parser("validate", help="load the ledger fail-closed")
    p_validate.add_argument(
        "--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR
    )

    p_list = sub.add_parser("list", help="print ledger entries as JSON lines")
    p_list.add_argument("--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR)
    p_list.add_argument("--open-only", action="store_true")

    p_guard = sub.add_parser(
        "guard",
        help="hold for open local overrides; never run probes",
        allow_abbrev=False,
    )
    p_guard.add_argument("--ledger-dir", type=pathlib.Path, default=DEFAULT_LEDGER_DIR)
    p_guard.add_argument("--host", required=True)
    p_guard.add_argument("--user", required=True)

    args = parser.parse_args(parse_argv)
    if args.command == "apply":
        args.switch_args = switch_args
    try:
        if args.command == "guard":
            if os.geteuid() == 0:
                raise LedgerError(
                    "guard must run as the unprivileged ledger user, never root"
                )
            if not args.host.strip() or not args.user.strip():
                raise LedgerError("guard host and user must be non-empty")
            conservative_guard(args.ledger_dir, args.host, args.user)
            print(
                f"override ledger clear for {args.host}/{args.user}: {args.ledger_dir}"
            )
        elif args.command == "record":
            raw = (
                sys.stdin.read()
                if args.record == "-"
                else pathlib.Path(args.record).read_text()
            )
            try:
                record = json.loads(raw)
            except json.JSONDecodeError as exc:
                raise LedgerError(f"record is not valid JSON: {exc}") from exc
            written = append_record(args.ledger_dir, record)
            print(f"recorded {written}")
        elif args.command == "apply":
            try:
                record = json.loads(pathlib.Path(args.record).read_text())
            except (OSError, json.JSONDecodeError) as exc:
                raise LedgerError(f"record could not be read as JSON: {exc}") from exc
            written, status = apply_with_home_manager(
                args.ledger_dir,
                record,
                args.switch_args,
            )
            if status == 0:
                print(f"Home Manager switch applied; recorded {written}")
            else:
                print(
                    f"Home Manager switch exited {status}; record retained at {written}",
                    file=sys.stderr,
                )
            return status
        elif args.command == "validate":
            records = load_ledger(args.ledger_dir)
            print(f"ledger ok: {len(records)} entries")
        elif args.command == "list":
            for record in load_ledger(args.ledger_dir):
                if args.open_only and record.get("status", "open") != "open":
                    continue
                print(json.dumps(record, sort_keys=True))
    except LedgerError as exc:
        print(f"override_ledger: {exc}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
