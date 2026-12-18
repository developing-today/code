#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Source-only adapter to Drewry's darwin-nix switch controller.

CLI: exactly the controller's complete CLI (including --help/--dry-run), passed
as argv, not shell text. The source controller owns strict validation before any
subprocess/write/lock/deploy effect. This adapter only reads/imports that source;
it never invokes Nix, sudo, Git or service commands on its own.
"""

import os
from pathlib import Path
import runpy
import sys


def main(argv=None):
    source = (
        Path(os.environ.get("DREWRY_NIX_SOURCE", str(Path.home() / ".config/nix")))
        .expanduser()
        .resolve()
    )
    controller = source / "scripts/darwin_switch.py"
    if not controller.is_file():
        print(
            f"mac-switch: missing {controller}; use the Python-switch darwin-nix checkout, or set DREWRY_NIX_SOURCE",
            file=sys.stderr,
        )
        return 1
    # Do not import darwin-nix as a flake: darwin-nix already consumes this
    # repository through OpenChamber -> OpenCode -> mcpx-src. A local Python
    # source dependency creates no recursive Nix input graph or lock update.
    module = runpy.run_path(str(controller), run_name="darwin_switch_source")
    return module["main"](
        ["--repo", str(source), *(sys.argv[1:] if argv is None else argv)]
    )


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError) as error:
        print(f"mac-switch: {error}", file=sys.stderr)
        sys.exit(1)
