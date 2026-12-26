#!/usr/bin/env python3
"""Release-profile hardening flag audit (#27315).

Two rustc hardening flags are target-specific, and putting them in a
shared release profile either breaks other targets' builds or --
worse -- silently does nothing while the profile claims protection:

* ``-C relro-level=full`` emits ``-z relro -z now`` for ELF targets.
  It is meaningless for PE (Windows), Mach-O (Apple), and wasm
  objects, and on ELF it needs a linker that accepts those options
  (GNU ld, LLD, mold, gold do; an unknown/custom linker must be
  declared, not assumed).
* ``-C control-flow-guard=on`` emits ``/GUARD:CF`` for the MSVC
  linker.  It only takes effect on ``*-windows-msvc`` targets linked
  with link.exe or lld-link; on GNU/ELF/Mach-O targets it protects
  nothing.

A hardened release profile therefore states the flag that matches
each target's object format, and this audit checks a
(target, codegen flags, linker) triple for: flags applied where they
cannot take effect, the matching flag missing where it should apply,
contradictory raw link args (``-z norelro``, ``-z lazy``,
``/GUARD:NO``) undoing the codegen flag, and unknown flag values.
It never invokes rustc or a linker.
"""

from __future__ import annotations

import sys

_ELF_OS = {
    "linux",
    "android",
    "freebsd",
    "netbsd",
    "openbsd",
    "dragonfly",
    "solaris",
    "illumos",
    "hurd",
    "fuchsia",
    "redox",
    "vxworks",
    "emscripten",
    "wasi",
}
_MACHO_OS = {"darwin", "macos", "ios", "tvos", "watchos", "visionos"}
_RELRO_LINKERS = {"ld.bfd", "ld", "bfd", "lld", "ld.lld", "mold", "gold"}
_CFG_LINKERS = {"link.exe", "link", "lld-link", "lld-link.exe"}


def target_format(target):
    """Classify a target triple: 'elf', 'pe-msvc', 'pe-gnu', 'macho',
    'wasm', or 'unknown'."""
    parts = str(target).lower().split("-")
    if not parts or not parts[0]:
        return "unknown"
    if parts[0].startswith("wasm"):
        return "wasm"
    if "windows" in parts:
        return "pe-msvc" if "msvc" in parts else "pe-gnu"
    if any(p in _MACHO_OS for p in parts) or "apple" in parts:
        return "macho"
    if any(p in _ELF_OS for p in parts):
        # wasi/emscripten produce wasm modules, not ELF executables.
        if "wasi" in parts or "emscripten" in parts:
            return "wasm"
        return "elf"
    return "unknown"


def parse_codegen_flags(flags):
    """Parse -C flags (list, or dict of name->value) into a dict.

    Accepts ``-C name=value``, ``-Cname=value``, bare ``-C name``
    (value True), and repeated ``link-arg``/``link-args`` collected
    into a list under ``link_args``.
    """
    parsed = {"link_args": []}
    if isinstance(flags, dict):
        items = []
        for name, value in flags.items():
            items.append((name, value))
    else:
        items = []
        tokens = [str(f) for f in flags]
        i = 0
        while i < len(tokens):
            token = tokens[i]
            if token == "-C":
                if i + 1 >= len(tokens):
                    raise ValueError("-C requires a value")
                body = tokens[i + 1]
                i += 2
            elif token.startswith("-C"):
                body = token[2:]
                i += 1
            else:
                body = token
                i += 1
            if "=" in body:
                name, value = body.split("=", 1)
            else:
                name, value = body, True
            items.append((name, value))
    for name, value in items:
        if name in ("link-arg", "link-args"):
            if isinstance(value, (list, tuple)):
                parsed["link_args"].extend(str(v) for v in value)
            else:
                parsed["link_args"].append(str(value))
        else:
            parsed[name] = value
    return parsed


def _truthy(value):
    if value is True:
        return True
    return str(value).strip().lower() in {"on", "true", "yes", "1"}


def validate_profile(
    target,
    flags,
    linker=None,
    linker_supports_relro=None,
    hardened=True,
):
    """Return findings for one target's release codegen flags.

    ``linker_supports_relro`` lets a custom linker be declared
    explicitly (True/False); when omitted, known ELF linkers are
    accepted and anything else must be declared.
    """
    fmt = target_format(target)
    try:
        parsed = parse_codegen_flags(flags)
    except ValueError as exc:
        return [str(exc)]
    findings = []
    if fmt == "unknown":
        findings.append(
            "target {!r} has an unrecognized object format; declare "
            "its format before claiming hardening flags apply".format(target)
        )
        return findings

    relro = parsed.get("relro-level")
    if relro is not None:
        relro = str(relro).strip().lower()
        if relro not in {"full", "partial", "off"}:
            findings.append("-C relro-level={!r} is not full/partial/off".format(relro))
            relro = None
    cfg = parsed.get("control-flow-guard")
    cfg_on = cfg is not None and _truthy(cfg)
    link_args = [a.lower() for a in parsed["link_args"]]
    linker_name = str(linker).strip().lower() if linker else None

    if relro == "full" and fmt != "elf":
        findings.append(
            "-C relro-level=full on {} target {} cannot take effect: "
            "RELRO is an ELF program-header feature".format(fmt, target)
        )
    if relro == "full" and fmt == "elf":
        if linker_supports_relro is False:
            findings.append(
                "linker {!r} is declared not to support -z relro/"
                "-z now, so -C relro-level=full cannot be honored "
                "for {}".format(linker, target)
            )
        elif linker_supports_relro is None and (
            linker_name is not None and linker_name not in _RELRO_LINKERS
        ):
            findings.append(
                "linker {!r} is not a known RELRO-capable ELF linker "
                "(ld.bfd/LLD/mold/gold); declare linker support "
                "explicitly for {}".format(linker, target)
            )
        for bad in ("norelro", "lazy"):
            if any(bad in arg for arg in link_args):
                findings.append(
                    "link arg containing {!r} undoes -C relro-level=full for {}".format(
                        bad, target
                    )
                )
    if cfg_on and fmt != "pe-msvc":
        findings.append(
            "-C control-flow-guard=on on {} target {} cannot take "
            "effect: Control Flow Guard needs the MSVC linker "
            "(/GUARD:CF)".format(fmt, target)
        )
    if cfg_on and fmt == "pe-msvc":
        if linker_name is not None and linker_name not in _CFG_LINKERS:
            findings.append(
                "linker {!r} cannot emit /GUARD:CF for {}; use "
                "link.exe or lld-link".format(linker, target)
            )
        if any("/guard:no" in arg for arg in link_args):
            findings.append(
                "link arg /GUARD:NO undoes -C control-flow-guard=on for {}".format(
                    target
                )
            )
    if hardened:
        if fmt == "elf" and relro != "full":
            findings.append(
                "hardened release profile for ELF target {} must set "
                "-C relro-level=full (found {!r})".format(target, relro)
            )
        if fmt == "pe-msvc" and not cfg_on:
            findings.append(
                "hardened release profile for MSVC target {} must "
                "set -C control-flow-guard=on".format(target)
            )
    return findings


def audit_profiles(profiles):
    """Audit a list of {target, flags, linker?, ...} dicts."""
    findings = []
    for profile in profiles:
        target = profile.get("target", "<unknown>")
        for finding in validate_profile(
            target,
            profile.get("flags") or [],
            linker=profile.get("linker"),
            linker_supports_relro=profile.get("linker_supports_relro"),
            hardened=profile.get("hardened", True),
        ):
            findings.append("{}: {}".format(target, finding))
    return findings


def _self_check():
    assert (
        validate_profile(
            "x86_64-unknown-linux-gnu",
            ["-C", "relro-level=full"],
            linker="ld.lld",
        )
        == []
    )
    assert (
        validate_profile(
            "x86_64-pc-windows-msvc",
            ["-C", "control-flow-guard=on"],
            linker="link.exe",
        )
        == []
    )
    assert validate_profile("x86_64-pc-windows-msvc", ["-C", "relro-level=full"])
    assert validate_profile("aarch64-apple-darwin", ["-C", "control-flow-guard=on"])
    assert target_format("wasm32-wasip1") == "wasm"
    print("rustc_hardening_profile_audit self-check ok")
    return 0


if __name__ == "__main__":
    sys.exit(_self_check())
