"""Check the size of a final, already validated Roc web/program Wasm artifact.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` before inspecting any artifact;
unaccounted or malformed inputs exit with status 2.
"""

import argparse
import json
import os
from pathlib import Path
import re
import stat
import sys

EXCLUSIVE_DEFAULT = 400_000
WASM_V1 = b"\x00asm\x01\x00\x00\x00"


def inspect_size(path):
    """Read its fixed header and report bytes of the same opened file."""
    if path.is_symlink() or not path.is_file():
        raise ValueError("expected a regular Wasm artifact, not a link or directory")
    with path.open("rb") as stream:
        meta = os.fstat(stream.fileno())
        if not stat.S_ISREG(meta.st_mode) or stream.read(len(WASM_V1)) != WASM_V1:
            raise ValueError("not a core Wasm v1 artifact")
        return meta.st_size


def budget_value(text):
    if not re.fullmatch(r"[1-9][0-9]{0,9}", text):
        raise argparse.ArgumentTypeError("budget must be a positive whole number of bytes")
    value = int(text)
    if value <= len(WASM_V1):
        raise argparse.ArgumentTypeError("exclusive budget must exceed the Wasm header size")
    return value


def safe_label(text):
    chars = text.strip()
    bounded = chars[:120]
    return ascii(bounded + ("..." if len(chars) > len(bounded) else ""))


def nonempty_path(raw):
    if not raw or not raw.strip() or "\x00" in raw:
        raise argparse.ArgumentTypeError("artifact path must not be empty")
    return Path(raw)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("artifact", type=nonempty_path)
    parser.add_argument("--app", required=True, help="app and build surface for diagnostics")
    parser.add_argument("--limit-bytes", type=budget_value, default=EXCLUSIVE_DEFAULT,
                        help="exclusive ceiling (default: 400000 bytes)")
    parser.add_argument("--override-reason", help="required for a ceiling over the default")
    parser.add_argument("--json", action="store_true",
                        help="emit machine-readable JSON metrics for CI/cloud dashboards")
    args = parser.parse_args(argv)
    if not args.app.strip() or "\x00" in args.app:
        parser.error("--app must not be empty")
    if args.limit_bytes > EXCLUSIVE_DEFAULT and not (args.override_reason or "").strip():
        parser.error("raising the default ceiling requires a nonempty --override-reason")
    if args.override_reason is not None and (not args.override_reason.strip() or "\x00" in args.override_reason):
        parser.error("--override-reason must not be empty")
    app = safe_label(args.app)
    try:
        size = inspect_size(args.artifact)
    except (OSError, ValueError) as error:
        print(f"{app}: cannot measure Wasm artifact: {safe_label(str(error))}", file=sys.stderr)
        return 2
    within = size < args.limit_bytes
    headroom_bytes = (args.limit_bytes - 1) - size
    if args.json:
        payload = {
            "app": args.app.strip(),
            "size_bytes": size,
            "limit_bytes": args.limit_bytes,
            "headroom_bytes": headroom_bytes,
            "within_budget": within,
        }
        if args.limit_bytes > EXCLUSIVE_DEFAULT:
            payload["override_reason"] = args.override_reason.strip()
        print(json.dumps(payload, sort_keys=True), file=sys.stdout if within else sys.stderr)
        return 0 if within else 1
    result = "within budget" if within else "over budget or at exclusive ceiling"
    details = f"{app}: {size} bytes; must be below {args.limit_bytes} bytes ({result})"
    if args.limit_bytes > EXCLUSIVE_DEFAULT:
        details += f"; override: {safe_label(args.override_reason)}"
    print(details, file=sys.stdout if within else sys.stderr)
    return 0 if within else 1


if __name__ == "__main__":
    raise SystemExit(main())
