#!/usr/bin/env python3
"""PostgreSQL readiness-probe contract (#27373).

Standardises container/systemd readiness checks on ``pg_isready`` so a
probe does not create a real server session (and the failed-connection
log spam that comes with one) while still distinguishing a server that
is starting up / rejecting connections from one that is unreachable.

``pg_isready`` exit codes: 0 accepting connections, 1 rejecting
connections (e.g. still starting up), 2 no response (unreachable),
3 no attempt was made (invalid parameters).
"""

import shlex
import sys

EXIT_MEANINGS = {
    0: "accepting",
    1: "rejecting",  # server up but not accepting yet (startup)
    2: "unreachable",  # no response
    3: "no-attempt",  # invalid parameters; probe itself is broken
}

# Readiness mechanisms that either open a real session (log spam,
# auth noise) or only prove a TCP listener exists.
_BANNED = ("psql", "nc", "netcat", "curl", "wget", "/dev/tcp")


def _clean(value, field):
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{field} must be a non-empty string")
    if any(c.isspace() or ord(c) < 0x20 for c in value):
        raise ValueError(f"{field} must not contain whitespace/control: {value!r}")
    return value


def build_probe(user, dbname, timeout=5, host=None, port=None):
    """Return the canonical readiness argv: pg_isready -q -U/-d/-t."""
    if isinstance(timeout, bool) or not isinstance(timeout, int):
        raise ValueError("timeout must be an integer number of seconds")
    if not 1 <= timeout <= 60:
        raise ValueError("timeout must be within [1, 60] seconds")
    argv = [
        "pg_isready",
        "-q",
        "-U",
        _clean(user, "user"),
        "-d",
        _clean(dbname, "dbname"),
        "-t",
        str(timeout),
    ]
    if host is not None:
        argv += ["-h", _clean(host, "host")]
    if port is not None:
        if (
            isinstance(port, bool)
            or not isinstance(port, int)
            or not 1 <= port <= 65535
        ):
            raise ValueError("port must be within [1, 65535]")
        argv += ["-p", str(port)]
    return argv


def classify_exit(code):
    """Map a pg_isready exit code to its readiness meaning."""
    if isinstance(code, bool) or not isinstance(code, int):
        raise ValueError("exit code must be an integer")
    return EXIT_MEANINGS.get(code, "error")


def is_ready(code):
    return classify_exit(code) == "accepting"


def _tokens(command):
    # Accept systemd (ExecStartPre=...) and container (CMD/ENTRYPOINT)
    # spellings as well as a bare command line / argv list.
    if isinstance(command, (list, tuple)):
        return [str(t) for t in command]
    text = str(command).strip()
    for prefix in ("ExecStartPre=", "ExecStart=", "CMD", "ENTRYPOINT"):
        if text.startswith(prefix):
            text = text[len(prefix) :].strip().lstrip("=").strip()
            break
    text = text.strip("[]")
    try:
        return shlex.split(text.replace(",", " "))
    except ValueError:
        return text.split()


def audit_readiness_commands(commands):
    """Return contract violations for a list of readiness commands."""
    errors = []
    for command in commands:
        tokens = _tokens(command)
        label = " ".join(tokens) or repr(command)
        if not tokens:
            errors.append("empty readiness command")
            continue
        joined = " ".join(tokens)
        for banned in _BANNED:
            if banned in tokens or banned in joined:
                errors.append(
                    f"{label}: readiness must use pg_isready, not {banned} "
                    "(real sessions spam server logs; TCP checks prove "
                    "only that a listener exists)"
                )
        if "pg_isready" not in tokens[0]:
            if not any("pg_isready" in t for t in tokens):
                errors.append(f"{label}: readiness command is not pg_isready")
                continue
        if "-q" not in tokens and "--quiet" not in tokens:
            errors.append(f"{label}: pg_isready probe must pass -q/--quiet")
        for flag, long_flag, what in (
            ("-U", "--username", "user (-U)"),
            ("-d", "--dbname", "dbname (-d)"),
            ("-t", "--timeout", "timeout (-t)"),
        ):
            if flag not in tokens and not any(
                t.startswith(long_flag + "=") or t == long_flag for t in tokens
            ):
                errors.append(f"{label}: pg_isready probe must set {what}")
        if "-t" in tokens:
            idx = tokens.index("-t")
            value = tokens[idx + 1] if idx + 1 < len(tokens) else ""
            if not value.isdigit() or not 1 <= int(value) <= 60:
                errors.append(f"{label}: pg_isready -t must be an integer in [1, 60]")
    return errors


def main():
    probe = build_probe("app", "app", timeout=5)
    assert probe[:2] == ["pg_isready", "-q"]
    assert classify_exit(1) == "rejecting"
    assert classify_exit(2) == "unreachable"
    assert audit_readiness_commands([" ".join(probe)]) == []
    print("pg_isready_probe_contract: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
