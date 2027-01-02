"""Install the digest-checked Roc compiler used by MCPX CI on both runner OSes.

No arguments. Reject extras before touching the cache or network (#3352).
"""

import hashlib
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path


# https://github.com/roc-lang/nightlies/releases/tag/nightly-2026-12-31-c54e76d
# The ID Nix derivation pins only Linux. Keep this portable toolchain pinned
# independently, including the macOS binaries used by the race tests.
TAG = "nightly-2026-12-31-c54e76d"
SHA256 = {
    "linux_arm64": "eae2efb1302b1456459a5aeefe477f18bbed64151defc161a6a3617634b2870b",
    "linux_x86_64": "3a3d85c0d5e79478e432bfa687ba08628c35f3f42832c19996f414e61366f5b7",
    "macos_apple_silicon": "8f6e7dc9da56bf6f721591bf87f4e089dee2fd061a20047a220fcbab87587630",
    "macos_x86_64": "5c613df17eb34425aaea2bc198c48ba6b00e8216acb96b9c30e0d3de68e81d58",
}


def install():
    target = {
        ("Linux", "x86_64"): "linux_x86_64",
        ("Linux", "aarch64"): "linux_arm64",
        ("Darwin", "arm64"): "macos_apple_silicon",
        ("Darwin", "x86_64"): "macos_x86_64",
    }[platform.system(), platform.machine()]
    name = f"roc_nightly-{target}-{TAG.removeprefix('nightly-')}.tar.gz"
    temp = Path(os.environ["RUNNER_TEMP"])
    path_file = Path(os.environ["GITHUB_PATH"])
    cache = temp / "mcpx-roc-cache"
    cache.mkdir(exist_ok=True)
    archive = cache / name
    if not archive.exists():
        subprocess.run(
            [
                "curl",
                "-fsSL",
                "--retry",
                "3",
                "-o",
                str(archive),
                f"https://github.com/roc-lang/nightlies/releases/download/{TAG}/{name}",
            ],
            check=True,
        )
    # Verify cache hits as strictly as fresh downloads. Extract only the
    # compiler, never files or links at paths chosen by the archive.
    digest = hashlib.sha256()
    with archive.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    if digest.hexdigest() != SHA256[target]:
        raise SystemExit(f"{name} has the wrong SHA-256 digest")
    directory = Path(tempfile.mkdtemp(prefix="mcpx-roc-", dir=temp))
    roc = directory / "roc"
    with tarfile.open(archive, "r:gz") as tar:
        [member] = [m for m in tar if m.isfile() and Path(m.name).name == "roc"]
        with tar.extractfile(member) as source, roc.open("xb") as out:
            shutil.copyfileobj(source, out)
    roc.chmod(0o755)
    subprocess.run([str(roc), "--version"], check=True)
    with path_file.open("a") as paths:
        print(directory, file=paths)
    print(f"Verified {name} ({digest.hexdigest()})")


if __name__ == "__main__":
    if len(sys.argv) != 1:
        print(f"unexpected arguments: {sys.argv[1:]!r}", file=sys.stderr)
        print("usage: python3 pkgs/mcpx/scripts/ci-roc.py", file=sys.stderr)
        sys.exit(2)
    install()
