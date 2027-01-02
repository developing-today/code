"""Generate exact-head Roc conformance evidence from dedicated public fixtures.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` before checking Git/compiler
identity or reading evidence files; unaccounted arguments exit with status 2.
"""

import argparse
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from roc_kit_catalog import package_inventory

ROOT = Path(__file__).resolve().parents[1]
VERSION = re.compile(r"Roc compiler version\s+([^\s]+)")
PASS = re.compile(r"^All \(([1-9][0-9]*)\) tests passed in .+$", re.MULTILINE)
ANSI = re.compile(r"\x1b\[[0-?]*[ -/]*[@-~]")
STATUSES = {"suite-passed", "failed", "not-run", "no-dedicated-fixture"}
MAX_RECORD_BYTES = 1024 * 1024
DEDICATED_EXTERNAL = {"id-portions": "scripts/roc-fixtures/portions/package.roc"}
# This package exists specifically to execute cross-package public-API witnesses.
STANDALONE_WITNESSES = {"id-starter-witness": "packages/id-starter-witness/package.roc"}


def invoke(root, args, *, timeout=20):
    return subprocess.run(args, cwd=root, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, timeout=timeout,
                          text=True, errors="replace", check=False)


def required(result, label):
    if result.returncode:
        raise ValueError(f"{label} failed: {result.stdout.strip()}")
    return result.stdout.strip()


def identity(root):
    head = required(invoke(root, ["git", "rev-parse", "HEAD"]), "verify Git HEAD")
    if not re.fullmatch(r"[a-f0-9]{40,64}", head):
        raise ValueError("expected a full Git HEAD")
    dirty = required(invoke(root, ["git", "status", "--porcelain=v1",
                                  "--untracked-files=all"]), "check source tree")
    if dirty:
        raise ValueError("source tree is dirty; use a clean checkout and store records outside it")
    pin = (root / "nix/roc-version").read_text(encoding="utf-8").strip()
    line = required(invoke(root, ["roc", "--version"]), "read Roc version")
    version = VERSION.fullmatch(line)
    if not pin or not version or version[1] != pin:
        raise ValueError(f"Roc compiler differs from the pin {pin!r}: {line!r}")
    return {"revision": head, "roc": pin}


def base_rows(root):
    for item in package_inventory(root):
        own = (Path(item["manifest"]).parent / "tests/package.roc").as_posix()
        candidates = (own, DEDICATED_EXTERNAL.get(item["package"]))
        fixture = next((path for path in candidates if path and
                        path in item["consumer_manifests"]), None)
        standalone = STANDALONE_WITNESSES.get(item["package"])
        if fixture is None and standalone == item["manifest"] and (root / standalone).is_file():
            fixture = standalone
        yield {
            "package": item["package"],
            "modules": item["modules"],
            "import_policy": item["import_policy"],
            "import_tier": item["import_tier"],
            "fixture": fixture,
        }


def verdict(result):
    if result.returncode:
        return ("failed", None)
    totals = PASS.findall(ANSI.sub("", result.stdout))
    if len(totals) != 1:
        return ("failed", None)
    return ("suite-passed", int(totals[0]))


def generate(root, selected, *, run=invoke):
    source = identity(root)
    rows = list(base_rows(root))
    selected = ({row["package"] for row in rows if row["fixture"] is not None}
                if selected is None else set(selected))
    unknown = selected - {row["package"] for row in rows}
    if unknown:
        raise ValueError("unknown package(s): " + ", ".join(sorted(unknown)))
    for row in rows:
        row["aggregate_tests"] = None
        if not row["fixture"]:
            row["status"] = "no-dedicated-fixture"
        elif row["package"] not in selected:
            row["status"] = "not-run"
        else:
            try:
                result = run(root, ["roc", "test", row["fixture"]], timeout=120)
                row["status"], row["aggregate_tests"] = verdict(result)
                if row["status"] == "failed":
                    print(f"{row['package']}: {result.stdout[-4000:]}", file=sys.stderr)
            except subprocess.TimeoutExpired:
                row["status"] = "failed"
                print(f"{row['package']}: consumer timed out", file=sys.stderr)
    if identity(root) != source:
        raise ValueError("source or compiler changed during verification")
    return {"schema": 2, **source, "packages": rows}


def check(root, data, *, required=(), require_all=False):
    if not isinstance(data, dict) or type(data.get("schema")) is not int or data["schema"] != 2:
        raise ValueError("unknown conformance record schema")
    if set(data) != {"schema", "revision", "roc", "packages"}:
        raise ValueError("unexpected conformance record fields")
    source = identity(root)
    if any(data.get(key) != value for key, value in source.items()):
        raise ValueError("stale record: Git revision or compiler differs")
    expected = list(base_rows(root))
    actual = data.get("packages")
    if not isinstance(actual, list) or len(actual) != len(expected):
        raise ValueError("stale record: package inventory differs")
    for row, facts in zip(actual, expected):
        if not isinstance(row, dict) or any(row.get(key) != value for key, value in facts.items()):
            raise ValueError("stale record: recorded package surface differs")
        if set(row) != (facts.keys() | {"status", "aggregate_tests"}):
            raise ValueError("unexpected conformance package fields")
        status, tests = row.get("status"), row.get("aggregate_tests")
        if not isinstance(status, str) or status not in STATUSES:
            raise ValueError("invalid witness status")
        if (status == "no-dedicated-fixture") != (facts["fixture"] is None):
            raise ValueError("invalid dedicated fixture status")
        if status == "suite-passed":
            if type(tests) is not int or tests <= 0:
                raise ValueError("a passing suite needs a positive aggregate test count")
        elif tests is not None:
            raise ValueError("only passing suites have aggregate test counts")

    statuses = {row["package"]: row["status"] for row in actual}
    if require_all:
        if not statuses:
            raise ValueError("no packages in the conformance inventory")
        gaps = [f"{name} ({status})" for name, status in statuses.items()
                if status != "suite-passed"]
        if gaps:
            raise ValueError("missing passing witnesses: " + ", ".join(gaps))
    for name in required:
        if name not in statuses:
            raise ValueError(f"unknown required package: {name}")
        if statuses[name] != "suite-passed":
            raise ValueError(f"{name}: required passing witness, recorded {statuses[name]}")


def combine(root, records, *, required=(), require_all=False):
    """Union matching captures without rerunning their fixture suites."""
    combined = None
    for evidence in records:
        check(root, evidence)
        if combined is None:
            combined = {**evidence, "packages": [dict(row) for row in evidence["packages"]]}
            continue
        for prior, incoming in zip(combined["packages"], evidence["packages"]):
            if incoming["status"] == "not-run":
                continue
            if prior["status"] == "not-run":
                prior.update(incoming)
            elif (prior["status"], prior["aggregate_tests"]) != (
                incoming["status"], incoming["aggregate_tests"]
            ):
                raise ValueError(f"{prior['package']}: conflicting recorded witness outcomes")
    if combined is None:
        raise ValueError("at least one conformance record is required")
    check(root, combined, required=required, require_all=require_all)
    return combined


def markdown(record):
    rows = ["# Roc package conformance", "",
            f"Git revision: `{record['revision']}`; Roc: `{record['roc']}`.", "",
            "Roc counts all assertions in each suite invocation, including dependencies. Direct fixture execution is not separately counted.",
            "Import tier is a source guard classification, not proof of runtime purity.",
            "", "| Package | Exports | Zero-dependency claim | Import tier | Dedicated fixture | Witness |",
            "| --- | --- | --- | --- | --- | --- |"]
    for row in record["packages"]:
        info = f"{row['status']} ({row['aggregate_tests']})" if row["aggregate_tests"] else row["status"]
        exports = ", ".join(row["modules"])
        fixture = row["fixture"] or "none"
        rows.append(f"| {row['package']} | {exports} | {row['import_policy']} | {row['import_tier']} | {fixture} | {info} |")
    return "\n".join(rows)


def render_checked(root, record, *, required=(), require_all=False):
    """Render fresh recorded evidence without invoking consumer tests."""
    check(root, record, required=required, require_all=require_all)
    return markdown(record)


def record_status(record, selected):
    """A capture succeeds only when at least one requested witness passed and none failed."""
    rows = record["packages"]
    requested = [row for row in rows if
                 (row["fixture"] is not None if selected is None else row["package"] in selected)]
    return int(not requested or any(row["status"] != "suite-passed" for row in requested))


def unique_record_object(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError(f"duplicate conformance record field: {name}")
        result[name] = value
    return result


def reject_nonfinite_record_value(value):
    raise ValueError(f"non-finite conformance record value: {value}")


def read_record(path):
    not_regular = f"{str(path)!r}: conformance JSON evidence must be a regular file"
    if not stat.S_ISREG(path.stat().st_mode):
        raise ValueError(not_regular)
    # Nonblocking open plus a descriptor check prevents waiting on a special
    # file substituted after stat on platforms that provide O_NONBLOCK.
    def open_evidence(name, flags):
        return os.open(name, flags | getattr(os, "O_NONBLOCK", 0))
    with open(path, "rb", opener=open_evidence) as stream:
        if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
            raise ValueError(not_regular)
        raw = stream.read(MAX_RECORD_BYTES + 1)
    try:
        if len(raw) > MAX_RECORD_BYTES:
            raise ValueError("conformance JSON evidence exceeds the byte limit (1 MiB)")
        return json.loads(
            raw.decode("utf-8"),
            object_pairs_hook=unique_record_object,
            parse_constant=reject_nonfinite_record_value,
        )
    except RecursionError as error:
        raise ValueError(f"{str(path)!r}: conformance JSON evidence is nested too deeply") from error
    except ValueError as error:
        raise ValueError(f"{str(path)!r}: {error}") from error


def emit_json(record):
    payload = json.dumps(record, indent=2)
    if len(payload.encode("utf-8")) + 1 > MAX_RECORD_BYTES:
        raise ValueError("conformance JSON evidence exceeds the byte limit (1 MiB)")
    print(payload)


def nonempty_path(raw):
    if not raw or not raw.strip() or "\x00" in raw:
        raise argparse.ArgumentTypeError("path must not be empty")
    return Path(raw)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    sub = parser.add_subparsers(dest="action", required=True)
    write = sub.add_parser(
        "record",
        allow_abbrev=False,
        epilog="For a full capture, first prepare the ignored sprite gallery "
        "using packages/id-sprites/ensure-gallery.sh in the pinned build environment.",
    )
    selection = write.add_mutually_exclusive_group(required=True)
    selection.add_argument("--package", action="append",
                           help="Run a named package's dedicated fixture; repeat to verify more packages")
    selection.add_argument("--all-dedicated", action="store_true",
                           help="Run every discovered dedicated fixture; list missing fixtures as unverified")
    write.add_argument("--format", choices=("json", "markdown"), default="markdown")
    verify = sub.add_parser("check", allow_abbrev=False)
    verify.add_argument("record", type=nonempty_path, help="JSON evidence generated by record --format json")
    render = sub.add_parser("render", allow_abbrev=False)
    render.add_argument("record", type=nonempty_path, help="Render fresh JSON evidence without rerunning suites")
    join = sub.add_parser("combine", allow_abbrev=False, help="Combine matching JSON evidence without rerunning suites")
    join.add_argument("records", nargs="+", type=nonempty_path)
    for reader in (verify, render, join):
        reader.add_argument("--require-passed", action="append", default=[], metavar="PACKAGE",
                            help="Require a passing recorded witness (repeat for more packages)")
        reader.add_argument("--require-all-passed", action="store_true",
                            help="Require a passing recorded witness for every package in the inventory")
    args = parser.parse_args(argv)
    if args.action == "record" and args.package:
        for name in args.package:
            if not name.strip() or "\x00" in name:
                parser.error("--package must be non-empty")
    if args.action in ("check", "render", "combine"):
        for name in args.require_passed:
            if not name.strip() or "\x00" in name:
                parser.error("--require-passed must be non-empty")
    return args


def main(argv=None):
    args = parse_args(argv)
    try:
        if args.action == "record":
            selected = None if args.all_dedicated else set(args.package)
            record = generate(ROOT, selected)
            if args.format == "json":
                emit_json(record)
            else:
                print(markdown(record))
            return record_status(record, selected)
        if args.action == "combine":
            record = combine(ROOT, (read_record(path) for path in args.records), required=args.require_passed,
                             require_all=args.require_all_passed)
            emit_json(record)
            return 0
        evidence = read_record(args.record)
        if args.action == "render":
            print(render_checked(ROOT, evidence, required=args.require_passed,
                                 require_all=args.require_all_passed))
            return 0
        check(ROOT, evidence, required=args.require_passed,
              require_all=args.require_all_passed)
        print("Roc conformance evidence matches this revision and compiler.")
        return 0
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        print(error, file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
