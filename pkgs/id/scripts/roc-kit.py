#!/usr/bin/env python3
"""Find Roc APIs, start an app, inspect host compatibility, build, or bundle libraries.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False`` before reading inputs, checking
tools, or writing files; unaccounted or malformed arguments exit with status 2.
Scaffold and bundle require new directories. Build only replaces files with --replace.
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

SCRIPT_DIR = str(Path(__file__).resolve().parent)
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from roc_kit_catalog import MATRIX_HOSTS, PACKAGES, show, show_matrix, show_packages

HOSTS = {"web": "roc-web-wasm", "stdio": "roc-stdio", "program": "roc-world"}
SLUG = re.compile(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*")


def nonempty_path(raw):
    if not raw or not raw.strip() or "\x00" in raw:
        raise argparse.ArgumentTypeError("path must not be empty")
    return Path(raw)


def consumer_manifest_name(raw):
    if not re.fullmatch(r"(?:packages|scripts/roc-fixtures)/(?:[A-Za-z0-9_-]+/)+package\.roc", raw):
        raise argparse.ArgumentTypeError("use an ID-relative consumer package.roc path")
    return raw


def new_destination(raw):
    path = nonempty_path(raw)
    if raw != raw.strip():
        raise argparse.ArgumentTypeError("destination must not have leading or trailing whitespace")
    if os.sep == "/" and "\\" in raw:
        raise argparse.ArgumentTypeError(
            "use a lower-kebab-case app directory of at most 55 characters, e.g. my-notes"
        )
    parts_src = raw if os.sep == "/" else raw.replace("\\", "/")
    raw_parts = [part for part in parts_src.split("/") if part]
    if not raw_parts or raw_parts[-1] in (".", ".."):
        raise argparse.ArgumentTypeError(
            "use a lower-kebab-case app directory of at most 55 characters, e.g. my-notes"
        )
    name = raw_parts[-1]
    if not SLUG.fullmatch(name) or len(name) > 55:
        raise argparse.ArgumentTypeError(
            "use a lower-kebab-case app directory of at most 55 characters, e.g. my-notes"
        )
    return path


def bundle_destination(raw):
    path = nonempty_path(raw)
    if raw != raw.strip():
        raise argparse.ArgumentTypeError("destination must not have leading or trailing whitespace")
    parts_src = raw if os.sep == "/" else raw.replace("\\", "/")
    raw_parts = [part for part in parts_src.split("/") if part]
    if not raw_parts or raw_parts[-1] in (".", ".."):
        raise argparse.ArgumentTypeError("bundle destination must not end in '.' or '..'")
    return path


def nonempty_slug(raw):
    if not SLUG.fullmatch(raw) or len(raw) > 55:
        raise argparse.ArgumentTypeError(
            "expected a lower-kebab-case app ID of at most 55 characters"
        )
    return raw


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    commands = parser.add_subparsers(dest="command", required=True)

    listing = commands.add_parser("list", help="search modules and signatures", allow_abbrev=False)
    listing.add_argument("query", nargs="*", help="module, signature or qualified member")
    listing.add_argument("--all", action="store_true", help="include source-only packages outside the portable kit")
    listing.add_argument("--package", type=nonempty_slug,
                         help="limit lookup to an exact package name such as id-runtime")
    listing.add_argument("--json", action="store_true")
    listing.add_argument("--matched-signatures", action="store_true",
                         help="with --json, include only signatures matched by the query")

    inventory = commands.add_parser("packages", help="list known Roc packages and consumer fixtures", allow_abbrev=False)
    inventory.add_argument("--package", type=nonempty_slug,
                           help="show manifest and consumer fixtures for one exact package")
    consumers = inventory.add_mutually_exclusive_group()
    consumers.add_argument("--without-consumers", action="store_true",
                           help="only show packages with no discovered consumer manifest (not a test verdict)")
    consumers.add_argument("--consumer-manifest", type=consumer_manifest_name,
                           help="only show packages referenced by this ID-relative consumer manifest")
    consumers.add_argument("--require-consumers", action="store_true",
                           help="exit 1 if a selected package has no discovered consumer manifest; does not compile fixtures")
    inventory.add_argument("--json", action="store_true")
    inventory.add_argument("--conformance", action="store_true",
                           help="emit the generated conformance record (markdown) "
                                "instead of the package list; not with --json")

    snapshot = inventory.add_mutually_exclusive_group()
    snapshot.add_argument("--catalog-json", action="store_true",
                          help="emit the canonical checked-in extraction catalogue")
    snapshot.add_argument("--check-catalog", action="store_true",
                          help="fail if packages/packages_inventory.json differs from the source inventory")

    matrix = commands.add_parser("matrix", help="derive and verify 5-host compatibility matrix", allow_abbrev=False)
    matrix.add_argument("--app", action="append", default=[], type=nonempty_slug,
                        help="filter by exact lower-kebab-case app ID (repeatable)")
    matrix.add_argument("--host", action="append", default=[], choices=MATRIX_HOSTS,
                        help="filter by host surface (repeatable)")
    matrix.add_argument("--project", type=nonempty_path,
                        help="inspect a single scaffolded or local project directory")
    matrix.add_argument("--receipts", type=nonempty_path,
                        help="optional path to app-receipts.toml")
    matrix.add_argument("--verify", action="store_true",
                        help="fail non-zero if any manifest or compatibility invariant fails")
    matrix.add_argument("--json", action="store_true")

    scaffold_cmd = commands.add_parser("new", help="create a working app core and adapters", allow_abbrev=False)
    scaffold_cmd.add_argument("destination", type=new_destination, help="new directory with a lower-kebab-case name")
    scaffold_cmd.add_argument("--target", choices=(*HOSTS, "all", "core"), default="all")
    scaffold_cmd.add_argument("--template", choices=("editor", "live", "game", "tool", "board", "table"), default="editor",
                              help="one-line editor, a live two-pilot river game, a seeded game on the save and record kits, "
                                   "a calculator on the workspace kit, a seeded board puzzle played by click or typed moves, "
                                   "or a seated card game with hidden hands")
    scaffold_cmd.add_argument("--dry-run", action="store_true",
                              help="validate arguments and print planned files without writing")

    bundle_cmd = commands.add_parser("bundle", help="copy packages with their local dependencies", allow_abbrev=False)
    bundle_cmd.add_argument("destination", type=bundle_destination)
    bundle_cmd.add_argument("--package", choices=PACKAGES, type=lambda name: name.removeprefix("id-"),
                            action="append", help="e.g. runtime or id-runtime. Repeat to select several, defaults to all")
    bundle_cmd.add_argument("--dry-run", action="store_true",
                            help="validate arguments and print planned files without writing")

    builder = commands.add_parser("build", help="test a core and build an app", allow_abbrev=False)
    builder.add_argument("project", type=nonempty_path, help="app directory created by new, or an existing kit app")
    builder.add_argument("--target", choices=(*HOSTS, "room", "all"), default="web",
                         help="web (offline HTML, default), stdio (Linux), program (world Wasm), "
                              "all (these three), or room (multiplayer Worker ZIP)")
    builder.add_argument("--output", type=nonempty_path,
                         help="output file or, for all, existing directory (default: PROJECT/dist/)")
    builder.add_argument("--replace", action="store_true", help="replace an existing output after a successful build")
    builder.add_argument("--dry-run", action="store_true",
                         help="validate project and output paths without compiling or writing")

    checker = commands.add_parser("check-build", help="verify a kit artifact and its local provenance receipt without running it", allow_abbrev=False)
    checker.add_argument("project", type=nonempty_path)
    checker.add_argument("artifact", type=nonempty_path)
    checker.add_argument("--target", choices=(*HOSTS, "room"), help="require a particular build target")

    args = parser.parse_args(argv)
    if args.command == "list":
        if any(not q.strip() or "\x00" in q for q in args.query):
            parser.error("search query terms must not be empty")
        if args.matched_signatures and not args.json:
            parser.error("--matched-signatures requires --json")
    return args


def relative(path, base):
    rel = Path(os.path.relpath(path, base)).as_posix()
    if not re.fullmatch(r"[a-zA-Z0-9_./-]+", rel):
        raise ValueError(f"path cannot be represented in this Roc manifest: {rel}")
    return rel if rel.startswith("../") else "./" + rel


def _toml_string(value):
    escaped = value.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n")
    return f'"{escaped}"'


def render_app_toml(slug, title, target, live, game=False, tool=False, board=False, table=False):
    if target == "all":
        supported = ["roc-world", "roc-web-wasm", "roc-stdio"]
        prog_kind, prog_source = "roc-world", "program/"
    elif target == "program":
        supported = ["roc-world"]
        prog_kind, prog_source = "roc-world", "program/"
    elif target == "web":
        supported = ["roc-web-wasm"]
        prog_kind, prog_source = "roc-web-wasm", "web/"
    elif target == "stdio":
        supported = ["roc-stdio"]
        prog_kind, prog_source = "roc-stdio", "stdio/"
    else:  # core
        supported = []
        prog_kind, prog_source = "roc-core", "core/"

    description = (
        f"{title}: real-time deterministic simulation across web, world, and terminal."
        if live else f"{title}: seeded game with replayable saves across web, world, and terminal."
        if game else f"{title}: calculator with presets, history, comparison and export across web, world, and terminal."
        if tool else f"{title}: seeded board puzzle played by click, touch or typed moves across web, world, and terminal."
        if board else f"{title}: seated card game with hidden hands, a committed shuffle and replayable saves across web, world, and terminal."
        if table else f"{title}: portable line-and-panel app across web, world, and terminal."
    )
    lines = [
        "[app]",
        f"id = {_toml_string(slug)}",
        f"name = {_toml_string(title)}",
        'version = "0.1.0"',
        f"description = {_toml_string(description)}",
        "",
        "[program]",
        f"kind = {_toml_string(prog_kind)}",
        f"source = {_toml_string(prog_source)}",
    ]

    if target in ("stdio", "core"):
        cmds = (
            '["frame", "pause", "resume", "next_tick", "restart", "settings"]'
            if live else '["+", "-", "x", "level", "reset", "help"]'
            if game else '["brew", "preset", "presets", "history", "pin", "compare", "undo", "redo", "export", "example", "reset", "help"]'
            if tool else '["press", "par", "new", "reset"]'
            if board else '["play", "cpu", "as", "new", "reset", "help"]'
            if table else '["set", "undo", "redo", "example", "reset", "help"]'
        )
        lines.extend([
            "",
            "[interfaces.cli]",
            f"commands = {cmds}",
        ])

    if target in ("all", "web"):
        lines.extend([
            "",
            "[interfaces.web]",
            'mode = "adapter"',
            f"route = {_toml_string('/' + slug)}",
        ])
        if live:
            lines.append('assets = ["web/index.html", "web/live.css", "web/live.mjs", "web/river.mjs"]')

    surface_toml = _toml_string("screen" if live else "semantic")
    purity_toml = _toml_string("impure" if live else "pure")
    lines.extend([
        "",
        "[platforms]",
        "supported = [" + ", ".join(_toml_string(item) for item in supported) + "]",
        f"default_surface = {surface_toml}",
        "line_mode = true",
    ])
    if target in ("all", "web"):
        lines.append(f"wasm_bundle = {_toml_string(f'web/{slug}-web.wasm')}")
    lines.append(f"purity = {purity_toml}")
    perms = '["time.tick", "players"]' if live else "[]"
    lines.append(f"permissions = {perms}")

    if live:
        lines.extend([
            "",
            "[platforms.transport]",
            'latency_class = "realtime"',
            "target_tick_hz = 25",
            "max_comfortable_rtt_ms = 150",
            "min_carrier_tier = 1",
            "supports_asymmetric = false",
            'preferred_carriers = ["quic", "ws"]',
            'degraded_carriers = ["poll"]',
            'degraded_warning = "Polling adds latency to 25 Hz updates; use WebSocket or QUIC."',
        ])

    return "\n".join(lines) + "\n"


def scaffold(root, dest, target, template):
    live = template == "live"
    game = template == "game"
    tool = template == "tool"
    board = template == "board"
    table = template == "table"
    # The calculator template is the packaged Coffee Brew Ratio app, so its
    # workspace commands stay the ones that app's own tests prove.
    source = root / (
        "examples/roc-kit-live/core" if live
        else "examples/roc-kit-game/core" if game
        else "apps/coffee-brew-ratio/core" if tool
        else "apps/lights-out/game" if board
        else "examples/roc-kit-table/core" if table
        else "examples/roc-kit-starter/core"
    )
    title = dest.name.replace("-", " ").title()
    # The board template is the packaged Lights Out game, renamed from its
    # game/Game module to core/App so it builds like every other starter.
    app = (source / ("Game.roc" if board else "App.roc")).read_text(encoding="utf-8")
    slug, original = (
        ("driftline", "Driftline") if live
        else ("number-hunt", "Number Hunt") if game
        else ("coffee-brew-ratio", "Coffee Brew Ratio") if tool
        else ("lights-out", "Lights Out") if board
        else ("high-trick", "High Trick") if table
        else ("draft-pad", "Draft Pad")
    )
    if tool or board:
        # Its graph keys and expects spell the app ID inside longer strings.
        app = app.replace(slug, dest.name)
    if board:
        app = app.replace("Game := {}.{", "App := {}.{", 1)
    if board or table:
        app = app.replace(original, title)
    app = app.replace(f'"{slug}"', f'"{dest.name}"').replace(f'"{original}"', f'"{title}"')
    deps = (source / "main.roc").read_text(encoding="utf-8")
    if board:
        deps = deps.replace("package [Game]", "package [App]", 1).replace(slug, dest.name)
    if live or tool or board or table:
        deps = deps.replace("../../../examples/roc-world", relative(root / "examples/roc-world", dest / "core"))
    files = {
        "app.toml": render_app_toml(dest.name, title, target, live, game, tool, board, table),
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


def main(argv=None):
    args = parse_args(argv)
    root = Path(__file__).resolve().parents[1]
    if args.command == "build":
        from roc_kit_build import build
        build(root, args, HOSTS)
        return 0
    if args.command == "check-build":
        from roc_kit_build import check_build
        check_build(root, args)
        return 0
    if args.command == "list":
        args.query = " ".join(args.query)
        return show(root, args)
    if args.command == "packages":
        return show_packages(root, args)
    if args.command == "matrix":
        return show_matrix(root, args)
    # Resolve the parent only. A dangling destination symlink must be refused.
    dest = args.destination.parent.resolve(strict=True) / args.destination.name
    if args.command == "new":
        files = scaffold(root, dest, args.target, args.template)
    else:
        files = bundle(root, args.package)
    if args.dry_run:
        if os.path.lexists(dest):
            raise ValueError(f"destination already exists: {dest}")
        for name in sorted(str(k) for k in files):
            print(f"[dry-run] {dest / name}")
        print(f"[dry-run] {len(files)} files planned in {dest}")
        return 0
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
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        sys.exit(f"roc-kit: {exc}")
