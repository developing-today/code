#!/usr/bin/env python3
"""Strict Python-client compatibility selector (code#16088).

CLI: health | jobs | kill JOB | exec-batch FILE.json |
     exec|run [--cwd DIR] [--timeout S] [--shell] -- COMMAND... |
     poll JOB [--wait S] | fetch [--chunk BYTES] PATH OUT
All arguments are validated before any subprocess or side effect (#3352).
Transport implementation remains in laptop-agent-legacy.py until the selected
fleet binary explicitly advertises the versioned Python CLI contract.
"""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import selectors
import shutil
import signal
import subprocess
import sys
import time

CONTRACT = "laptop-agent-python-cli/v1"
PROBE_TIMEOUT_S = 2.0
PROBE_MAX_BYTES = 65536
_legacy = None


def _load_legacy():
    global _legacy
    if _legacy is None:
        spec = importlib.util.spec_from_file_location(
            "laptop_agent_legacy", Path(__file__).with_name("laptop-agent-legacy.py")
        )
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        _legacy = module
    return _legacy


def _parser(name):
    return argparse.ArgumentParser(
        prog=f"laptop-agent.py {name}".rstrip(), allow_abbrev=False
    )


def _job_id_ok(job):
    # A job id is interpolated into a request path (/jobs/<id>/kill)
    # and, for poll, into a local offset-file path (<id>.json). A
    # slash, "?", "#" or ".." would escape both; a leading "-" or
    # "." reads as an option or a dotfile. Real ids (daemon-issued,
    # sshfb-<hex>) are plain ASCII tokens: str.isalnum() alone would
    # admit Unicode letters/digits (which neither path expects),
    # and an unbounded id overflows the offset filename long before
    # it names a job.
    return (
        0 < len(job) <= 128
        and job.isascii()
        and job[0].isalnum()
        and ".." not in job
        and all(ch.isalnum() or ch in "._-" for ch in job)
    )


def _visible(s):
    # A path/command made only of whitespace, controls, or BiDi
    # formatting (U+202A-202E, U+2066-2069) passes a strip() check
    # yet names nothing a human can see or type back: downstream it
    # is a directory/file/command that cannot be the intended one.
    return any(
        not ch.isspace()
        and not (ord(ch) < 32 or ord(ch) == 127)
        and not (0x202A <= ord(ch) <= 0x202E or 0x2066 <= ord(ch) <= 0x2069)
        for ch in s
    )


def validate(argv):
    """Strict full CLI declaration; return legacy-compatible spelling."""
    root = _parser("")
    verbs = ("health", "jobs", "kill", "exec-batch", "exec", "run", "poll", "fetch")
    if not argv or argv[0] in ("-h", "--help"):
        root.add_argument("command", choices=verbs)
        root.parse_args(argv)
    sub, rest = argv[0], argv[1:]
    if sub not in verbs:
        root.error(f"unknown command {sub!r}")
    ap = _parser(sub)
    if sub in ("exec", "run"):
        ap.add_argument("--cwd")
        ap.add_argument("--timeout", type=int, default=120)
        ap.add_argument("--shell", action="store_true")
        i = rest.index("--") if "--" in rest else len(rest)
        opts = ap.parse_args(rest[:i])
        if i == len(rest) or not rest[i + 1 :]:
            ap.error("no command given (use -- cmd...)")
        if not 1 <= opts.timeout <= 86400:
            ap.error("--timeout must be 1..86400")
        if opts.cwd is not None and (
            not _visible(opts.cwd)
            or any(ord(ch) < 32 or ord(ch) == 127 for ch in opts.cwd)
        ):
            ap.error("--cwd must not be empty or contain controls")
        if not _visible(rest[i + 1]):
            ap.error("command must not be empty")
    elif sub == "fetch":
        ap.add_argument("--chunk", type=int, default=1 << 20)
        ap.add_argument("path")
        ap.add_argument("out")
        opts = ap.parse_args(rest)
        if not 1 <= opts.chunk <= 1 << 20:
            ap.error("--chunk must be 1..1048576")
        if (
            not _visible(opts.path)
            or not _visible(opts.out)
            or any(ord(ch) < 32 or ord(ch) == 127 for ch in opts.path + opts.out)
        ):
            ap.error("fetch path and out must not be empty or contain controls")
        # Legacy fetch/poll parse manually: normalize --option=value too.
        return [sub, "--chunk", str(opts.chunk), opts.path, opts.out]
    elif sub == "poll":
        ap.add_argument("job")
        ap.add_argument("--wait", type=int, default=0)
        opts = ap.parse_args(rest)
        if not 0 <= opts.wait <= 86400:
            ap.error("--wait must be 0..86400")
        if not _job_id_ok(opts.job):
            ap.error("job must be a plain job id (letters, digits, ._- )")
        return [sub, opts.job, "--wait", str(opts.wait)]
    else:
        if sub == "kill":
            ap.add_argument("job")
        elif sub == "exec-batch":
            ap.add_argument("file")
        opts = ap.parse_args(rest)
        if sub in ("kill", "exec-batch") and not _visible(
            getattr(opts, "job", None) or getattr(opts, "file", None) or ""
        ):
            ap.error(f"{sub} argument must not be empty")
        if sub == "exec-batch" and any(
            ord(ch) < 32 or ord(ch) == 127 for ch in opts.file
        ):
            ap.error("exec-batch file must not contain controls")
        if sub == "kill" and not _job_id_ok(opts.job):
            ap.error("job must be a plain job id (letters, digits, ._- )")
        # Normalize like poll/fetch: argparse accepts a "--"
        # separator ("kill -- JOB", "exec-batch -- FILE"), but the
        # legacy transport reads rest[0] verbatim, so forwarding
        # the original spelling would kill job "--" or read a
        # file named "--" instead of the validated argument.
        if sub == "kill":
            return [sub, opts.job]
        if sub == "exec-batch":
            return [sub, opts.file]
        return [sub]
    return list(argv)


def compatible(document):
    """Availability alone, version strings, and unknown contracts prove nothing."""
    return (
        isinstance(document, dict)
        and isinstance(document.get("compatibility_contracts"), list)
        and CONTRACT in document["compatibility_contracts"]
        and isinstance(document.get("domains"), list)
        and any(
            isinstance(d, dict)
            and d.get("name") == "laptop-agent"
            and d.get("available") is True
            and d.get("state") == "available"
            for d in document["domains"]
        )
    )


def probe(binary):
    """Fresh, local-only capability probe; bounded time AND output, never cached."""
    proc = None
    reaped = False
    try:
        proc = subprocess.Popen(
            [binary, "capabilities"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        deadline = time.monotonic() + PROBE_TIMEOUT_S
        output = bytearray()
        with selectors.DefaultSelector() as ready:
            ready.register(proc.stdout, selectors.EVENT_READ)
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not ready.select(remaining):
                    return False
                chunk = os.read(
                    proc.stdout.fileno(), min(4096, PROBE_MAX_BYTES + 1 - len(output))
                )
                if not chunk:
                    break
                output.extend(chunk)
                if len(output) > PROBE_MAX_BYTES:
                    return False
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return False
        status = proc.wait(timeout=remaining)
        reaped = True
        if status != 0:
            return False
        return compatible(json.loads(output))
    except (OSError, ValueError, RecursionError, subprocess.TimeoutExpired):
        return False
    finally:
        if proc is not None:
            if not reaped:
                # Also reap descendants that inherited stdout on
                # timeout/oversize. The leader is unreaped here, so its
                # pid (the pgid) cannot have been reused. Once wait()
                # has reaped it, killpg could hit an unrelated group
                # that recycled the pid, so it is skipped then.
                try:
                    os.killpg(proc.pid, signal.SIGKILL)
                except (ProcessLookupError, PermissionError):
                    pass
                proc.wait()
            proc.stdout.close()


def select_main():
    argv = sys.argv[1:]
    legacy_argv = validate(argv)
    binary = shutil.which("fleet")
    if binary and not os.path.isabs(binary):
        # A relative PATH entry ("." or "bin") resolves against the
        # caller's cwd: probing/exec'ing that fleet would run whatever
        # binary the current directory happens to contain. Only an
        # absolute PATH entry names the installed fleet; otherwise
        # fall through to the legacy transport.
        binary = None
    if binary and probe(binary):
        try:
            # Process replacement preserves stdin/stdout/stderr, env, signals,
            # argv boundaries and exit status. NEVER replay after this point.
            os.execv(binary, [binary, "laptop-agent", *argv])
        except OSError as exc:
            print(f"laptop-agent: cannot exec selected fleet: {exc}", file=sys.stderr)
            raise SystemExit(126)
    sys.argv[1:] = legacy_argv
    _load_legacy().main()


if __name__ == "__main__":
    select_main()
else:
    # Historical import API, including assignments to module globals used by
    # transport functions. A __getattr__ proxy would split those globals.
    # Execute only the frozen implementation, never the selector/probe, for
    # broker imports (including importlib callers not entered in sys.modules).
    _legacy_path = Path(__file__).with_name("laptop-agent-legacy.py")
    exec(compile(_legacy_path.read_bytes(), str(_legacy_path), "exec"), globals())
