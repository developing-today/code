#!/usr/bin/env python3
"""Discover, scaffold and export portable Roc app code.

Parse the entire command line with argparse before reading inputs or writing.
The destination must be new and its parent must exist. Never overwrite a tree.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import sys

PACKAGES = ("foundation", "interaction", "runtime", "scene", "sync", "app-kit")
HOSTS = {"web": "roc-web-wasm", "stdio": "roc-stdio", "program": "roc-world"}
SLUG = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")


def parse_args():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest="command", required=True)
    listing = commands.add_parser("list", help="search modules and signatures", allow_abbrev=False)
    listing.add_argument("query", nargs="?", default="")
    listing.add_argument("--json", action="store_true")
    scaffold = commands.add_parser("new", help="create a working app core and adapters", allow_abbrev=False)
    scaffold.add_argument("destination", type=Path, help="new directory with a lower-kebab-case name")
    scaffold.add_argument("--target", choices=(*HOSTS, "all", "core"), default="all")
    bundle = commands.add_parser("bundle", help="copy packages with their local dependencies", allow_abbrev=False)
    bundle.add_argument("destination", type=Path)
    bundle.add_argument("--package", choices=PACKAGES, action="append", help="repeat to select several, defaults to all")
    args = parser.parse_args()
    if args.command == "new" and not SLUG.fullmatch(args.destination.name):
        parser.error("use a lower-kebab-case app directory, e.g. my-notes")
    return args


def catalog(root):
    """Index the kit's conventions: a module doc line and single-line signatures."""
    for name in PACKAGES:
        folder = root / "packages" / f"id-{name}"
        manifest = (folder / "package.roc").read_text(encoding="utf-8")
        exports = re.search(r"package\s*\[([^\]]+)\]", manifest)
        if not exports:
            raise ValueError(f"missing package exports in {folder}")
        alias = "kit" if name == "app-kit" else name
        for module in map(str.strip, exports[1].split(",")):
            source = (folder / f"{module}.roc").read_text(encoding="utf-8")
            summary = re.search(rf"^## (.+)\n{module} :=", source, re.M)
            members = re.findall(r"^    ([a-z][a-z0-9_]* : .+)$", source, re.M)
            if not summary or not members:
                raise ValueError(f"missing module summary or signatures for {module}")
            yield dict(package=f"id-{name}", module=module, summary=summary[1],
                       path=f"packages/id-{name}/package.roc", alias=alias,
                       signatures=members)


def show(root, args):
    matches = [r for r in catalog(root) if args.query.casefold() in
               " ".join([r["package"], r["module"], r["summary"], *r["signatures"]]).casefold()]
    if args.json:
        print(json.dumps(matches, indent=2))
    else:
        for row in matches:
            print(f"{row['package']}  import {row['alias']}.{row['module']}  {row['summary']}")
            for member in row["signatures"]:
                print(f"    {member}")
    return 0 if matches else 1


def relative(path, base):
    rel = Path(os.path.relpath(path, base)).as_posix()
    if not re.fullmatch(r"[a-zA-Z0-9_./-]+", rel):
        raise ValueError(f"path cannot be represented in this Roc manifest: {rel}")
    return rel if rel.startswith("../") else "./" + rel


def scaffold(root, dest, target):
    source = root / "examples/roc-kit-starter/core"
    title = dest.name.replace("-", " ").title()
    app = (source / "App.roc").read_text(encoding="utf-8")
    app = app.replace('"draft-pad"', f'"{dest.name}"').replace('"Draft Pad"', f'"{title}"')
    deps = (source / "main.roc").read_text(encoding="utf-8")
    files = {
        "core/App.roc": app,
        "core/main.roc": deps.replace("../../../packages", relative(root / "packages", dest / "core")),
    }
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
    if args.command == "list":
        return show(root, args)
    # Resolve the parent only. A dangling destination symlink must be refused.
    dest = args.destination.parent.resolve(strict=True) / args.destination.name
    if args.command == "new":
        files = scaffold(root, dest, args.target)
    else:
        files = bundle(root, args.package)
    create(dest, files)
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError) as exc:
        sys.exit(f"roc-kit: {exc}")
