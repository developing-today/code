"""Synchronize the checked-in public-shell example, not release evidence."""

import argparse
import json
import math
from pathlib import Path
import re
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory


ROOT = Path(__file__).resolve().parents[2]
CONTRACT = ROOT / "pkgs/id/contract/shell-contract.v1.json"
FIXTURE = CONTRACT.parent / "examples/public-shell"


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def reject_nonfinite(token):
    raise ValueError(f"invalid JSON numeric token: {token}")


def finite_float(token):
    value = float(token)
    if not math.isfinite(value):
        raise ValueError("JSON number exceeds the finite float range")
    return value


def decode(data):
    return json.loads(
        data,
        object_pairs_hook=unique_object,
        parse_constant=reject_nonfinite,
        parse_float=finite_float,
    )


def validate_contract(contract):
    """Check metadata that the transcript checker does not compare."""
    if not isinstance(contract, dict):
        raise ValueError("shell contract root must be a JSON object")
    if (
        contract.get("contract") != "id-shell"
        or type(contract.get("version")) is not int
    ):
        raise ValueError("expected an id-shell contract with an integer version")
    if type(contract.get("revision")) is not int or contract["revision"] < 0:
        raise ValueError("expected a nonnegative shell contract revision")
    for field in ("classes", "phases", "client_frames", "server_frames"):
        if not isinstance(contract.get(field), dict) or not contract[field]:
            raise ValueError(f"shell contract needs a nonempty {field} map")
    for name, frame in contract["client_frames"].items():
        if not isinstance(frame, dict) or not isinstance(frame.get("fields"), dict):
            raise ValueError(f"client frame {name}: expected a fields map")
        classification = frame.get("class")
        if (
            not isinstance(classification, str)
            or classification not in contract["classes"]
        ):
            raise ValueError(f"client frame {name}: unknown class {classification!r}")
        phases = frame.get("phases")
        if not isinstance(phases, list) or not phases:
            raise ValueError(f"client frame {name}: expected nonempty phases")
        if any(not isinstance(p, str) or p not in contract["phases"] for p in phases):
            raise ValueError(f"client frame {name}: unknown phase in {phases!r}")
        if len(phases) != len(set(phases)):
            raise ValueError(f"client frame {name}: duplicate phase")
        if "opens" in frame:
            opens = frame["opens"]
            # A terminal reply may close the session; "closed" is not a
            # phase in which another client frame can be received.
            if not isinstance(opens, str) or (
                opens != "closed" and opens not in contract["phases"]
            ):
                raise ValueError(
                    f"client frame {name}: unknown destination phase {opens!r}"
                )
    for name, frame in contract["server_frames"].items():
        if not isinstance(frame, dict) or not isinstance(frame.get("fields"), dict):
            raise ValueError(f"server frame {name}: expected a fields map")

    for side in ("client_frames", "server_frames"):
        for name, frame in contract[side].items():
            for field_name, field in frame["fields"].items():
                if not isinstance(field, dict):
                    continue
                lower, upper = field.get("min"), field.get("max")
                if type(lower) is int and type(upper) is int and lower > upper:
                    raise ValueError(
                        f"{side} {name}.{field_name}: minimum exceeds maximum"
                    )


def encode(value):
    return (
        json.dumps(value, indent=2, ensure_ascii=False, allow_nan=False) + "\n"
    ).encode()


def digest(data):
    value = (
        subprocess.run(
            ["b3sum", "--no-names"], input=data, capture_output=True, check=True
        )
        .stdout.decode()
        .strip()
    )
    if not re.fullmatch(r"[a-f0-9]{64}", value):
        raise ValueError("unexpected b3sum output")
    return value


def read_example(name):
    content = (FIXTURE / name).read_bytes()
    return content, decode(content)


def encode_changed(original, value):
    # Preserve exact bytes for a semantically unchanged input. In particular,
    # its hash is part of the checker report and must not drift on a no-op.
    # Sorted JSON ignores object key order but does not inherit Python's
    # equality between True, 1, and 1.0. Never hash the comparison form.
    before = json.dumps(decode(original), sort_keys=True, allow_nan=False)
    after = json.dumps(value, sort_keys=True, allow_nan=False)
    return original if before == after else encode(value)


def generate(binary):
    contract_bytes = CONTRACT.read_bytes()
    contract = decode(contract_bytes)
    validate_contract(contract)
    pin = {key: contract[key] for key in ("version", "revision")}
    pin["digest"] = f"blake3:{digest(contract_bytes)}"

    suite_original, suite = read_example("suite.json")
    lock_original, lock = read_example("runner.lock.json")
    listing_original, listing = read_example("listing/listing.json")
    for document in (suite, lock, listing):
        document["contract"] = pin
    suite_bytes = encode_changed(suite_original, suite)

    # Run the normal checker on copies so failure never rewrites tracked files.
    # Only copy regular files from within the checked-in example.
    inputs = {
        suite["workflow_evidence"],
        *(shell["session"] for shell in suite["shells"]),
    }
    with TemporaryDirectory(prefix="id-public-shell-") as temp:
        work = Path(temp)
        for name in sorted(inputs):
            relative = Path(name)
            source = FIXTURE / relative
            if (
                relative.is_absolute()
                or ".." in relative.parts
                or not source.resolve().is_relative_to(FIXTURE.resolve())
                or not source.is_file()
                or relative == Path("suite.json")
            ):
                raise ValueError(f"not an example input file: {name}")
            dest = work / relative
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, dest)
        (work / "suite.json").write_bytes(suite_bytes)
        run = subprocess.run(
            [binary, "world", "contract", "--check-suite", "suite.json", "--json"],
            cwd=work,
            capture_output=True,
        )
        if run.returncode:
            detail = (run.stderr or run.stdout).decode(errors="replace").strip()
            raise ValueError(f"ID checker failed: {detail}")
        report_bytes = run.stdout

    report = decode(report_bytes)
    if not isinstance(report, dict):
        raise ValueError("checker report must be a JSON object")
    expected_contract = {
        "name": contract["contract"],
        "version": pin["version"],
        "revision": pin["revision"],
        "digest": {"algorithm": "blake3", "value": pin["digest"][7:]},
    }
    if report.get("contract") != expected_contract:
        raise ValueError(
            "ID checker embeds a different contract; build it from this checkout"
        )
    if report.get("manifest") != {
        "path": "suite.json",
        "digest": {"algorithm": "blake3", "value": digest(suite_bytes)},
    }:
        raise ValueError("checker report is not bound to the generated suite")
    if report.get("profile") != "strict-public/v1" or report.get("passed") is not True:
        raise ValueError("example suite did not produce a passing strict-public report")
    kit = report["kit"]
    crates = ROOT / "pkgs/id/crates"
    source_paths = (
        "id-cli/src/commands/world.rs",
        "id-cli/src/commands/world/contract_check.rs",
        "id-worlds/src/shell_contract.rs",
    )
    source_hash = digest(
        b"".join((crates / path).read_bytes() for path in source_paths)
    )
    if kit["source_digest"] != {"algorithm": "blake3", "value": source_hash}:
        raise ValueError(
            "checker source differs from this checkout; rebuild the ID CLI"
        )
    lock["runner"] = kit["name"]
    lock["version"] = kit["version"]

    evidence = [
        entry for entry in listing["evidence"] if entry["kind"] == "conformance-report"
    ]
    if len(evidence) != 1:
        raise ValueError("example listing should cite exactly one conformance report")
    evidence[0]["digest"] = f"blake3:{digest(report_bytes)}"
    return {
        "suite.json": suite_bytes,
        "runner.lock.json": encode_changed(lock_original, lock),
        "listing/listing.json": encode_changed(listing_original, listing),
        "listing/report.json": report_bytes,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument(
        "--check", action="store_true", help="check without changing tracked files"
    )
    modes.add_argument(
        "--write", action="store_true", help="rewrite stale example files"
    )
    parser.add_argument(
        "--id", required=True, help="path to ID CLI built from this checkout"
    )
    args = parser.parse_args()
    try:
        binary = shutil.which(args.id)
        if binary is None:
            raise ValueError(f"ID checker is not executable: {args.id}")
        updates = generate(str(Path(binary).resolve()))
        stale = [
            name
            for name, content in updates.items()
            if not (FIXTURE / name).exists() or (FIXTURE / name).read_bytes() != content
        ]
        if not stale:
            print("Public-shell example fixtures are current.")
            return 0
        if args.check:
            raise ValueError(
                "stale public-shell example files (rerun with --write): "
                + ", ".join(stale)
            )
        for name in stale:
            (FIXTURE / name).write_bytes(updates[name])
        print("Updated public-shell example files: " + ", ".join(stale))
        return 0
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        subprocess.SubprocessError,
    ) as error:
        print(f"public-shell fixtures: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
