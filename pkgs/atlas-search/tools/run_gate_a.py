#!/usr/bin/env python3
"""Laptop-only Gate A positive/negative regression ceremony (#5350/#5351).

CLI contract: --laptop is required; --ort-lib PATH and --model-dir PATH
are the only value options. argparse rejects everything else before I/O.
The Nix gate-a shell supplies the version-pinned runtime. Model downloads
are SHA256-verified against committed Python fixture provenance. No DB,
service credentials, production operations, or fixture regeneration.
"""

import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import urllib.request

ROOT = Path(__file__).resolve().parents[1]


def require_runtime(library, version):
    if library is None:
        raise RuntimeError("ATLAS_ORT_LIB/--ort-lib missing; use the Nix gate-a shell")
    library = Path(library).resolve(strict=True)
    match = re.fullmatch(r"libonnxruntime\.so\.(\d+\.\d+\.\d+)", library.name)
    if match is None or match[1] != version:
        raise RuntimeError(
            f"Gate A requires version-matched ONNX Runtime {version}: {library}"
        )
    return library


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def provision_file(url, destination, expected):
    if destination.is_file() and sha256(destination) == expected:
        return
    destination.parent.mkdir(parents=True, exist_ok=True)
    # Unique staging names allow concurrent checks, never partially visible files.
    with tempfile.NamedTemporaryFile(dir=destination.parent, delete=False) as staging:
        temporary = Path(staging.name)
        try:
            with urllib.request.urlopen(url, timeout=120) as response:
                for chunk in iter(lambda: response.read(1024 * 1024), b""):
                    staging.write(chunk)
            staging.flush()
            if sha256(temporary) != expected:
                raise RuntimeError(f"SHA256 mismatch provisioning {destination}")
            os.replace(temporary, destination)
        finally:
            temporary.unlink(missing_ok=True)


def mutate_fixture(fixture):
    mutant = copy.deepcopy(fixture)
    mutant["probes"][0]["single_bits"][0] ^= 1
    return mutant


def check_pair(root, scratch, environment):
    fixture_path = root / "fixtures/embed-probes.json"
    fixture = json.loads(fixture_path.read_text())
    mutant_path = scratch / "embed-probes-mutant.json"
    command = [
        "cargo",
        "test",
        "--locked",
        "--manifest-path",
        str(root / "Cargo.toml"),
        "-p",
        "atlas-embed",
        "--test",
        "gate_a",
        "gate_a_bit_identity",
        "--",
        "--ignored",
        "--exact",
        "--nocapture",
    ]
    try:
        mutant_path.write_text(json.dumps(mutate_fixture(fixture)))
        for label, path in (
            ("committed oracle", fixture_path),
            ("one-bit mutant", mutant_path),
        ):
            result = subprocess.run(
                command,
                env={**environment, "ATLAS_GATE_A_FIXTURES": str(path)},
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                cwd=root,
            )
            print(f"=== Gate A: {label} ===\n{result.stdout}", flush=True)
            if path == fixture_path:
                if (
                    result.returncode != 0
                    or "1 passed; 0 failed; 0 ignored" not in result.stdout
                ):
                    raise RuntimeError(
                        "Gate A positive control did not execute and pass"
                    )
            elif (
                result.returncode == 0
                or "Gate A FAILED — per-probe deltas" not in result.stdout
            ):
                raise RuntimeError(
                    "Gate A mutant was not rejected by the vector-bit oracle"
                )
    finally:
        mutant_path.unlink(missing_ok=True)
    print(
        "Gate A regression PASS: committed oracle passed; one-bit mutant rejected",
        flush=True,
    )


def run_gate(args):
    fixture = json.loads((ROOT / "fixtures/embed-probes.json").read_text())
    provenance = fixture["provenance"]
    runtime = require_runtime(args.ort_lib, provenance["onnxruntime_version"])
    model = (
        args.model_dir
        or (Path.home() / ".local/state/atlas-search/model" / provenance["model_rev"])
    ).resolve()
    base = f"https://huggingface.co/{provenance['model']}/resolve/{provenance['model_rev']}"
    for name, key in (
        ("onnx/model.onnx", "model_onnx_sha256"),
        ("tokenizer.json", "tokenizer_json_sha256"),
    ):
        provision_file(f"{base}/{name}", model / name, provenance[key])
    print(
        f"Oracle: {ROOT / 'fixtures/embed-probes.json'}\nRuntime: {runtime}\nModel: {model}",
        flush=True,
    )
    environment = {
        **os.environ,
        "ATLAS_ORT_LIB": str(runtime),
        "ATLAS_MODEL_DIR": str(model),
    }
    with tempfile.TemporaryDirectory(prefix="atlas-gate-a-") as scratch:
        check_pair(ROOT, Path(scratch), environment)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument(
        "--laptop",
        action="store_true",
        required=True,
        help="acknowledge laptop-only inference; invoke through fleet --build",
    )
    parser.add_argument("--ort-lib", type=Path, default=os.environ.get("ATLAS_ORT_LIB"))
    parser.add_argument("--model-dir", type=Path)
    args = parser.parse_args(argv)
    try:
        run_gate(args)
    except (OSError, RuntimeError, ValueError) as error:
        parser.exit(1, f"Gate A regression FAILED: {error}\n")


if __name__ == "__main__":
    main()
