#!/usr/bin/env python3
"""Validate license notices and aggregate deterministic THIRD_PARTY_NOTICES.md.

Argument contract (#3352):
  Every argument is declared and parsed strictly with allow_abbrev=False
  before any file read or write. Unknown flags, stray positionals, or
  missing/conflicting mode flags exit with code 2.

Usage:
  check_licenses.py --check [--notices-dir <path>] [--output <path>]
  check_licenses.py --write-notices [--notices-dir <path>] [--output <path>]

Authoritative policy (#31678 C3, #31691 C2, doc/2026-11-10_design_id5977_license_taxonomy.md):
  - Hard-reject (exit 1) ANY NonCommercial (-NC, CC-BY-NC*, NC-SA, NC-ND, NC)
    or GPL-family / restricted source-available token (GPL, AGPL, LGPL, SSPL,
    BUSL, CommonsClause) anywhere in an SPDX expression — including inside OR
    or AND compounds — so nothing ambiguous can slip through.
  - Only allowlisted SPDX tokens are permitted.
  - MPL-2.0 entries must declare `copyleftFamily = "weak-mpl2"` and provide a
    non-empty `sourceOfferUrl` or `correspondingSourceNote`.
  - CC-BY-SA-3.0 / CC-BY-SA-4.0 entries must declare
    `copyleftFamily = "weak-cc-by-sa"`.
  - Dual `MPL-2.0 AND CC-BY-SA-*` entries may declare either `"weak-mpl2"` or
    `"weak-cc-by-sa"` and must satisfy BOTH MPL-2.0 source evidence
    (`sourceOfferUrl` or `correspondingSourceNote`) AND CC-BY-SA share-alike
    acknowledgment (`shareAlikeNote` or mentioning CC-BY-SA / share-alike in
    `evidence`).
  - Every notice JSON must conform to schema "id.license-notice/v1" with full
    license text (inline `licenseText` or verified repo-relative `licenseFile`).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

REPO_ROOT = Path(__file__).resolve().parents[3]
DEFAULT_NOTICES_DIR = REPO_ROOT / "pkgs" / "id-explorer" / "platforms" / "notices"
NOTICE_SCHEMA = "id.license-notice/v1"

ALLOWED_SPDX = frozenset(
    {
        "CC0-1.0",
        "0BSD",
        "MIT",
        "MIT-0",
        "Expat",
        "ISC",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "BSD-3-Clause-Clear",
        "Apache-2.0",
        "Zlib",
        "Unlicense",
        "BlueOak-1.0.0",
        "CC-BY-4.0",
        "CC-BY-3.0",
        "CC-BY-SA-4.0",
        "CC-BY-SA-3.0",
        "MPL-2.0",
    }
)

ALLOWED_COPYLEFT_FAMILIES = frozenset({"none", "weak-mpl2", "weak-cc-by-sa"})

REQUIRED_FIELDS = (
    "schema",
    "systemId",
    "component",
    "spdx",
    "upstreamUrl",
    "revision",
    "attribution",
    "evidence",
    "commercialUse",
    "copyleftFamily",
)

FORBIDDEN_FAMILY_PATTERNS = (
    ("noncommercial", re.compile(r"(?:^|[-_.+])nc(?:$|[-_.+0-9])", re.IGNORECASE)),
    ("gpl-family", re.compile(r"(?:^|[-_.+])(?:a|l)?gpl(?:$|[-_.+0-9])", re.IGNORECASE)),
    ("sspl", re.compile(r"(?:^|[-_.+])sspl(?:$|[-_.+0-9])", re.IGNORECASE)),
    ("busl", re.compile(r"(?:^|[-_.+])busl(?:$|[-_.+0-9])", re.IGNORECASE)),
    ("commons-clause", re.compile(r"commons[-_]?clause", re.IGNORECASE)),
    ("proprietary", re.compile(r"proprietary", re.IGNORECASE)),
    ("unlicensed", re.compile(r"unlicensed", re.IGNORECASE)),
    ("unknown", re.compile(r"(?:^|[-_.+])unknown(?:$|[-_.+0-9])", re.IGNORECASE)),
)

TOKEN_RE = re.compile(r"\(|\)|[^\s()]+")
CONTROL_CHAR_RE = re.compile(r"[\x00-\x1f\x7f]")


class PolicyError(ValueError):
    """Raised when a notice file or SPDX expression violates policy."""


def _check_forbidden_token(token: str) -> str | None:
    for family, pattern in FORBIDDEN_FAMILY_PATTERNS:
        if pattern.search(token):
            return family
    return None


def parse_spdx_expression(expr: str) -> list[str]:
    """Parse a compound SPDX expression (AND / OR / parens) and return leaf tokens.

    Rejects empty expressions, unbalanced parentheses, dangling operators,
    any forbidden NC/GPL/SSPL/BUSL/CommonsClause/proprietary/unknown token
    anywhere in the expression, and any token outside ALLOWED_SPDX.
    """
    if not isinstance(expr, str) or not expr.strip():
        raise PolicyError("SPDX expression must be a non-empty string")

    raw_tokens = TOKEN_RE.findall(expr)
    if not raw_tokens:
        raise PolicyError("SPDX expression has no tokens")

    leaves: list[str] = []
    pos = 0

    def parse_or() -> None:
        parse_and()
        nonlocal pos
        while pos < len(raw_tokens) and raw_tokens[pos].upper() == "OR":
            if raw_tokens[pos] != "OR":
                raise PolicyError(f"SPDX operator must be uppercase 'OR', got {raw_tokens[pos]!r}")
            pos += 1
            parse_and()

    def parse_and() -> None:
        parse_primary()
        nonlocal pos
        while pos < len(raw_tokens) and raw_tokens[pos].upper() == "AND":
            if raw_tokens[pos] != "AND":
                raise PolicyError(f"SPDX operator must be uppercase 'AND', got {raw_tokens[pos]!r}")
            pos += 1
            parse_primary()

    def parse_primary() -> None:
        nonlocal pos
        if pos >= len(raw_tokens):
            raise PolicyError(f"unexpected end of SPDX expression {expr!r}")
        tok = raw_tokens[pos]
        if tok == "(":
            pos += 1
            parse_or()
            if pos >= len(raw_tokens) or raw_tokens[pos] != ")":
                raise PolicyError(f"unbalanced '(' in SPDX expression {expr!r}")
            pos += 1
            return
        if tok in (")", "AND", "OR"):
            raise PolicyError(f"unexpected token {tok!r} in SPDX expression {expr!r}")
        pos += 1
        forbidden = _check_forbidden_token(tok)
        if forbidden is not None:
            raise PolicyError(
                f"forbidden license token {tok!r} ({forbidden}) in SPDX expression {expr!r}"
            )
        if tok not in ALLOWED_SPDX:
            raise PolicyError(
                f"SPDX identifier {tok!r} is not in the allowed commercial-safe list"
            )
        leaves.append(tok)

    # First scan ALL tokens so even malformed compounds containing NC/GPL
    # report the forbidden family immediately.
    for tok in raw_tokens:
        if tok in ("(", ")", "AND", "OR"):
            continue
        forbidden = _check_forbidden_token(tok)
        if forbidden is not None:
            raise PolicyError(
                f"forbidden license token {tok!r} ({forbidden}) in SPDX expression {expr!r}"
            )

    parse_or()
    if pos != len(raw_tokens):
        raise PolicyError(
            f"unexpected trailing token {raw_tokens[pos]!r} in SPDX expression {expr!r}"
        )
    if not leaves:
        raise PolicyError(f"SPDX expression {expr!r} contained no license identifiers")
    return leaves


def _is_nonempty_str(value: Any) -> bool:
    return isinstance(value, str) and bool(value.strip())


def resolve_license_text(entry: dict[str, Any], label: str, repo_root: Path) -> str:
    """Return non-empty license text from inline licenseText or repo-relative licenseFile.

    Always validates `licenseFile` whenever the key is present (even if inline
    `licenseText` is also supplied) so path traversal cannot hide beside inline text.
    """
    file_text: str | None = None
    if "licenseFile" in entry:
        rel_file = entry.get("licenseFile")
        if not _is_nonempty_str(rel_file):
            raise PolicyError(f"{label}: licenseFile must be a non-empty string when present")
        candidate = (repo_root / rel_file).resolve()
        try:
            candidate.relative_to(repo_root.resolve())
        except ValueError as exc:
            raise PolicyError(f"{label}: licenseFile {rel_file!r} escapes repo root") from exc
        if not candidate.is_file():
            raise PolicyError(f"{label}: licenseFile {rel_file!r} does not exist")
        try:
            file_text = candidate.read_text(encoding="utf-8").strip()
        except (OSError, UnicodeDecodeError) as exc:
            raise PolicyError(
                f"{label}: failed to read licenseFile {rel_file!r} ({exc})"
            ) from exc
        if not file_text:
            raise PolicyError(f"{label}: licenseFile {rel_file!r} is empty")

    inline = entry.get("licenseText")
    if _is_nonempty_str(inline):
        return inline.strip()
    if file_text is not None:
        return file_text

    raise PolicyError(f"{label}: must provide non-empty 'licenseText' or valid 'licenseFile'")


def validate_notice(
    entry: Any,
    label: str,
    repo_root: Path = REPO_ROOT,
) -> dict[str, Any]:
    """Validate one notice JSON object and return normalized record."""
    if not isinstance(entry, dict):
        raise PolicyError(f"{label}: notice must be a JSON object")

    missing = [field for field in REQUIRED_FIELDS if field not in entry]
    if missing:
        raise PolicyError(f"{label}: missing required fields: {', '.join(missing)}")

    if entry["schema"] != NOTICE_SCHEMA:
        raise PolicyError(
            f"{label}: schema must be {NOTICE_SCHEMA!r}, got {entry['schema']!r}"
        )

    for str_field in ("systemId", "component", "upstreamUrl", "revision", "attribution", "evidence"):
        if not _is_nonempty_str(entry[str_field]):
            raise PolicyError(f"{label}: field {str_field!r} must be a non-empty string")

    for header_field in ("systemId", "component", "spdx", "attribution"):
        val = entry.get(header_field)
        if isinstance(val, str) and CONTROL_CHAR_RE.search(val):
            raise PolicyError(
                f"{label}: field {header_field!r} must not contain newlines or control characters"
            )

    parsed_url = urlparse(entry["upstreamUrl"].strip())
    if parsed_url.scheme not in ("http", "https") or not parsed_url.netloc:
        raise PolicyError(
            f"{label}: field 'upstreamUrl' must be a valid http:// or https:// URL"
        )

    if entry["commercialUse"] is not True:
        raise PolicyError(f"{label}: commercialUse must be strictly true")

    copyleft_family = entry["copyleftFamily"]
    if copyleft_family not in ALLOWED_COPYLEFT_FAMILIES:
        raise PolicyError(
            f"{label}: copyleftFamily must be one of {sorted(ALLOWED_COPYLEFT_FAMILIES)}, "
            f"got {copyleft_family!r}"
        )

    spdx = entry["spdx"]
    leaves = parse_spdx_expression(spdx)

    has_mpl = "MPL-2.0" in leaves
    has_cc_sa = any(tok.startswith("CC-BY-SA-") for tok in leaves)

    if has_mpl and has_cc_sa:
        if copyleft_family not in ("weak-mpl2", "weak-cc-by-sa"):
            raise PolicyError(
                f"{label}: dual MPL-2.0 + CC-BY-SA entry must declare copyleftFamily "
                "'weak-mpl2' or 'weak-cc-by-sa'"
            )
    elif has_mpl:
        if copyleft_family != "weak-mpl2":
            raise PolicyError(f"{label}: MPL-2.0 entry must declare copyleftFamily='weak-mpl2'")
    elif has_cc_sa:
        if copyleft_family != "weak-cc-by-sa":
            raise PolicyError(
                f"{label}: CC-BY-SA entry must declare copyleftFamily='weak-cc-by-sa'"
            )
    elif copyleft_family != "none":
        raise PolicyError(
            f"{label}: permissive/public-domain SPDX {spdx!r} must declare copyleftFamily='none'"
        )

    if has_mpl:
        if not (
            _is_nonempty_str(entry.get("sourceOfferUrl"))
            or _is_nonempty_str(entry.get("correspondingSourceNote"))
        ):
            raise PolicyError(
                f"{label}: MPL-2.0 entry requires non-empty 'sourceOfferUrl' or "
                "'correspondingSourceNote'"
            )
    if has_cc_sa and has_mpl:
        ev_lower = entry["evidence"].lower()
        if not (
            _is_nonempty_str(entry.get("shareAlikeNote"))
            or "cc-by-sa" in ev_lower
            or "share-alike" in ev_lower
            or "sharealike" in ev_lower
        ):
            raise PolicyError(
                f"{label}: dual MPL-2.0 + CC-BY-SA entry requires share-alike compliance "
                "acknowledgment (non-empty 'shareAlikeNote' or CC-BY-SA mention in 'evidence')"
            )

    license_text = resolve_license_text(entry, label, repo_root)

    return {
        "schema": NOTICE_SCHEMA,
        "systemId": entry["systemId"].strip(),
        "component": entry["component"].strip(),
        "spdx": spdx.strip(),
        "upstreamUrl": entry["upstreamUrl"].strip(),
        "revision": entry["revision"].strip(),
        "attribution": entry["attribution"].strip(),
        "evidence": entry["evidence"].strip(),
        "commercialUse": True,
        "copyleftFamily": copyleft_family,
        "sourceOfferUrl": entry.get("sourceOfferUrl", "").strip()
        if isinstance(entry.get("sourceOfferUrl"), str)
        else "",
        "correspondingSourceNote": entry.get("correspondingSourceNote", "").strip()
        if isinstance(entry.get("correspondingSourceNote"), str)
        else "",
        "shareAlikeNote": entry.get("shareAlikeNote", "").strip()
        if isinstance(entry.get("shareAlikeNote"), str)
        else "",
        "licenseText": license_text,
    }


def load_and_validate_notices(
    notices_dir: Path,
    repo_root: Path = REPO_ROOT,
) -> tuple[list[dict[str, Any]], list[str]]:
    """Load, validate, and sort all *.json files in notices_dir."""
    if not notices_dir.is_dir():
        return [], [f"notices directory does not exist: {notices_dir}"]

    files = sorted(notices_dir.glob("*.json"))
    if not files:
        return [], [f"no notice *.json files found in {notices_dir}"]

    records: list[dict[str, Any]] = []
    errors: list[str] = []
    seen_pairs: dict[tuple[str, str], str] = {}

    for path in files:
        label = path.name
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, UnicodeDecodeError, json.JSONDecodeError) as exc:
            errors.append(f"{label}: failed to parse JSON ({exc})")
            continue
        try:
            rec = validate_notice(data, label, repo_root=repo_root)
        except PolicyError as exc:
            errors.append(str(exc))
            continue
        pair = (rec["systemId"], rec["component"])
        if pair in seen_pairs:
            errors.append(
                f"{label}: duplicate (systemId, component) pair {pair!r} "
                f"(already declared in {seen_pairs[pair]})"
            )
            continue
        seen_pairs[pair] = label
        records.append(rec)

    records.sort(key=lambda r: (r["systemId"], r["component"], r["spdx"]))
    return records, errors


def _markdown_fence(text: str) -> str:
    """Return a backtick fence strictly longer than any backtick run in text (min 3)."""
    runs = re.findall(r"`+", text)
    max_run = max((len(r) for r in runs), default=2)
    return "`" * max(3, max_run + 1)


def render_third_party_notices(records: list[dict[str, Any]]) -> str:
    """Render deterministic THIRD_PARTY_NOTICES.md with SHA-256 footer."""
    ordered = sorted(records, key=lambda r: (r["systemId"], r["component"], r["spdx"]))
    lines = [
        "# Third-Party Notices",
        "",
        "Generated deterministically by `pkgs/id/scripts/check_licenses.py --write-notices`.",
        "Do not edit manually; update the source `notices/*.json` fragments and regenerate.",
        "",
        f"Total notices: {len(ordered)}",
        "",
    ]
    for rec in ordered:
        lines.extend(
            [
                f"## {rec['systemId']} — {rec['component']}",
                "",
                f"- **SPDX:** `{rec['spdx']}`",
                f"- **Upstream:** {rec['upstreamUrl']}",
                f"- **Revision:** `{rec['revision']}`",
                f"- **Attribution:** {rec['attribution']}",
                f"- **Copyleft family:** `{rec['copyleftFamily']}`",
                f"- **Evidence:** {rec['evidence']}",
            ]
        )
        if rec["sourceOfferUrl"]:
            lines.append(f"- **Source offer URL:** {rec['sourceOfferUrl']}")
        if rec["correspondingSourceNote"]:
            lines.append(
                f"- **Corresponding source note:** {rec['correspondingSourceNote']}"
            )
        if rec.get("shareAlikeNote"):
            lines.append(f"- **Share-alike note:** {rec['shareAlikeNote']}")
        fence = _markdown_fence(rec["licenseText"])
        lines.extend(
            [
                "",
                f"{fence}text",
                rec["licenseText"],
                fence,
                "",
            ]
        )

    body = "\n".join(lines)
    digest = hashlib.sha256(body.encode("utf-8")).hexdigest()
    return f"{body}---\nIntegrity SHA-256: `{digest}`\n"


def _nonempty_path(raw: str) -> Path:
    if not raw.strip():
        raise argparse.ArgumentTypeError("path must not be empty")
    return Path(raw)


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        allow_abbrev=False,
        description="Validate license notice fragments and generate THIRD_PARTY_NOTICES.md.",
    )
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument(
        "--check",
        action="store_true",
        help="Validate all notice JSON files (and output freshness if --output is provided).",
    )
    mode.add_argument(
        "--write-notices",
        action="store_true",
        help="Validate all notice JSON files and write deterministic THIRD_PARTY_NOTICES.md.",
    )
    parser.add_argument(
        "--notices-dir",
        type=_nonempty_path,
        default=DEFAULT_NOTICES_DIR,
        help=f"Directory containing id.license-notice/v1 JSON files (default: {DEFAULT_NOTICES_DIR}).",
    )
    parser.add_argument(
        "--output",
        type=_nonempty_path,
        default=None,
        help="Path to THIRD_PARTY_NOTICES.md (optional for --check; defaults to <notices-dir>/THIRD_PARTY_NOTICES.md for --write-notices).",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(sys.argv[1:] if argv is None else argv)
    notices_dir = args.notices_dir
    records, errors = load_and_validate_notices(notices_dir, repo_root=REPO_ROOT)

    if errors:
        for err in errors:
            print(f"FAIL {err}", file=sys.stderr)
        return 1

    rendered = render_third_party_notices(records)

    if args.write_notices:
        out_path = args.output if args.output is not None else notices_dir / "THIRD_PARTY_NOTICES.md"
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(rendered, encoding="utf-8")
        print(f"LICENSES_WROTE {out_path} ({len(records)} notices)")
        return 0

    if args.output is not None:
        if not args.output.is_file():
            print(f"FAIL notices output missing: {args.output}", file=sys.stderr)
            return 1
        actual = args.output.read_text(encoding="utf-8")
        if actual != rendered:
            print(
                f"FAIL notices output is stale: {args.output}; run with --write-notices",
                file=sys.stderr,
            )
            return 1

    print(f"LICENSES_OK {len(records)} notices valid in {notices_dir}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
