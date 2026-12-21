#!/usr/bin/env python3
"""Automated functional census for all Roc apps, library packages, and pkgs/roc experiments.

Argument contract (#3352):
  Every argument is declared and parsed strictly before any subprocess or file write.
  Unknown flags, stray positionals, or valueless options exit with code 2.

Usage:
  roc_app_census.py --write [--app <id>] [--workers <n>] [--json] [--skip-wasm]
  roc_app_census.py --check [--app <id>] [--workers <n>] [--json] [--skip-wasm]
"""

from __future__ import annotations

import argparse
import concurrent.futures
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path
from typing import Any

REPO_ROOT = Path(__file__).resolve().parents[3]
APPS_DIR = REPO_ROOT / "pkgs" / "id" / "apps"
PACKAGES_DIR = REPO_ROOT / "pkgs" / "id" / "packages"
ROC_APPS_DIR = REPO_ROOT / "pkgs" / "roc" / "applications"
OUT_DIR = REPO_ROOT / "doc" / "roc-arcade-program"
OUT_JSON = OUT_DIR / "CENSUS.json"
OUT_MD = OUT_DIR / "CENSUS.md"

EXPECT_RE = re.compile(r"^\s*expect\b", re.MULTILINE)
APP_RESULT_RE = re.compile(r"\bapp_result\b")
SEED_RE = re.compile(r"\bseed\b")
TESTS_PASSED_RE = re.compile(r"(\d+)\s+passed", re.IGNORECASE)
TESTS_FAILED_RE = re.compile(r"(\d+)\s+failed", re.IGNORECASE)


def find_roc() -> str | None:
    found = shutil.which("roc")
    if found:
        return found
    candidate = Path("/home/antigravity/.local/bin/roc")
    if candidate.is_file() and os.access(candidate, os.X_OK):
        return str(candidate)
    return None


def run_cmd(cmd: list[str], cwd: Path, timeout: int = 90) -> dict[str, Any]:
    env = os.environ.copy()
    local_bin = "/home/antigravity/.local/bin"
    if local_bin not in env.get("PATH", ""):
        env["PATH"] = f"{local_bin}:{env.get('PATH', '')}"
    try:
        proc = subprocess.run(
            cmd,
            cwd=str(cwd),
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
        )
        out = (proc.stdout + "\n" + proc.stderr).strip()
        tail = "\n".join(out.splitlines()[-12:]) if out else ""
        return {
            "ok": proc.returncode == 0,
            "code": proc.returncode,
            "output_tail": tail[:1000],
        }
    except subprocess.TimeoutExpired:
        return {"ok": False, "code": -1, "output_tail": f"TIMEOUT after {timeout}s"}
    except Exception as exc:
        return {"ok": False, "code": -2, "output_tail": str(exc)[:400]}


def score_app(entry: dict[str, Any]) -> int:
    score = 0
    loc = entry["loc"]
    if loc >= 1000:
        score += 30
    elif loc >= 500:
        score += 22
    elif loc >= 250:
        score += 14
    else:
        score += 5
    if entry["targets"]["program"]["present"] and entry["targets"]["program"]["ok"]:
        score += 15
    if entry["targets"]["web"]["present"] and entry["targets"]["web"]["ok"]:
        score += 15
    if entry["targets"]["stdio"]["present"] and entry["targets"]["stdio"]["ok"]:
        score += 10
    if entry["tests"]["ok"]:
        score += 15
    if entry["has_seed"]:
        score += 5
    if entry["surface"] == "screen":
        score += 5
    if any("graph" in p for p in entry["permissions"]):
        score += 5
    return min(100, score)


def check_roc_target(roc: str, path: Path, cwd: Path) -> dict[str, Any]:
    if not path.is_file():
        return {"present": False, "ok": True, "code": None, "output_tail": ""}
    res = run_cmd([roc, "check", str(path)], cwd=cwd, timeout=90)
    return {"present": True, **res}


def audit_app(roc: str, app_dir: Path) -> dict[str, Any]:
    toml_path = app_dir / "app.toml"
    manifest = tomllib.loads(toml_path.read_text(encoding="utf-8"))
    app_meta = manifest.get("app", {})
    prog_meta = manifest.get("program", {})
    plat_meta = manifest.get("platforms", {})
    ifaces = manifest.get("interfaces", {})

    roc_files = sorted(app_dir.rglob("*.roc"))
    loc = 0
    has_expect = False
    has_app_result = False
    has_seed = False
    src_dir_name = "game" if (app_dir / "game").is_dir() else ("core" if (app_dir / "core").is_dir() else "other")
    test_candidates: list[Path] = []
    for f in roc_files:
        text = f.read_text(encoding="utf-8", errors="replace")
        loc += len(text.splitlines())
        if EXPECT_RE.search(text):
            has_expect = True
            if f.parent.name in ("game", "core") or "test" in f.name.lower():
                test_candidates.append(f)
        if APP_RESULT_RE.search(text):
            has_app_result = True
        if SEED_RE.search(text):
            has_seed = True

    kind = prog_meta.get("kind", "")
    is_roc = kind in ("roc-world", "roc-web-wasm")

    targets = {
        "program": {"present": (app_dir / "program" / "main.roc").is_file(), "ok": True, "code": None, "output_tail": ""},
        "web": {"present": (app_dir / "web" / "main.roc").is_file(), "ok": True, "code": None, "output_tail": ""},
        "web_build_sh": {"present": (app_dir / "web" / "build.sh").is_file(), "ok": True, "code": None, "output_tail": ""},
        "stdio": {"present": (app_dir / "stdio" / "main.roc").is_file(), "ok": True, "code": None, "output_tail": ""},
    }
    tests_res: dict[str, Any] = {"present": has_expect, "ok": True, "code": None, "passed": 0, "failed": 0, "output_tail": ""}

    if is_roc:
        for tname in ("program", "web", "stdio"):
            tpath = app_dir / tname / "main.roc"
            targets[tname] = check_roc_target(roc, tpath, app_dir)
        # Prefer testing package entrypoint (game/main.roc or core/main.roc) so
        # package aliases like `lib.RocJson` resolve under the new Roc compiler.
        preferred: list[Path] = []
        for cand in [
            app_dir / "game" / "main.roc",
            app_dir / "core" / "main.roc",
            app_dir / "game" / "Game.roc",
            app_dir / "core" / "App.roc",
        ]:
            if cand.is_file():
                preferred.append(cand)
                break
        if not preferred and test_candidates:
            preferred = [test_candidates[0]]
        if preferred and has_expect:
            t_res = run_cmd([roc, "test", str(preferred[0])], cwd=app_dir, timeout=120)
            pm = TESTS_PASSED_RE.search(t_res["output_tail"])
            fm = TESTS_FAILED_RE.search(t_res["output_tail"])
            tail = t_res["output_tail"]
            has_comp_err = "compiler error" in tail.lower() or "compilation failed" in tail.lower()
            failed_n = int(fm.group(1)) if fm else 0
            if (not t_res["ok"] or has_comp_err or failed_n > 0) and "(cached)" in tail:
                t_res = run_cmd([roc, "test", "--no-cache", str(preferred[0])], cwd=app_dir, timeout=120)
                pm = TESTS_PASSED_RE.search(t_res["output_tail"])
                fm = TESTS_FAILED_RE.search(t_res["output_tail"])
                tail = t_res["output_tail"]
                has_comp_err = "compiler error" in tail.lower() or "compilation failed" in tail.lower()
                failed_n = int(fm.group(1)) if fm else 0
            passed_n = int(pm.group(1)) if pm else 0
            all_passed_m = re.search(r"All \((\d+)\) tests passed", tail, re.IGNORECASE)
            if all_passed_m:
                passed_n = int(all_passed_m.group(1))
            test_ok = t_res["ok"] and not has_comp_err and failed_n == 0
            tests_res = {
                "present": True,
                "file": str(preferred[0].resolve().relative_to(REPO_ROOT.resolve())),
                "ok": test_ok,
                "code": t_res["code"],
                "passed": passed_n,
                "failed": failed_n,
                "output_tail": tail,
            }
        elif has_expect:
            tests_res = {"present": True, "ok": True, "code": 0, "passed": 0, "failed": 0, "output_tail": "expects only outside main/Game/App"}

    failures: list[str] = []
    for tname in ("program", "web", "stdio"):
        if targets[tname]["present"] and not targets[tname]["ok"]:
            failures.append(f"check:{tname}")
    if tests_res["present"] and not tests_res["ok"]:
        failures.append("test")

    entry = {
        "id": app_dir.name,
        "name": app_meta.get("name", app_dir.name),
        "version": app_meta.get("version", ""),
        "kind": kind,
        "dir_type": src_dir_name,
        "loc": loc,
        "surface": plat_meta.get("default_surface", ""),
        "purity": plat_meta.get("purity", ""),
        "permissions": plat_meta.get("permissions", []),
        "supported": plat_meta.get("supported", []),
        "has_web_iface": "web" in ifaces,
        "has_cli_iface": "cli" in ifaces,
        "has_readme": (app_dir / "README.md").is_file(),
        "has_app_result": has_app_result,
        "has_seed": has_seed,
        "targets": targets,
        "tests": tests_res,
        "failures": failures,
        "ok": len(failures) == 0,
    }
    entry["quality_score"] = score_app(entry)
    return entry


def audit_package(roc: str, pkg_dir: Path) -> dict[str, Any]:
    pkg_roc = pkg_dir / "package.roc"
    test_pkg = pkg_dir / "tests" / "package.roc"
    roc_files = sorted(pkg_dir.rglob("*.roc"))
    loc = sum(len(f.read_text(encoding="utf-8", errors="replace").splitlines()) for f in roc_files)
    if test_pkg.is_file():
        res = run_cmd([roc, "test", str(test_pkg)], cwd=pkg_dir, timeout=120)
        mode = "tests/package.roc"
    elif pkg_roc.is_file():
        res = run_cmd([roc, "check", str(pkg_roc)], cwd=pkg_dir, timeout=90)
        mode = "check:package.roc"
    else:
        return {"id": pkg_dir.name, "loc": loc, "mode": "none", "ok": True, "code": None, "output_tail": "no package.roc"}
    return {"id": pkg_dir.name, "loc": loc, "mode": mode, **res}


def audit_legacy_roc_apps() -> list[dict[str, Any]]:
    rows = []
    if not ROC_APPS_DIR.is_dir():
        return rows
    for main_roc in sorted(ROC_APPS_DIR.rglob("main.roc")):
        rel = str(main_roc.relative_to(REPO_ROOT))
        rows.append({"path": rel, "kind": "legacy-roc-experiment", "loc": len(main_roc.read_text(errors="replace").splitlines())})
    return rows


def render_markdown(report: dict[str, Any]) -> str:
    s = report["summary"]
    lines = [
        "# ROC Inventory Automated Census",
        "",
        f"- **Roc compiler:** `{report['roc_version']}`",
        f"- **Apps scanned:** {s['apps_total']} ({s['apps_ok']} passing, {s['apps_failed']} failing)",
        f"- **Packages scanned:** {s['packages_total']} ({s['packages_ok']} passing, {s['packages_failed']} failing)",
        f"- **Legacy `pkgs/roc/applications/` entrypoints:** {s['legacy_roc_apps']}",
        f"- **Missing `web/main.roc`:** {', '.join(s['missing_web']) or 'none'}",
        f"- **Missing `program/main.roc`:** {', '.join(s['missing_program']) or 'none'}",
        f"- **Missing `stdio/main.roc` ({len(s['missing_stdio'])}):** {', '.join(s['missing_stdio']) or 'none'}",
        f"- **Thin apps `<250 LOC` ({len(s['thin_apps'])}):** {', '.join(s['thin_apps']) or 'none'}",
        "",
    ]
    failed_apps = [a for a in report["apps"] if not a["ok"]]
    if failed_apps:
        lines.extend(["## Failing Apps", "", "| App | Failures | Detail |", "| --- | --- | --- |"])
        for a in failed_apps:
            detail = " | ".join(
                f"{f}: {a['tests']['output_tail'] if f == 'test' else a['targets'][f.split(':')[1]]['output_tail']}"
                for f in a["failures"]
            ).replace("\n", " ").replace("|", "/")[:220]
            lines.append(f"| `{a['id']}` | `{', '.join(a['failures'])}` | {detail} |")
        lines.append("")

    failed_pkgs = [p for p in report["packages"] if not p["ok"]]
    if failed_pkgs:
        lines.extend(["## Failing Packages", "", "| Package | Mode | Detail |", "| --- | --- | --- |"])
        for p in failed_pkgs:
            detail = p["output_tail"].replace("\n", " ").replace("|", "/")[:220]
            lines.append(f"| `{p['id']}` | `{p['mode']}` | {detail} |")
        lines.append("")

    lines.extend([
        "## All Apps",
        "",
        "| App | Type | Surface | LOC | Score | Prog | Web | Stdio | Test | Graph | Failures |",
        "| --- | --- | --- | ---: | ---: | :---: | :---: | :---: | :---: | :---: | --- |",
    ])
    for a in report["apps"]:
        def badge(t: dict[str, Any]) -> str:
            if not t["present"]:
                return "—"
            return "OK" if t["ok"] else "FAIL"
        g = "Y" if any("graph" in p for p in a["permissions"]) else "—"
        lines.append(
            f"| `{a['id']}` | {a['dir_type']} | {a['surface'] or '—'} | {a['loc']} | {a['quality_score']} "
            f"| {badge(a['targets']['program'])} | {badge(a['targets']['web'])} | {badge(a['targets']['stdio'])} "
            f"| {badge(a['tests'])} | {g} | {', '.join(a['failures']) or '—'} |"
        )
    lines.extend(["", "## All Packages", "", "| Package | Mode | LOC | Status |", "| --- | --- | ---: | --- |"])
    for p in report["packages"]:
        lines.append(f"| `{p['id']}` | `{p['mode']}` | {p['loc']} | {'OK' if p['ok'] else 'FAIL'} |")
    return "\n".join(lines) + "\n"


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(allow_abbrev=False, description="Automated census of all Roc apps and packages.")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--write", action="store_true", help="Write CENSUS.json and CENSUS.md.")
    mode.add_argument("--check", action="store_true", help="Exit nonzero if any app or package fails.")
    parser.add_argument("--app", action="append", default=[], help="Audit only specified app ID (repeatable).")
    parser.add_argument("--workers", type=int, default=max(2, min(8, os.cpu_count() or 4)), help="Parallel workers.")
    parser.add_argument("--json", action="store_true", help="Print JSON summary to stdout.")
    parser.add_argument("--skip-wasm", action="store_true", help="Reserved compatibility flag (checks only).")
    args = parser.parse_args(argv)
    if args.workers < 1 or args.workers > 32:
        parser.error("--workers must be between 1 and 32")
    return args


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    roc = find_roc()
    if not roc:
        print("roc_app_census: pinned `roc` compiler not found on PATH or /home/antigravity/.local/bin", file=sys.stderr)
        return 2
    ver_res = run_cmd([roc, "version"], cwd=REPO_ROOT, timeout=15)
    roc_version = ver_res["output_tail"].splitlines()[0] if ver_res["ok"] else "unknown"

    app_dirs = sorted(p.parent for p in APPS_DIR.glob("*/app.toml"))
    if args.app:
        wanted = set(args.app)
        app_dirs = [p for p in app_dirs if p.name in wanted]
        missing = sorted(wanted - {p.name for p in app_dirs})
        if missing:
            print(f"roc_app_census: unknown app(s): {', '.join(missing)}", file=sys.stderr)
            return 2

    pkg_dirs = [] if args.app else sorted(p for p in PACKAGES_DIR.iterdir() if p.is_dir() and (p / "package.roc").is_file())

    apps: list[dict[str, Any]] = []
    pkgs: list[dict[str, Any]] = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as pool:
        app_futs = {pool.submit(audit_app, roc, d): d.name for d in app_dirs}
        pkg_futs = {pool.submit(audit_package, roc, d): d.name for d in pkg_dirs}
        for fut in concurrent.futures.as_completed(app_futs):
            apps.append(fut.result())
        for fut in concurrent.futures.as_completed(pkg_futs):
            pkgs.append(fut.result())

    apps.sort(key=lambda r: r["id"])
    pkgs.sort(key=lambda r: r["id"])
    legacy = [] if args.app else audit_legacy_roc_apps()

    roc_apps = [a for a in apps if a["kind"] in ("roc-world", "roc-web-wasm")]
    summary = {
        "apps_total": len(apps),
        "apps_ok": sum(1 for a in apps if a["ok"]),
        "apps_failed": sum(1 for a in apps if not a["ok"]),
        "packages_total": len(pkgs),
        "packages_ok": sum(1 for p in pkgs if p["ok"]),
        "packages_failed": sum(1 for p in pkgs if not p["ok"]),
        "legacy_roc_apps": len(legacy),
        "missing_web": [a["id"] for a in roc_apps if not a["targets"]["web"]["present"]],
        "missing_program": [a["id"] for a in roc_apps if not a["targets"]["program"]["present"]],
        "missing_stdio": [a["id"] for a in roc_apps if not a["targets"]["stdio"]["present"]],
        "thin_apps": [a["id"] for a in roc_apps if a["loc"] < 250],
    }
    report = {
        "roc_version": roc_version,
        "summary": summary,
        "apps": apps,
        "packages": pkgs,
        "legacy_roc_apps": legacy,
    }

    if args.write and not args.app:
        OUT_DIR.mkdir(parents=True, exist_ok=True)
        OUT_JSON.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        OUT_MD.write_text(render_markdown(report), encoding="utf-8")

    if args.json:
        print(json.dumps(summary, indent=2))
    else:
        print(f"Census ({roc_version}): apps {summary['apps_ok']}/{summary['apps_total']} ok, packages {summary['packages_ok']}/{summary['packages_total']} ok, legacy {summary['legacy_roc_apps']}")
        if summary["apps_failed"]:
            print("Failing apps:", ", ".join(a["id"] for a in apps if not a["ok"]))
        if summary["packages_failed"]:
            print("Failing packages:", ", ".join(p["id"] for p in pkgs if not p["ok"]))
    if args.check and (summary["apps_failed"] > 0 or summary["packages_failed"] > 0):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
