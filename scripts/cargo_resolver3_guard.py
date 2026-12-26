#!/usr/bin/env python3
"""Cargo workspace resolver="3" guard (#24269).

Pure audit over a declared workspace inventory: every virtual
workspace explicitly sets ``resolver = "3"`` (or carries a
documented, owned, expiring exception), declares ``rust-version``,
and CI exercises both the declared MSRV and
``CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=allow`` on latest
stable.  Returns finding strings.
"""


def audit(workspaces):
    findings = []
    for w in workspaces:
        path = w.get("path", "<unnamed>")
        if not w.get("virtual"):
            continue
        resolver = w.get("resolver")
        exc = w.get("exception") or {}
        if resolver != "3":
            if not exc:
                findings.append(
                    f"{path}: virtual workspace resolver "
                    f"{resolver!r} != '3' and no documented exception"
                )
            else:
                for field in ("reason", "owner", "expires"):
                    if not exc.get(field):
                        findings.append(f"{path}: resolver exception missing {field}")
        if not w.get("rust_version"):
            findings.append(f"{path}: no declared rust-version (MSRV)")
        ci = w.get("ci_modes") or []
        if "declared-msrv" not in ci:
            findings.append(f"{path}: CI does not test the declared rust-version")
        if "allow-incompatible" not in ci:
            findings.append(
                f"{path}: CI does not test "
                "CARGO_RESOLVER_INCOMPATIBLE_RUST_VERSIONS=allow"
            )
        if w.get("resolver") == "3" and exc:
            findings.append(f"{path}: stale resolver exception beside resolver='3'")
    return findings


def _self_check():
    good = [
        {
            "path": "pkgs/id",
            "virtual": True,
            "resolver": "3",
            "rust_version": "1.85",
            "ci_modes": ["declared-msrv", "allow-incompatible"],
        }
    ]
    assert audit(good) == [], audit(good)
    assert audit([{"path": "x", "virtual": True, "resolver": "2"}])
    print("cargo_resolver3_guard self-check ok")


if __name__ == "__main__":
    _self_check()
