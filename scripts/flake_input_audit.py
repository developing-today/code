#!/usr/bin/env python3
"""Flake input hygiene audit (#8926 daily flake-sync slice).

Deterministic checks over the root flake.nix inputs block, the cleanup the
daily review kept doing by eye:
- every ``follows`` target's root segment names a declared input
  (``follows = ""`` is the deliberate disable and is allowed);
- no input follows itself;
- no two inputs share one url (a duplicate pin drifts independently).
Comments are stripped string-aware first, so commented-out inputs and
``# ?shallow=1"`` trailers never register. Nested ``inputs = { x.follows
= ...; }`` blocks are read the same as ``inputs.x.follows`` lines.
"""

import re
import sys
from pathlib import Path


def strip_comments(text: str) -> str:
    out, i, in_str = [], 0, False
    while i < len(text):
        ch = text[i]
        if in_str:
            out.append(ch)
            if ch == "\\" and i + 1 < len(text):
                out.append(text[i + 1])
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
        elif ch == '"':
            in_str = True
            out.append(ch)
            i += 1
        elif ch == "#":
            while i < len(text) and text[i] != "\n":
                i += 1
        else:
            out.append(ch)
            i += 1
    return "".join(out)


def inputs_block(text: str) -> str:
    match = re.search(r"(?m)^\s*inputs\s*=\s*\{", text)
    if not match:
        return ""
    depth, i = 0, match.end() - 1
    while i < len(text):
        if text[i] == "{":
            depth += 1
        elif text[i] == "}":
            depth -= 1
            if depth == 0:
                return text[match.end() : i]
        i += 1
    return text[match.end() :]


def declared_inputs(block: str) -> dict[str, str | None]:
    """Top-level (brace-depth 0) input names and their urls, if any."""
    inputs: dict[str, str | None] = {}
    depth, current = 0, None
    for line in block.splitlines():
        stripped = line.strip()
        if depth == 0:
            m = re.match(
                r"([A-Za-z0-9_-]+)(?:\.url\s*=\s*\"([^\"]*)\"|\.follows\s*=|\s*=\s*\{)",
                stripped,
            )
            if m:
                current = m.group(1)
                inputs[current] = m.group(2)
        if depth == 1 and current:
            url = re.match(r'url\s*=\s*"([^"]*)"', stripped)
            if url and inputs.get(current) is None:
                inputs[current] = url.group(1)
        depth += line.count("{") - line.count("}")
        if depth == 0 and stripped.endswith("};"):
            current = None
    return inputs


def follows_targets(block: str) -> list[tuple[str, str]]:
    """(owning input or '', follows target) for every follows assignment."""
    targets, depth, current = [], 0, ""
    for line in block.splitlines():
        stripped = line.strip()
        if depth == 0:
            m = re.match(r"([A-Za-z0-9_-]+)(?:\.url|\.follows|\s*=\s*\{)", stripped)
            if m:
                current = m.group(1)
        for m in re.finditer(
            r"(?:^|\s)(?:inputs\.)?[A-Za-z0-9_-]+\.follows\s*=\s*\"([^\"]*)\"", stripped
        ):
            targets.append((current, m.group(1)))
        depth += line.count("{") - line.count("}")
    return targets


def audit(text: str) -> list[str]:
    block = inputs_block(strip_comments(text))
    if not block:
        return ["flake.nix: no inputs block found"]
    inputs = declared_inputs(block)
    findings = []
    for owner, target in follows_targets(block):
        if target == "":
            continue  # deliberate disable
        root = target.split("/")[0]
        if root not in inputs:
            findings.append(f"{owner}: follows undeclared input {target!r}")
        elif owner and target == owner:
            findings.append(f"{owner}: follows itself")
    seen: dict[str, str] = {}
    for name, url in inputs.items():
        if url:
            if url in seen:
                findings.append(f"{name}: duplicate url with {seen[url]}: {url}")
            seen[url] = name
    return findings


def main(argv: list[str]) -> int:
    path = Path(argv[1]) if len(argv) > 1 else Path("flake.nix")
    findings = audit(path.read_text(encoding="utf-8"))
    for finding in findings:
        print(finding)
    print(f"flake-input-audit: {len(findings)} finding(s) in {path}")
    return 1 if findings else 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
