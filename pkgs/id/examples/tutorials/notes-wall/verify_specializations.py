#!/usr/bin/env python3
# Offline sidecar validator for `specializations.toml`; invokes no Wasm32
# guest ABI exports (`../../roc-world/ABI.md`, `../../roc-web-wasm/ABI.md`)
# or native stdio callbacks (`../../roc-stdio/platform.roc`).
"""Validate the notes-wall sidecar specializations.toml and render its pre-flight card.

The declaration format is the *designed* Track D section 2.3 format (IDEA-0447);
no shipped host parses it yet. This script is the only enforcement today:

* every required key is present with the right type, enums are closed;
* `platform` is one of the platforms app.toml declares as supported;
* every `requires_capabilities` name exists in the shipped capability
  catalogue (`crates/id-caps/src/cap_class.rs`), so the declaration cannot
  name a capability the host does not know;
* app.toml itself carries no `[specializations]` table (the shipped
  `AppManifest` parser has `deny_unknown_fields` and would reject it).

It then prints, per supported platform, the pre-flight card a client on that
platform would see. The card is SIMULATED from the declaration; the designed
`/.well-known/id/world/{id}/preflight` endpoint is not shipped.

Usage: python3 verify_specializations.py [--quiet]
Exit status 0 on success, 1 with a message on the first violation.
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ID_ROOT = HERE.parent.parent.parent
CAP_CLASS = ID_ROOT / "crates" / "id-caps" / "src" / "cap_class.rs"

KINDS = {
    "raw-html", "raw-css", "raw-http-headers", "http-cookies", "http-sse-stream",
    "kitty-graphics", "kitty-keyboard", "terminal-keybindings", "gemini-client-cert",
    "local-fs-access", "native-engine-hook",
}
DIVERGENCE = ["cosmetic-only", "ergonomic-enhanced", "feature-extended", "rules-divergent"]
ENTRY_KEYS = {
    "id": str, "platform": str, "kind": str, "divergence": str, "summary": str,
    "affects_other_platforms": bool, "other_platform_behavior": str,
    "requires_capabilities": list,
}
OPTIONAL_ENTRY_KEYS = {"params": dict}


def fail(msg: str) -> None:
    print(f"specializations FAIL: {msg}", file=sys.stderr)
    sys.exit(1)


def catalogue_names() -> set[str]:
    text = CAP_CLASS.read_text(encoding="utf-8")
    names = set(re.findall(r'\("([a-z][a-z0-9_.]*)",\s*CLASS_[A-Z_]+\)', text))
    if len(names) < 10:
        fail(f"could not extract the capability catalogue from {CAP_CLASS}")
    return names


def main(argv: list[str]) -> int:
    quiet = "--quiet" in argv
    app = tomllib.loads((HERE / "app.toml").read_text(encoding="utf-8"))
    if "specializations" in app:
        fail("app.toml must not carry [specializations]; the shipped parser rejects unknown tables")
    supported = app["platforms"]["supported"]
    spec = tomllib.loads((HERE / "specializations.toml").read_text(encoding="utf-8"))
    head = spec.get("specializations")
    if not isinstance(head, dict):
        fail("missing [specializations] table")
    if head.get("schema_version") != 1:
        fail("schema_version must be 1")
    if head.get("portable_core") != "semantic/1":
        fail("portable_core must be semantic/1")
    if head.get("default_equivalence") not in {"identical-rules", "platform-divergent"}:
        fail("default_equivalence must be identical-rules or platform-divergent")
    entries = head.get("entries")
    if not isinstance(entries, list) or not entries:
        fail("at least one [[specializations.entries]] is required")

    caps = catalogue_names()
    seen: set[str] = set()
    for entry in entries:
        unknown = set(entry) - set(ENTRY_KEYS) - set(OPTIONAL_ENTRY_KEYS)
        if unknown:
            fail(f"entry has unknown keys {sorted(unknown)}")
        for key, typ in ENTRY_KEYS.items():
            if not isinstance(entry.get(key), typ):
                fail(f"entry {entry.get('id')!r}: key {key!r} missing or not {typ.__name__}")
        if entry["id"] in seen:
            fail(f"duplicate entry id {entry['id']!r}")
        seen.add(entry["id"])
        if entry["platform"] not in supported:
            fail(f"entry {entry['id']!r}: platform {entry['platform']!r} not in app.toml supported")
        if entry["kind"] not in KINDS:
            fail(f"entry {entry['id']!r}: kind {entry['kind']!r} not in the closed enum")
        if entry["divergence"] not in DIVERGENCE:
            fail(f"entry {entry['id']!r}: divergence {entry['divergence']!r} not in the closed enum")
        for cap in entry["requires_capabilities"]:
            if cap not in caps:
                fail(f"entry {entry['id']!r}: capability {cap!r} is not in cap_class.rs")
        if head["default_equivalence"] == "identical-rules" and (
            entry["divergence"] == "rules-divergent" or entry["affects_other_platforms"]
        ):
            fail(f"entry {entry['id']!r} contradicts default_equivalence = identical-rules")

    if not quiet:
        print("Pre-flight cards (SIMULATED from specializations.toml; not served by any host yet)")
        for platform in supported:
            mine = [e for e in entries if e["platform"] == platform]
            others = [e for e in entries if e["platform"] != platform]
            worst = max((DIVERGENCE.index(e["divergence"]) for e in entries), default=0)
            print(f"\n[{platform}] world notes-wall — {DIVERGENCE[worst]}")
            for e in mine:
                print(f"  active here: {e['id']} ({e['kind']}): {e['summary']}")
                print(f"    needs: {', '.join(e['requires_capabilities']) or 'nothing'}")
            for e in others:
                print(f"  only on {e['platform']}: {e['id']}. Here: {e['other_platform_behavior']}")
    print(f"specializations OK: {len(entries)} entr{'y' if len(entries) == 1 else 'ies'}, "
          f"{len(supported)} platforms, {len(caps)} catalogue capabilities checked")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
