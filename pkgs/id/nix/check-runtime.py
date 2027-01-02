"""Linux Nix runtime checks. No CLI arguments. See buildIdRuntime in flake.nix."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

# Large `id-worlds` integration batches can fill the GitHub runner disk
# during parallel linking. Retire binaries after small batches to bound peak use.
BATCH_SIZE = 8


def plan(metadata, enabled):
    """Use Cargo's default members, including directory and explicit test targets."""
    members = set(metadata["workspace_default_members"])
    tests = set()
    examples = set()
    for package in metadata["packages"]:
        if package["id"] not in members:
            continue
        members.remove(package["id"])
        for target in package["targets"]:
            kind = target["kind"]
            if kind not in (["test"], ["example"], ["bench"]) or not target["test"]:
                continue
            name = target["name"]
            if kind == ["bench"] or not re.fullmatch(r"[a-zA-Z0-9_-]+", name):
                raise ValueError(f"unsupported test target {name!r}")
            required = set(target.get("required-features", []))
            if required:
                features = enabled[package["name"]]
                if not required <= features:
                    print(f"Cargo feature gate: {name} requires {sorted(required - features)}")
                    continue
            # A single --test=name selects all members defining that name.
            (tests if kind == ["test"] else examples).add(name)
    if members or not tests:
        raise ValueError(f"incomplete Cargo test plan, missing members: {members}")
    return sorted(tests), sorted(examples)


def run_checks(target, features, defaults, flags):
    common = ["--locked", "--offline", "--target", target, "--features", features]
    if not defaults:
        common.append("--no-default-features")
    metadata = json.loads(subprocess.check_output([
        "cargo", "metadata", "--format-version=1", "--no-deps", "--locked", "--offline",
    ]))
    roots = subprocess.check_output([
        "cargo", "tree", *common, "--depth=0", "--prefix=none", "--format={p}|{f}",
    ], text=True)
    enabled = {}
    for line in roots.splitlines():
        if line.strip():
            package, names = line.rsplit("|", 1)
            enabled[package.split()[0]] = set(names.split(","))
    tests, examples = plan(metadata, enabled)
    print(f"Runtime checks: {len(tests)} distinct integration target names", flush=True)
    cargo = ["cargo", "test", *common, "--profile", "ci-check", "-j", os.environ["NIX_BUILD_CORES"]]

    def check(*selectors):
        subprocess.run([*cargo, *selectors, "--", *flags], check=True)

    # As in Cargo's default test selection, build examples for bit rot,
    # run test-enabled examples, and keep lib, bin and doc tests.
    subprocess.run(["cargo", "build", *common, "--profile", "ci-check", "--examples",
                    "-j", os.environ["NIX_BUILD_CORES"]], check=True)
    check("--lib", "--bins", *(f"--example={name}" for name in examples))
    deps = Path(os.environ["CARGO_TARGET_DIR"]) / target / "ci-check" / "deps"
    for start in range(0, len(tests), BATCH_SIZE):
        batch = tests[start:start + BATCH_SIZE]
        check(*(f"--test={name}" for name in batch))
        # Only successful integration executables in this private target
        # directory. Keep hashed dependencies, build scripts and release/.
        selected = set(batch)
        retired = set()
        for path in deps.iterdir():
            name, _, suffix = path.name.rpartition("-")
            if name not in selected or not re.fullmatch(r"[0-9a-f]{16}", suffix):
                continue
            if path.is_file() and os.access(path, os.X_OK):
                path.unlink()
                retired.add(name)
        if selected != retired:
            raise RuntimeError(f"missing integration executables: {sorted(selected - retired)}")
        print(f"Runtime checks: retired batch {start // BATCH_SIZE + 1}", flush=True)
    check("--doc")


if __name__ == "__main__":
    if len(sys.argv) != 1:
        sys.exit("usage: check-runtime.py")
    with tempfile.TemporaryDirectory(prefix="id-runtime-", dir=os.environ["NIX_BUILD_TOP"]) as tmp:
        os.environ["CARGO_TARGET_DIR"] = tmp
        run_checks(os.environ["idCargoTarget"], os.environ["idCheckFeatures"],
                   os.environ["idCheckDefaults"] == "yes", json.loads(os.environ["idCheckFlags"]))
