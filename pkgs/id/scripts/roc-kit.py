#!/usr/bin/env python3
"""Find Roc APIs, start an app, build it or export portable libraries.

Parse the entire command line with argparse before reading inputs or writing.
Scaffold and bundle require new directories. Build only replaces files with --replace.
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import sys
import subprocess

from roc_kit_catalog import PACKAGES, show, show_packages

HOSTS = {"web": "roc-web-wasm", "stdio": "roc-stdio", "program": "roc-world"}
SLUG = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest="command", required=True)
    listing = commands.add_parser("list", help="search modules and signatures", allow_abbrev=False)
    listing.add_argument("query", nargs="*", help="module, signature or qualified member")
    listing.add_argument("--all", action="store_true", help="include source-only packages outside the portable kit")
    listing.add_argument("--json", action="store_true")
    listing.add_argument("--matched-signatures", action="store_true",
                         help="with --json, include only signatures matched by the query")
    inventory = commands.add_parser("packages", help="list known Roc packages and consumer fixtures", allow_abbrev=False)
    inventory.add_argument("--json", action="store_true")
    scaffold = commands.add_parser("new", help="create a working app core and adapters", allow_abbrev=False)
    scaffold.add_argument("destination", type=Path, help="new directory with a lower-kebab-case name")
    scaffold.add_argument("--target", choices=(*HOSTS, "all", "core"), default="all")
    scaffold.add_argument("--template", choices=("editor", "live"), default="editor",
                          help="one-line editor or a live two-pilot river game")
    bundle = commands.add_parser("bundle", help="copy packages with their local dependencies", allow_abbrev=False)
    bundle.add_argument("destination", type=Path)
    bundle.add_argument("--package", choices=PACKAGES, type=lambda name: name.removeprefix("id-"), action="append", help="e.g. runtime or id-runtime. Repeat to select several, defaults to all")
    builder = commands.add_parser("build", help="test a core and build an app", allow_abbrev=False)
    builder.add_argument("project", type=Path, help="app directory created by new, or an existing kit app")
    builder.add_argument("--target", choices=(*HOSTS, "room", "all"), default="web",
                         help="web (offline HTML, default), stdio (Linux), program (world Wasm), "
                              "all (these three), or room (multiplayer Worker ZIP)")
    builder.add_argument("--output", type=Path,
                         help="output file or, for all, existing directory (default: PROJECT/dist/)")
    builder.add_argument("--replace", action="store_true", help="replace an existing output after a successful build")
    args = parser.parse_args()
    if args.command == "new" and not SLUG.fullmatch(args.destination.name):
        parser.error("use a lower-kebab-case app directory, e.g. my-notes")
    return args


def relative(path, base):
    rel = Path(os.path.relpath(path, base)).as_posix()
    if not re.fullmatch(r"[a-zA-Z0-9_./-]+", rel):
        raise ValueError(f"path cannot be represented in this Roc manifest: {rel}")
    return rel if rel.startswith("../") else "./" + rel


def scaffold(root, dest, target, template):
    live = template == "live"
    source = root / ("examples/roc-kit-live/core" if live else "examples/roc-kit-starter/core")
    title = dest.name.replace("-", " ").title()
    app = (source / "App.roc").read_text(encoding="utf-8")
    slug, original = ("driftline", "Driftline") if live else ("draft-pad", "Draft Pad")
    app = app.replace(f'"{slug}"', f'"{dest.name}"').replace(f'"{original}"', f'"{title}"')
    deps = (source / "main.roc").read_text(encoding="utf-8")
    if live:
        deps = deps.replace("../../../examples/roc-world", relative(root / "examples/roc-world", dest / "core"))
    files = {
        "core/App.roc": app,
        "core/main.roc": deps.replace("../../../packages", relative(root / "packages", dest / "core")),
    }
    if live and target in ("all", "web"):
        for name in ("index.html", "live.css", "live.mjs", "river.mjs"):
            data = (source.parent / "web" / name).read_text(encoding="utf-8")
            files["web/" + name] = data.replace("Driftline", title) if name == "index.html" else data
    for name, platform in HOSTS.items():
        if target not in ("all", name):
            continue
        path = relative(root / "examples" / platform / "platform.roc", dest / name)
        program = "stdio_program" if name == "stdio" else "program"
        files[f"{name}/main.roc"] = f'''app [program] {{
    pf: platform "{path}",
    core: "../core/main.roc",
}}

import core.App

Model : App.State

program = App.{program}
'''
    return files


def bundle(root, packages):
    names = set(packages or PACKAGES)
    files = {"roc-version": (root / "nix/roc-version").read_text(encoding="utf-8")}
    if "app-kit" in names:
        names.add("foundation")
        # Only these three pure modules are needed from the world package.
        files["examples/roc-world/package.roc"] = "package [Line, RocJson, Ui] {}\n"
        for module in ("Line", "RocJson", "Ui"):
            path = f"examples/roc-world/{module}.roc"
            files[path] = (root / path).read_text(encoding="utf-8")
    for name in sorted(names):
        folder = root / "packages" / f"id-{name}"
        for path in [*folder.glob("*.roc"), *folder.glob("tests/*.roc"), folder / "README.md"]:
            files[path.relative_to(root)] = path.read_text(encoding="utf-8")
    return files


def create(dest, files):
    # mkdir is exclusive even if another process or a symlink wins a race.
    dest.mkdir()
    try:
        for name, content in files.items():
            path = dest / name
            path.parent.mkdir(exist_ok=True, parents=True)
            with path.open("x", encoding="utf-8") as out:
                out.write(content)
    except Exception:
        shutil.rmtree(dest)
        raise
    print(f"Created {len(files)} files in {dest}")


def main():
    args = parse_args()
    root = Path(__file__).resolve().parents[1]
    if args.command == "build":
        from roc_kit_build import build
        build(root, args, HOSTS)
        return 0
    if args.command == "list":
        args.query = " ".join(args.query)
        return show(root, args)
    if args.command == "packages":
        return show_packages(root, args)
    # Resolve the parent only. A dangling destination symlink must be refused.
    dest = args.destination.parent.resolve(strict=True) / args.destination.name
    if args.command == "new":
        files = scaffold(root, dest, args.target, args.template)
    else:
        files = bundle(root, args.package)
    create(dest, files)
    if args.command == "new":
        import shlex
        host = "web" if args.target == "all" else args.target
        if host == "core":
            print("Test with " + shlex.join(["roc", "test", str(args.destination / "core/main.roc")]))
        else:
            print("Build with " + shlex.join(["python3", sys.argv[0], "build", str(args.destination), "--target", host]))
            if args.template == "live" and host == "web":
                print("Add multiplayer with " + shlex.join(["python3", sys.argv[0], "build", str(args.destination), "--target", "room"]))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except subprocess.CalledProcessError as exc:
        sys.exit(f"roc-kit: {exc.cmd[0]} {exc.cmd[1]} failed (exit {exc.returncode})")
    except (OSError, ValueError) as exc:
        sys.exit(f"roc-kit: {exc}")
