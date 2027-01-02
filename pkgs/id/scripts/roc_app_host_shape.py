"""Check that every packaged app's web and program hosts are the thin standard shape.

Operator script argument contract (#3352): every argument is declared and
validated strictly with ``allow_abbrev=False``; unaccounted arguments exit
with status 2. This reads source files only and changes nothing.

The book's "Roc app conventions" chapter says a web or program host only
names its platform and the app's package, and exports that package's
``program``, ``program_pure`` on the pure platform, or a web-only view override.
Comments and blank lines may differ. Anything else belongs in
the package, where its tests run, so a host that does more fails here.
"""

import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

PLATFORMS = {
    "web": ("roc-web-wasm/platform.roc",),
    "program": ("roc-world/platform.roc", "roc-world/platform-pure.roc"),
}
PACKAGES = {"game": "Game", "core": "App"}

SHAPE = re.compile(
    r"app \[program\] \{\n"
    r'    pf: platform "\.\./\.\./\.\./examples/(?P<platform>[a-z-]+/[a-z-]+\.roc)",\n'
    r'    (?P<alias>[a-z]+): "\.\./(?P=alias)/main\.roc",\n'
    r"\}\n"
    r"import (?P=alias)\.(?P<module>[A-Z][a-z]+)\n"
    r"Model : (?P=module)\.State\n"
    r"program = (?P=module)\.(?P<export>program|program_pure|web_program)\n\Z"
)


def code_lines(text):
    """The source without comments, trailing spaces and blank lines."""
    lines = []
    for line in text.splitlines():
        stripped = re.sub(r"\s*#.*$", "", line).rstrip()
        if stripped:
            lines.append(stripped)
    return "\n".join(lines) + "\n"


def problem(host, text, app=None):
    """Why a host's text is not the standard shape, or None when it is."""
    match = SHAPE.match(code_lines(text))
    if not match:
        return "is not the four-line host: platform, package, Model and program"
    if match["platform"] not in PLATFORMS[host]:
        return f"uses platform {match['platform']}"
    pure = match["platform"].endswith("platform-pure.roc")
    if pure != (match["export"] == "program_pure"):
        return "must export program_pure exactly when it uses platform-pure.roc"
    if PACKAGES.get(match["alias"]) != match["module"]:
        return f"imports {match['alias']}.{match['module']}, not game.Game or core.App"
    if match["export"] == "web_program":
        if host != "web" or app is None:
            return "web_program requires a web host and its package"
        module = app / match["alias"] / (match["module"] + ".roc")
        if not module.is_file():
            return "missing package module for web_program"
        # The only supported specialization replaces the view. Keep
        # state, replay, updates and the remaining callbacks identical.
        source = code_lines(module.read_text(encoding="utf-8"))
        declarations = re.findall(r"^    web_program[ \t]*=.*$", source, re.M)
        if declarations != ["    web_program = { ..program, view: web_view }"]:
            return "web_program must override only the view with web_view"
    return None


def violations(root):
    found = []
    for app in sorted((root / "apps").iterdir()):
        if not (app / "app.toml").is_file():
            continue
        for host in PLATFORMS:
            path = app / host / "main.roc"
            if path.is_file():
                why = problem(host, path.read_text(encoding="utf-8"), app)
                if why:
                    found.append((path.relative_to(root).as_posix(), why))
    return found


def main(argv):
    parser = argparse.ArgumentParser(
        description=__doc__.splitlines()[0], allow_abbrev=False
    )
    parser.add_argument(
        "--root", type=Path, default=ROOT, help="the pkgs/id directory to scan"
    )
    args = parser.parse_args(argv)
    found = violations(args.root)
    for rel, why in found:
        print(f"{rel} {why}; move the extra code into the app's package")
    if found:
        print(f"{len(found)} host(s) out of shape", file=sys.stderr)
        return 1
    print("every web and program host has the standard shape")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
