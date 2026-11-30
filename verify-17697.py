#!/usr/bin/env python3
"""Re-census for #17697: the layout chapter's crates/fleet row must match
crates/fleet/Cargo.toml, src/lib.rs, src/main.rs and the src/ tree."""
import re
import sys
from pathlib import Path

root = Path("pkgs/fleet")
row = next(
    line for line in (root / "book/development/layout.md").read_text().splitlines()
    if line.startswith("| `crates/fleet`")
)
errors = []

if "It has no `lib.rs`" in row:
    errors.append("row still claims the bin crate has no lib.rs")

cargo = (root / "crates/fleet/Cargo.toml").read_text()
if "[lib]" not in cargo or 'path = "src/lib.rs"' not in cargo:
    errors.append("Cargo.toml no longer declares the [lib] target (premise changed)")

lib = root / "crates/fleet/src/lib.rs"
if not lib.is_file():
    errors.append("src/lib.rs missing (premise changed)")
lib_mods = re.findall(r"pub mod (\w+);", lib.read_text())
if lib_mods != ["id_key", "id_postcard", "id_proxy", "id_serve"]:
    errors.append(f"lib.rs modules differ from census: {lib_mods}")
for m in lib_mods:
    if f"`{m}`" not in row:
        errors.append(f"row does not name lib module {m}")
if "`src/lib.rs`" not in row:
    errors.append("row does not name src/lib.rs")

main = (root / "crates/fleet/src/main.rs").read_text()
gh_mods = [m for m in re.findall(r"(?m)^mod (gh\w*);", main)]
for m in gh_mods:
    if f"src/{m}.rs" not in row:
        errors.append(f"row omits gh module src/{m}.rs")
gh_subs = sorted(p.name for p in (root / "crates/fleet/src/gh").glob("*.rs"))
for s in gh_subs:
    if s not in row:
        errors.append(f"row omits src/gh/ submodule {s}")
for extra in ["src/secrets.rs", "src/session_state.rs", "src/invocation_ledger.rs",
              "src/derived_version.rs", "build.rs"]:
    if extra not in row:
        errors.append(f"row lost its mention of {extra}")

if errors:
    print("VERIFY_FAIL")
    for e in errors:
        print(" -", e)
    sys.exit(1)
print("VERIFY_OK lib_mods=", lib_mods, "gh_mods=", gh_mods, "gh_subs=", gh_subs)
