"""Build a Roc Wasm module with an exact-compiler receipt, or check a bundle.

Receipt schema 2 (#26108) also records the source entry's name and SHA-256,
so a bundle names what was compiled, not only what compiled it. Schema 1
receipts (compiler + artifact only) remain checkable. ``check --source
ENTRY.roc`` additionally verifies that recorded source against the actual
entry file (name and digest); a schema 1 receipt has no source to verify
against, so combining it with ``--source`` fails closed.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` before resolving tools or
touching files; unaccounted or malformed options exit with status 2.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
from shutil import rmtree, which
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ARTIFACT = "module.wasm"
RECEIPT = "provenance.json"
HEX256 = re.compile(r"[0-9a-f]{64}")
MEMORY_DIGITS = re.compile(r"[1-9][0-9]{0,9}")


def digest(path):
    with path.open("rb") as stream:
        state = hashlib.sha256()
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            state.update(chunk)
        return state.hexdigest()


def executable(preference):
    command = which(preference)
    if not command:
        raise ValueError(f"Roc compiler not found: {preference}")
    file = Path(command).resolve(strict=True)
    if not file.is_file():
        raise ValueError("Roc compiler must be a regular file")
    return file


def compiler_identity(compiler, expected):
    if not expected:
        raise ValueError("the Roc compiler pin is empty")
    prior = digest(compiler)
    result = subprocess.run([str(compiler), "version"], capture_output=True,
                            text=True, timeout=15, check=False)
    if result.returncode or result.stdout.strip() != f"Roc compiler version {expected}" or result.stderr.strip():
        raise ValueError(f"Roc compiler does not match pin {expected}: "
                         f"{(result.stdout + result.stderr).strip()}")
    if digest(compiler) != prior:
        raise ValueError("Roc compiler changed while reading its version")
    return {"version": expected, "entrypoint_sha256": prior}


def artifact_identity(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError("module.wasm must be a regular file")
    with path.open("rb") as stream:
        if stream.read(8) != b"\x00asm\x01\x00\x00\x00":
            raise ValueError("module.wasm does not have a core WebAssembly v1 header")
    return {"name": ARTIFACT, "sha256": digest(path)}


def build(compiler, pin, entry, bundle, memory=None):
    entry = entry.resolve(strict=True)
    if entry.suffix != ".roc" or not entry.is_file():
        raise ValueError("entry must be a regular .roc source file")
    bundle = bundle.absolute()
    identity = compiler_identity(compiler, pin)
    source = {"name": entry.name, "sha256": digest(entry)}
    bundle.mkdir(mode=0o700)  # exclusive: never replace a prior bundle
    try:
        artifact = bundle / ARTIFACT
        args = [str(compiler), "build", entry.name, "--target=wasm32", f"--output={artifact}"]
        if memory is not None:
            args.append(f"--wasm-memory={memory}")
        subprocess.run(args, cwd=entry.parent, timeout=240, check=True)
        if digest(compiler) != identity["entrypoint_sha256"]:
            raise ValueError("Roc compiler changed during build")
        if digest(entry) != source["sha256"]:
            raise ValueError("Roc source entry changed during build")
        data = {"schema": 2, "compiler": identity, "source": source,
                "artifact": artifact_identity(artifact)}
        with (bundle / RECEIPT).open("x", encoding="utf-8") as stream:
            json.dump(data, stream, sort_keys=True, indent=2)
            stream.write("\n")
        return data
    except BaseException:
        rmtree(bundle)
        raise


def unique_fields(pairs):
    fields = {}
    for key, value in pairs:
        if key in fields:
            raise ValueError("duplicate field in Roc provenance receipt")
        fields[key] = value
    return fields


def read_receipt(bundle):
    receipt = bundle / RECEIPT
    if receipt.is_symlink() or not receipt.is_file() or receipt.stat().st_size > 4096:
        raise ValueError("expected a small, regular provenance.json")
    data = json.loads(receipt.read_text(encoding="utf-8"), object_pairs_hook=unique_fields)
    if not isinstance(data, dict) or type(data.get("schema")) is not int \
            or data["schema"] not in (1, 2):
        raise ValueError("unsupported Roc provenance schema")
    expected = {"schema", "compiler", "artifact"}
    if data["schema"] == 2:
        expected.add("source")
    if set(data) != expected:
        raise ValueError("unexpected fields in Roc provenance receipt")
    if data["schema"] == 2:
        source = data["source"]
        if (not isinstance(source, dict) or set(source) != {"name", "sha256"}
                or not isinstance(source["sha256"], str)
                or not HEX256.fullmatch(source["sha256"])
                or not isinstance(source["name"], str)
                or not source["name"].endswith(".roc")
                or Path(source["name"]).name != source["name"]):
            raise ValueError("invalid source receipt")
    for field, extra, hash_field in [("compiler", "version", "entrypoint_sha256"),
                                     ("artifact", "name", "sha256")]:
        piece = data.get(field)
        if (not isinstance(piece, dict) or set(piece) != {hash_field, extra}
                or not isinstance(piece[hash_field], str) or not HEX256.fullmatch(piece[hash_field])):
            raise ValueError(f"invalid {field} receipt")
    version = data["compiler"]["version"]
    if not isinstance(version, str) or not version.strip() or version.strip() != version:
        raise ValueError("invalid compiler version in Roc provenance receipt")
    if data["artifact"]["name"] != ARTIFACT:
        raise ValueError("invalid Wasm artifact name in Roc provenance receipt")
    return data


def source_identity(entry):
    if entry.suffix != ".roc" or not entry.is_file():
        raise ValueError("source entry must be a regular .roc source file")
    return {"name": entry.name, "sha256": digest(entry)}


def check(compiler, pin, bundle, source=None):
    data = read_receipt(bundle)
    if source is not None:
        if data["schema"] != 2:
            raise ValueError("receipt schema 1 does not record a source entry; "
                             "cannot verify --source")
        if source_identity(source) != data["source"]:
            raise ValueError("source entry name or SHA-256 differs from receipt")
    if data["compiler"]["version"] != pin:
        raise ValueError("Roc compiler version in receipt differs from pin")
    if data["compiler"] != compiler_identity(compiler, pin):
        raise ValueError("Roc compiler version or entrypoint SHA-256 differs from receipt")
    if data["artifact"] != artifact_identity(bundle / ARTIFACT):
        raise ValueError("Wasm artifact SHA-256 or name differs from receipt")
    return data


def memory_value(text):
    if not MEMORY_DIGITS.fullmatch(text):
        raise argparse.ArgumentTypeError("Wasm memory must be in 1..4294967296 bytes")
    value = int(text)
    if not 0 < value <= 4 * 1024 ** 3:
        raise argparse.ArgumentTypeError("Wasm memory must be in 1..4294967296 bytes")
    return value


def nonempty_path(raw):
    if not raw or not raw.strip() or "\x00" in raw:
        raise argparse.ArgumentTypeError("path must not be empty")
    return Path(raw)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--roc", default=os.environ.get("ROC", "roc"))
    actions = parser.add_subparsers(dest="action", required=True)
    compile_app = actions.add_parser("build", allow_abbrev=False)
    compile_app.add_argument("entry", type=nonempty_path)
    compile_app.add_argument("bundle", type=nonempty_path, help="new directory for module and receipt")
    compile_app.add_argument("--wasm-memory", type=memory_value)
    verify = actions.add_parser("check", allow_abbrev=False)
    verify.add_argument("bundle", type=nonempty_path)
    verify.add_argument("--source", type=nonempty_path,
                        help="also verify the receipt's source entry against this .roc file")
    verify.add_argument("--json", action="store_true", help="emit the verified receipt as JSON")
    args = parser.parse_args(argv)
    if not args.roc.strip() or "\x00" in args.roc:
        parser.error("--roc must be a non-empty executable name or path")
    return args


def main(argv=None):
    args = parse_args(argv)
    try:
        roc = executable(args.roc)
        pin = (ROOT / "nix/roc-version").read_text(encoding="utf-8").strip()
        if args.action == "build":
            record = build(roc, pin, args.entry, args.bundle, args.wasm_memory)
            print(f"Built {args.bundle / ARTIFACT} with Roc {record['compiler']['version']}")
        else:
            record = check(roc, pin, args.bundle, source=args.source)
            if args.json:
                print(json.dumps(record, sort_keys=True))
            else:
                print("Roc version, entrypoint and Wasm artifact match the receipt.")
        return 0
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(error, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
