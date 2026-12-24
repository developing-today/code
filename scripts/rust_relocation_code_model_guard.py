#!/usr/bin/env python3
"""Rust relocation/code-model/crt-static artifact policy (#27268).

The three flags interact, and the failure modes are silent:

* ``-C relocation-model``: production Linux artifacts should be
  ``pie`` (executables) / ``pic`` (libraries) for ASLR hardening;
  ``static``/``dynamic-no-pic`` need a recorded reason.  ``pie``
  combined with ``+crt-static`` on glibc produces a static-PIE that
  still drags in NSS/dlopen caveats.
* ``-C code-model``: ``large`` costs instruction size and register
  pressure on every call; it is only justified with measured
  binary-size evidence (text segment approaching the small model's
  reach).  ``medium`` likewise wants a reason.
* ``+crt-static``: right for musl and self-contained Windows
  binaries; wrong for anything that dlopens plugins (the plugin
  gets a second libc/allocator) and hazardous on glibc (NSS modules
  are dlopened at runtime and version-locked).  ``-crt-static`` on
  musl silently depends on the musl loader being present.
"""

from __future__ import annotations

RELOCATION_MODELS = (
    "static",
    "pic",
    "pie",
    "dynamic-no-pic",
    "ropi",
    "rwpi",
    "ropi-rwpi",
    "default",
)
CODE_MODELS = ("tiny", "small", "kernel", "medium", "large")


class RelocationError(ValueError):
    pass


def audit_target(
    target,
    relocation=None,
    code_model=None,
    crt_static=None,
    artifact="bin",
    dlopen_plugins=False,
    reason=None,
    size_evidence_mb=None,
):
    """Audit one CI target-matrix row. Returns finding codes."""
    if artifact not in ("bin", "cdylib", "dylib", "staticlib"):
        raise RelocationError(f"artifact {artifact!r} unknown")
    findings = []
    env = target.rsplit("-", 1)[-1] if "-" in target else ""
    is_linux = "linux" in target
    if relocation is not None and relocation not in RELOCATION_MODELS:
        findings.append("relocation-model-unknown-value")
    if code_model is not None and code_model not in CODE_MODELS:
        findings.append("code-model-unknown-value")
    if is_linux and artifact == "bin" and relocation not in ("pie",):
        if not reason:
            findings.append("relocation-bin-not-pie")
    if (
        is_linux
        and artifact in ("cdylib", "dylib")
        and relocation not in ("pic", "pie")
    ):
        findings.append("relocation-lib-not-pic")
    if code_model == "large" and not size_evidence_mb:
        findings.append("code-model-large-without-size-evidence")
    if code_model == "medium" and not (reason or size_evidence_mb):
        findings.append("code-model-medium-without-reason")
    if crt_static and dlopen_plugins:
        findings.append("crt-static-with-dlopen-plugins")
    if crt_static and env == "gnu":
        findings.append("crt-static-glibc-nss-hazard")
    if crt_static and relocation == "pie" and env == "gnu":
        findings.append("crt-static-pie-glibc")
    if crt_static is False and env == "musl":
        findings.append("crt-dynamic-musl-loader-dependency")
    if artifact in ("cdylib", "dylib") and crt_static:
        findings.append("crt-static-shared-library")
    return list(dict.fromkeys(findings))


def audit_matrix(rows):
    """Audit a list of row dicts (kwargs for audit_target); each row
    must name its target exactly once."""
    findings = []
    seen = set()
    for row in rows:
        target = row.get("target")
        if not target:
            findings.append("matrix-row-missing-target")
            continue
        if target in seen:
            findings.append(f"matrix-duplicate-target-{target}")
        seen.add(target)
        for code in audit_target(**row):
            findings.append(f"{target}:{code}")
    return findings


def _self_check():
    assert (
        audit_target(
            "x86_64-unknown-linux-musl",
            relocation="pie",
            code_model="small",
            crt_static=True,
        )
        == []
    )
    bad = audit_target(
        "x86_64-unknown-linux-gnu",
        relocation="static",
        code_model="large",
        crt_static=True,
        dlopen_plugins=True,
    )
    assert "relocation-bin-not-pie" in bad
    assert "code-model-large-without-size-evidence" in bad
    assert "crt-static-with-dlopen-plugins" in bad
    assert "crt-static-glibc-nss-hazard" in bad
    print("rust_relocation_code_model_guard self-check ok")


if __name__ == "__main__":
    _self_check()
