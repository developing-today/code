#!/usr/bin/env python3
"""Attach the offline console and its notices to a verified copy of recovery v1.

Usage: package-cartridge-recovery.py STAGED-HTML NEW-ARCHIVE.zip
Inputs are trusted local release outputs. The checked-in capture is read only.
#3352: two positional paths, no flags. Parse both before loading the verifier.
"""
from hashlib import sha256
import json
from pathlib import Path
import runpy
import shutil
import sys
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).parents[1]
CAPTURE = ROOT / "preservation/fixtures/offline-recovery-v1"
NOTICES = ROOT.parent / "id-explorer/platforms/notices"


def checked(path, verify):
    report = verify(path)
    if not report["ok"]:
        raise ValueError(report["errors"])


def package(page, destination):
    verify = runpy.run_path(str(ROOT / "scripts/preservation-fixture.py"))["verify_fixture"]
    checked(CAPTURE, verify)
    data = page.read_bytes()
    if not 0 < len(data) <= 25 * 1024 * 1024 or not data.startswith(b"<!doctype html>"):
        raise ValueError("missing or invalid recovery HTML")
    with TemporaryDirectory() as tmp:
        root = Path(tmp) / "offline-recovery-v1"
        shutil.copytree(CAPTURE, root)
        manifest_path = root / "manifest.json"
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
        index = (ROOT / "cartridges/assets.txt").read_text(encoding="utf-8").splitlines()
        notices = [p for p in index if p.startswith("platforms/notices/")]
        if (len(notices) != 23 or len(set(notices)) != 23 or
                set(notices) != {"platforms/notices/" + path.name for path in NOTICES.glob("*.json")} |
                {"platforms/notices/THIRD_PARTY_NOTICES.md"}):
            raise ValueError("incomplete or unexpected license inventory")
        files = []

        def attach(name, contents):
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("xb") as output:
                output.write(contents)
            files.append({"path": name, "sha256": sha256(contents).hexdigest(), "size_bytes": len(contents)})

        attach("cartridges/ID-Cartridges.html", data)
        for name in sorted(notices):
            attach("cartridges/notices/" + Path(name).name, (NOTICES / Path(name).name).read_bytes())
        manifest["components"].append({
            "id": "offline-cartridges",
            "availability": "bundled",
            "kind": "self-contained-browser-console",
            "required": False,
            "files": files,
            "rights": {
                "license": "Per component, see cartridges/notices/THIRD_PARTY_NOTICES.md",
                "evidence": [
                    "The bundled notices identify each adapter and its clean-room provenance.",
                    "Only explicitly listed first-party fixtures and reviewed CC0 CHIP-8 programs are included.",
                ],
            },
        })
        manifest["launch_instructions"].append(
            "The original source_commit and captured_at describe the Calculator capture. "
            "The release adds an independent, digest-pinned companion. With networking disabled, "
            "open cartridges/ID-Cartridges.html in a WebAssembly browser supporting DecompressionStream. "
            "Pick a system, pause, save, step and restore. The save slot belongs to this tab."
        )
        manifest_path.write_text(json.dumps(manifest, sort_keys=True, indent=2) + "\n", encoding="utf-8")
        checked(root, verify)
        # Do not carry machine-local paths, timestamps or filesystem owners.
        with ZipFile(destination, "x") as archive:
            for path in sorted(root.rglob("*")):
                if path.is_file():
                    info = ZipInfo(path.relative_to(tmp).as_posix())
                    info.external_attr = (0o100755 if path.stat().st_mode & 0o111 else 0o100644) << 16
                    archive.writestr(info, path.read_bytes(), compress_type=ZIP_DEFLATED)


def main(argv):
    for index, value in enumerate(argv):
        if index >= 2 or not value or value.startswith("-"):
            print(f"Invalid argument {value!r}\n{__doc__}", file=sys.stderr)
            return 2
    if len(argv) < 2:
        name = ("STAGED-HTML", "NEW-ARCHIVE.zip")[len(argv)]
        print(f"Missing argument {name}\n{__doc__}", file=sys.stderr)
        return 2
    page, destination = map(Path, argv)
    if destination.suffix != ".zip":
        print(f"Expected a .zip destination, got {argv[1]!r}\n{__doc__}", file=sys.stderr)
        return 2
    try:
        package(page, destination)
    except (OSError, ValueError) as error:
        print(f"Cannot package offline recovery: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
