#!/usr/bin/env python3
"""Generate non-destructive OpenTofu import blocks and drift inventory.

Operator script argument contract (#3352):
  Every CLI flag and option is declared explicitly in argparse with
  ``allow_abbrev=False`` and validated before any file read, file write,
  subprocess, or network call. Unknown flags, abbreviated flags, stray
  positionals, valueless options, and mutually conflicting or missing
  required flags exit 2 naming the offending argument.

Exit codes:
  0  Completed with zero ambiguous matches.
  1  Input/IO/parse error.
  2  CLI usage / argument error.
  3  One or more resources had an ambiguous live match (never guesses an ID).
  4  --fail-on-unmanaged was set and live-unmanaged resources were found.
  5  --fail-on-missing was set and declared-missing-live resources were found.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any


SUPPORTED_RESOURCE_TYPES = {
    "cloudflare_zone",
    "cloudflare_dns_record",
    "cloudflare_ruleset",
    "cloudflare_zone_setting",
    "cloudflare_zone_dnssec",
    "cloudflare_r2_bucket",
    "cloudflare_r2_custom_domain",
    "cloudflare_workers_custom_domain",
    "cloudflare_workers_route",
    "cloudflare_certificate_pack",
    "cloudflare_origin_ca_certificate",
}

MULTI_RECORD_DNS_TYPES = {"A", "AAAA", "MX", "TXT", "NS", "SRV", "CAA", "PTR"}
# Single-value DNS types where an existing live record with different content
# must be escalated as ambiguous instead of silently ignored or guessed.
STRICT_SINGLETON_DNS_TYPES = {"CNAME"}


@dataclass(frozen=True)
class DeclaredResource:
    resource_type: str
    name: str
    address: str
    source_file: str
    attrs: dict[str, Any]
    each_key: str | None = None


@dataclass(frozen=True)
class ExistingImport:
    to_address: str
    import_id: str
    source_file: str


@dataclass
class ParsedConfig:
    variables: dict[str, Any] = field(default_factory=dict)
    resources: list[DeclaredResource] = field(default_factory=list)
    existing_imports: dict[str, ExistingImport] = field(default_factory=dict)
    # Resources behind a `local.<gate> ? var.<set> : toset([])`
    # for_each (dual-account delegation, #37268): zero instances
    # until the gate opens, so they declare nothing to import yet.
    gated_resources: list[str] = field(default_factory=list)


class ParseError(ValueError):
    """Raised when a .tf file or live snapshot cannot be parsed safely."""


# ---------------------------------------------------------------------------
# Minimal deterministic HCL parser (pure stdlib)
# ---------------------------------------------------------------------------


def _strip_comments(text: str) -> str:
    """Remove #, //, and /* */ comments while preserving string literals."""
    out: list[str] = []
    i = 0
    n = len(text)
    in_str = False
    while i < n:
        ch = text[i]
        if in_str:
            out.append(ch)
            if ch == "\\" and i + 1 < n:
                out.append(text[i + 1])
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            out.append(ch)
            i += 1
            continue
        if ch == "#":
            while i < n and text[i] != "\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "/":
            while i < n and text[i] != "\n":
                i += 1
            continue
        if ch == "/" and i + 1 < n and text[i + 1] == "*":
            end = text.find("*/", i + 2)
            if end == -1:
                raise ParseError("unterminated /* comment in HCL file")
            # Preserve newlines for readability/diagnostics.
            out.extend("\n" for _ in range(text.count("\n", i, end + 2)))
            i = end + 2
            continue
        out.append(ch)
        i += 1
    if in_str:
        raise ParseError("unterminated string literal in HCL file")
    return "".join(out)


def _skip_ws(text: str, i: int) -> int:
    n = len(text)
    while i < n and text[i] in " \t\r\n":
        i += 1
    return i


def _read_quoted_string(text: str, i: int) -> tuple[str, int]:
    if i >= len(text) or text[i] != '"':
        raise ParseError(f"expected quoted string at offset {i}")
    i += 1
    out: list[str] = []
    n = len(text)
    while i < n:
        ch = text[i]
        if ch == "\\" and i + 1 < n:
            nxt = text[i + 1]
            if nxt == "n":
                out.append("\n")
            elif nxt == "t":
                out.append("\t")
            elif nxt == "r":
                out.append("\r")
            else:
                out.append(nxt)
            i += 2
            continue
        if ch == '"':
            return "".join(out), i + 1
        out.append(ch)
        i += 1
    raise ParseError("unterminated quoted string")


def _find_matching(text: str, start: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    i = start
    n = len(text)
    in_str = False
    while i < n:
        ch = text[i]
        if in_str:
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
        elif ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return i
        i += 1
    raise ParseError(f"unmatched '{open_ch}' starting at offset {start}")


def _split_top_level_items(text: str, sep: str = ",") -> list[str]:
    """Split on sep at brace/bracket/paren depth 0, respecting strings."""
    items: list[str] = []
    buf: list[str] = []
    depth = 0
    i = 0
    n = len(text)
    in_str = False
    while i < n:
        ch = text[i]
        if in_str:
            buf.append(ch)
            if ch == "\\" and i + 1 < n:
                buf.append(text[i + 1])
                i += 2
                continue
            if ch == '"':
                in_str = False
            i += 1
            continue
        if ch == '"':
            in_str = True
            buf.append(ch)
        elif ch in "{[(":
            depth += 1
            buf.append(ch)
        elif ch in "}])":
            depth -= 1
            buf.append(ch)
        elif ch == sep and depth == 0:
            chunk = "".join(buf).strip()
            if chunk:
                items.append(chunk)
            buf = []
        else:
            buf.append(ch)
        i += 1
    chunk = "".join(buf).strip()
    if chunk:
        items.append(chunk)
    return items


def _parse_value(raw: str) -> Any:
    """Parse a simple HCL expression into a Python value or {'__ref__': expr}."""
    s = raw.strip()
    if not s:
        return ""
    if s.startswith('"') and s.endswith('"'):
        val, end = _read_quoted_string(s, 0)
        if end == len(s):
            return val
    if s == "true":
        return True
    if s == "false":
        return False
    if s == "null":
        return None
    if re.fullmatch(r"-?\d+", s):
        return int(s)
    if re.fullmatch(r"-?\d+\.\d+", s):
        return float(s)
    if s.startswith("[") and s.endswith("]"):
        if _find_matching(s, 0, "[", "]") == len(s) - 1:
            inner = s[1:-1].strip()
            if not inner:
                return []
            return [_parse_value(item) for item in _split_top_level_items(inner)]
    if s.startswith("{") and s.endswith("}"):
        if _find_matching(s, 0, "{", "}") == len(s) - 1:
            return _parse_body_attrs(s[1:-1])
    toset_match = re.fullmatch(r"toset\((.*)\)", s, re.DOTALL)
    if toset_match:
        inner = _parse_value(toset_match.group(1))
        if isinstance(inner, list):
            return {"__toset__": inner}
    return {"__ref__": s}


def _parse_body_attrs(body: str) -> dict[str, Any]:
    """Parse key = value assignments from an HCL block or object body."""
    attrs: dict[str, Any] = {}
    i = 0
    n = len(body)
    while i < n:
        i = _skip_ws(body, i)
        if i >= n:
            break
        # Read attribute key (bare identifier or quoted string)
        if body[i] == '"':
            key, i = _read_quoted_string(body, i)
        else:
            m = re.match(r"[A-Za-z_][A-Za-z0-9_-]*", body[i:])
            if not m:
                break
            key = m.group(0)
            i += len(key)
        i = _skip_ws(body, i)
        if i >= n:
            break
        if body[i] == "=":
            i = _skip_ws(body, i + 1)
            val_start = i
            # Advance to end of expression (matching delimiters or newline at depth 0)
            depth = 0
            in_str = False
            while i < n:
                ch = body[i]
                if in_str:
                    if ch == "\\" and i + 1 < n:
                        i += 2
                        continue
                    if ch == '"':
                        in_str = False
                    i += 1
                    continue
                if ch == '"':
                    in_str = True
                elif ch in "{[(":
                    depth += 1
                elif ch in "}])":
                    depth -= 1
                elif ch in "\n," and depth == 0:
                    break
                i += 1
            attrs[key] = _parse_value(body[val_start:i])
            if i < n and body[i] in "\n,":
                i += 1
        elif body[i] == "{":
            end = _find_matching(body, i, "{", "}")
            attrs[key] = _parse_body_attrs(body[i + 1 : end])
            i = end + 1
        else:
            # Skip nested label block header if present (not needed for current attrs)
            while i < n and body[i] not in "{\n":
                i += 1
            if i < n and body[i] == "{":
                end = _find_matching(body, i, "{", "}")
                i = end + 1
            elif i < n:
                i += 1
    return attrs


def parse_tf_file(path: Path, config: ParsedConfig) -> None:
    """Parse variable, resource, and import blocks from one .tf file."""
    raw = path.read_text(encoding="utf-8")
    cleaned = _strip_comments(raw)
    i = 0
    n = len(cleaned)
    rel_name = path.name
    while i < n:
        i = _skip_ws(cleaned, i)
        if i >= n:
            break
        m = re.match(r"[A-Za-z_][A-Za-z0-9_-]*", cleaned[i:])
        if not m:
            raise ParseError(f"{path}: unexpected token at offset {i}")
        block_type = m.group(0)
        i += len(block_type)
        labels: list[str] = []
        while True:
            i = _skip_ws(cleaned, i)
            if i >= n:
                raise ParseError(f"{path}: unexpected EOF in block '{block_type}'")
            if cleaned[i] == "{":
                break
            if cleaned[i] == '"':
                lbl, i = _read_quoted_string(cleaned, i)
                labels.append(lbl)
            else:
                lm = re.match(r"[A-Za-z_][A-Za-z0-9_-]*", cleaned[i:])
                if not lm:
                    raise ParseError(
                        f"{path}: unexpected label token in '{block_type}'"
                    )
                labels.append(lm.group(0))
                i += len(lm.group(0))
        end = _find_matching(cleaned, i, "{", "}")
        body = cleaned[i + 1 : end]
        i = end + 1

        if block_type == "variable" and len(labels) == 1:
            attrs = _parse_body_attrs(body)
            if "default" in attrs:
                config.variables[labels[0]] = attrs["default"]
        elif block_type == "import" and len(labels) == 0:
            attrs = _parse_body_attrs(body)
            to_expr = attrs.get("to")
            to_addr = (
                to_expr["__ref__"]
                if isinstance(to_expr, dict) and "__ref__" in to_expr
                else str(to_expr or "")
            )
            imp_id = attrs.get("id")
            if not to_addr or not isinstance(imp_id, str) or not imp_id:
                raise ParseError(f"{path}: import block missing literal 'to' or 'id'")
            if to_addr in config.existing_imports:
                raise ParseError(f"{path}: duplicate import block for '{to_addr}'")
            config.existing_imports[to_addr] = ExistingImport(
                to_address=to_addr,
                import_id=imp_id,
                source_file=rel_name,
            )
        elif block_type == "resource" and len(labels) == 2:
            rtype, rname = labels
            attrs = _parse_body_attrs(body)
            if "for_each" in attrs:
                fe = attrs["for_each"]
                keys: list[str]
                if isinstance(fe, dict) and "__toset__" in fe:
                    raw_keys = fe["__toset__"]
                    if not all(isinstance(k, str) for k in raw_keys):
                        raise ParseError(
                            f"{path}: resource {rtype}.{rname} has non-string for_each key"
                        )
                    keys = sorted(set(raw_keys))
                elif isinstance(fe, dict) and "__ref__" not in fe:
                    keys = sorted(str(k) for k in fe.keys())
                elif isinstance(fe, dict) and re.fullmatch(
                    r"local\.[A-Za-z0-9_]+ \? var\.[A-Za-z0-9_]+ : toset\(\[\]\)",
                    str(fe.get("__ref__", "")),
                ):
                    config.gated_resources.append(f"{rtype}.{rname}")
                    keys = []
                else:
                    raise ParseError(
                        f"{path}: resource {rtype}.{rname} uses unsupported dynamic for_each: {fe!r}"
                    )
                for key in keys:
                    expanded = _substitute_each(attrs, key)
                    expanded.pop("for_each", None)
                    addr = f'{rtype}.{rname}["{key}"]'
                    config.resources.append(
                        DeclaredResource(
                            resource_type=rtype,
                            name=rname,
                            address=addr,
                            source_file=rel_name,
                            attrs=expanded,
                            each_key=key,
                        )
                    )
            else:
                addr = f"{rtype}.{rname}"
                config.resources.append(
                    DeclaredResource(
                        resource_type=rtype,
                        name=rname,
                        address=addr,
                        source_file=rel_name,
                        attrs=attrs,
                    )
                )


def _substitute_each(value: Any, key: str) -> Any:
    if isinstance(value, dict):
        if value.get("__ref__") in ("each.key", "each.value"):
            return key
        return {k: _substitute_each(v, key) for k, v in value.items()}
    if isinstance(value, list):
        return [_substitute_each(v, key) for v in value]
    return value


def load_tf_dir(tf_dir: Path) -> ParsedConfig:
    """Parse all *.tf files in tf_dir in deterministic sorted order."""
    if not tf_dir.is_dir():
        raise ParseError(f"tf directory does not exist: {tf_dir}")
    tf_files = sorted(p for p in tf_dir.iterdir() if p.is_file() and p.suffix == ".tf")
    if not tf_files:
        raise ParseError(f"no .tf files found in {tf_dir}")
    config = ParsedConfig()
    for tf_file in tf_files:
        parse_tf_file(tf_file, config)
    config.resources.sort(key=lambda r: (r.resource_type, r.address))
    return config


# ---------------------------------------------------------------------------
# Normalization and matching against live Cloudflare API JSON snapshot
# ---------------------------------------------------------------------------


def _extract_list(snapshot: dict[str, Any], key: str) -> list[dict[str, Any]]:
    raw = snapshot.get(key, [])
    if raw is None:
        return []
    if isinstance(raw, dict) and "result" in raw:
        raw = raw["result"]
    if not isinstance(raw, list):
        raise ParseError(
            f"live snapshot key '{key}' must be a list or {{result: [...]}}"
        )
    items: list[dict[str, Any]] = []
    for idx, entry in enumerate(raw):
        if not isinstance(entry, dict):
            raise ParseError(f"live snapshot '{key}[{idx}]' must be a JSON object")
        items.append(entry)
    return items


def _norm_host(name: str) -> str:
    return name.strip().lower().rstrip(".")


def _norm_dns_content(rtype: str, content: Any) -> str:
    text = str(content or "").strip()
    if rtype.upper() == "TXT":
        # Cloudflare sometimes returns TXT content wrapped in double quotes.
        if len(text) >= 2 and text.startswith('"') and text.endswith('"'):
            text = text[1:-1]
        return text
    if rtype.upper() in {"MX", "CNAME", "NS", "PTR"}:
        return text.lower().rstrip(".")
    if rtype.upper() == "AAAA":
        return text.lower()
    return text


def _expand_dns_fqdn(raw_name: str, zone_name: str) -> str:
    z = _norm_host(zone_name)
    n = _norm_host(raw_name)
    if n in ("", "@"):
        return z
    if n == z or n.endswith("." + z):
        return n
    return f"{n}.{z}"


def _resolve_scalar(
    val: Any,
    config: ParsedConfig,
    account_id: str | None,
    zone_ids_by_addr: dict[str, str],
    bucket_names_by_addr: dict[str, str],
) -> Any:
    if not isinstance(val, dict) or "__ref__" not in val:
        return val
    ref = val["__ref__"].strip()
    if ref == "var.cloudflare_account_id":
        return account_id or config.variables.get("cloudflare_account_id")
    if ref.startswith("var."):
        return config.variables.get(ref[4:])
    if ref.endswith(".id") and ref[:-3] in zone_ids_by_addr:
        return zone_ids_by_addr[ref[:-3]]
    if ref.endswith(".name") and ref[:-5] in bucket_names_by_addr:
        return bucket_names_by_addr[ref[:-5]]
    return val


def _hcl_escape(value: str) -> str:
    return value.replace("\\", "\\\\").replace('"', '\\"')


def _live_item_key(
    category: str, item: dict[str, Any], default_account: str | None
) -> tuple[str, ...]:
    if category == "zones":
        return ("cloudflare_zone", str(item.get("id", "")))
    if category == "dns_records":
        return (
            "cloudflare_dns_record",
            str(item.get("zone_id", "")),
            str(item.get("id", "")),
        )
    if category == "rulesets":
        scope = str(
            item.get("zone_id") or item.get("account_id") or default_account or ""
        )
        return ("cloudflare_ruleset", scope, str(item.get("id", "")))
    if category == "zone_settings":
        sid = str(item.get("setting_id") or item.get("id") or "")
        return ("cloudflare_zone_setting", str(item.get("zone_id", "")), sid)
    if category == "zone_dnssec":
        return ("cloudflare_zone_dnssec", str(item.get("zone_id", "")))
    if category == "r2_buckets":
        acct = str(item.get("account_id") or default_account or "")
        return ("cloudflare_r2_bucket", acct, str(item.get("name", "")))
    if category == "r2_custom_domains":
        acct = str(item.get("account_id") or default_account or "")
        return (
            "cloudflare_r2_custom_domain",
            acct,
            str(item.get("bucket_name", "")),
            _norm_host(str(item.get("domain", ""))),
        )
    if category == "workers_custom_domains":
        acct = str(item.get("account_id") or default_account or "")
        return (
            "cloudflare_workers_custom_domain",
            acct,
            str(item.get("zone_id", "")),
            _norm_host(str(item.get("hostname", ""))),
        )
    if category == "workers_routes":
        return (
            "cloudflare_workers_route",
            str(item.get("zone_id", "")),
            str(item.get("id", "")),
        )
    if category == "certificate_packs":
        return (
            "cloudflare_certificate_pack",
            str(item.get("zone_id", "")),
            str(item.get("id", "")),
        )
    if category == "origin_ca_certificates":
        return ("cloudflare_origin_ca_certificate", str(item.get("id", "")))
    return (category, str(item.get("id", "")))


def reconcile(
    config: ParsedConfig,
    snapshot: dict[str, Any],
    account_id_override: str | None = None,
) -> dict[str, Any]:
    """Classify every declared and live resource deterministically."""
    if not isinstance(snapshot, dict):
        raise ParseError("live snapshot must be a JSON object")

    account_id = (
        account_id_override
        or snapshot.get("account_id")
        or config.variables.get("cloudflare_account_id")
    )
    if account_id is not None:
        account_id = str(account_id).strip() or None

    zones = _extract_list(snapshot, "zones")
    dns_records = _extract_list(snapshot, "dns_records")
    rulesets = _extract_list(snapshot, "rulesets")
    zone_settings = _extract_list(snapshot, "zone_settings")
    zone_dnssec = _extract_list(snapshot, "zone_dnssec")
    r2_buckets = _extract_list(snapshot, "r2_buckets")
    r2_custom_domains = _extract_list(snapshot, "r2_custom_domains")
    workers_custom_domains = _extract_list(snapshot, "workers_custom_domains")
    workers_routes = _extract_list(snapshot, "workers_routes")
    cert_packs = _extract_list(snapshot, "certificate_packs")
    origin_certs = _extract_list(snapshot, "origin_ca_certificates")

    zone_name_by_id: dict[str, str] = {}
    zone_id_by_name: dict[str, str] = {}
    for z in zones:
        zid = str(z.get("id", "")).strip()
        zname = _norm_host(str(z.get("name", "")))
        if zid and zname:
            zone_name_by_id[zid] = zname
            zone_id_by_name.setdefault(zname, zid)

    claimed_live_keys: set[tuple[str, ...]] = set()
    ambiguous_live_keys: set[tuple[str, ...]] = set()
    results: list[dict[str, Any]] = []
    imports_to_emit: list[dict[str, str]] = []

    zone_ids_by_addr: dict[str, str] = {}
    zone_names_by_addr: dict[str, str] = {}
    bucket_names_by_addr: dict[str, str] = {}

    def record_entry(
        res: DeclaredResource,
        status: str,
        import_id: str | None = None,
        reason: str = "",
        candidates: list[str] | None = None,
        live_key: tuple[str, ...] | None = None,
    ) -> None:
        existing = config.existing_imports.get(res.address)
        existing_import_id = existing.import_id if existing else None
        emit = False

        if status == "matched-import" and import_id is not None:
            if existing_import_id is not None:
                if existing_import_id != import_id:
                    status = "ambiguous"
                    reason = (
                        f"existing import block in {existing.source_file} has id "
                        f"'{existing_import_id}', but live match resolved to '{import_id}'"
                    )
                    candidates = sorted({existing_import_id, import_id})
                    import_id = None
                else:
                    # Already declared in an existing .tf file; do not duplicate.
                    emit = False
            else:
                emit = True

        if status == "matched-import" and live_key is not None:
            claimed_live_keys.add(live_key)

        entry: dict[str, Any] = {
            "address": res.address,
            "type": res.resource_type,
            "source_file": res.source_file,
            "status": status,
        }
        if import_id is not None:
            entry["import_id"] = import_id
        if existing_import_id is not None:
            entry["existing_import_id"] = existing_import_id
        if emit and import_id is not None:
            entry["emit_import"] = True
            imports_to_emit.append(
                {
                    "to": res.address,
                    "id": import_id,
                    "type": res.resource_type,
                    "source_file": res.source_file,
                }
            )
        else:
            entry["emit_import"] = False
        if reason:
            entry["reason"] = reason
        if candidates:
            entry["candidates"] = sorted(candidates)
        results.append(entry)

    # Pass 1: zones and R2 buckets (referenced by downstream resources)
    for res in config.resources:
        if res.resource_type == "cloudflare_zone":
            zname = _norm_host(str(res.attrs.get("name", "")))
            zone_names_by_addr[res.address] = zname
            matches = [z for z in zones if _norm_host(str(z.get("name", ""))) == zname]
            if len(matches) == 1:
                zid = str(matches[0].get("id", "")).strip()
                if not zid:
                    record_entry(
                        res, "ambiguous", reason="live zone match is missing id"
                    )
                else:
                    zone_ids_by_addr[res.address] = zid
                    lkey = _live_item_key("zones", matches[0], account_id)
                    record_entry(res, "matched-import", import_id=zid, live_key=lkey)
            elif len(matches) > 1:
                cands = [str(m.get("id", "<missing-id>")) for m in matches]
                for m in matches:
                    ambiguous_live_keys.add(_live_item_key("zones", m, account_id))
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live zones named '{zname}'",
                    candidates=cands,
                )
            else:
                # Preserve existing import id as zone_id fallback only if declared
                existing = config.existing_imports.get(res.address)
                if existing:
                    zone_ids_by_addr[res.address] = existing.import_id
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live zone named '{zname}'",
                )
        elif res.resource_type == "cloudflare_r2_bucket":
            bname = str(res.attrs.get("name", "")).strip()
            acct = _resolve_scalar(
                res.attrs.get("account_id"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            acct_str = str(acct).strip() if acct else ""
            if bname:
                bucket_names_by_addr[res.address] = bname
            matches = [
                b
                for b in r2_buckets
                if str(b.get("name", "")).strip() == bname
                and (
                    not acct_str
                    or str(b.get("account_id") or account_id or "").strip() == acct_str
                )
            ]
            if len(matches) == 1:
                m = matches[0]
                m_acct = str(
                    m.get("account_id") or acct_str or account_id or ""
                ).strip()
                if not m_acct or not bname:
                    record_entry(
                        res,
                        "ambiguous",
                        reason="R2 bucket match missing account_id or name",
                    )
                else:
                    jurisdiction = str(m.get("jurisdiction") or "").strip()
                    imp_id = (
                        f"{m_acct}/{bname}/{jurisdiction}"
                        if jurisdiction and jurisdiction != "default"
                        else f"{m_acct}/{bname}"
                    )
                    lkey = _live_item_key("r2_buckets", m, account_id)
                    record_entry(res, "matched-import", import_id=imp_id, live_key=lkey)
            elif len(matches) > 1:
                cands = [
                    f"{m.get('account_id') or account_id or ''}/{m.get('name', '')}"
                    for m in matches
                ]
                for m in matches:
                    ambiguous_live_keys.add(_live_item_key("r2_buckets", m, account_id))
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live R2 buckets named '{bname}'",
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live R2 bucket named '{bname}'",
                )

    # Pass 2: all other declared resources
    for res in config.resources:
        if res.resource_type in ("cloudflare_zone", "cloudflare_r2_bucket"):
            continue

        if res.resource_type == "cloudflare_dns_record":
            raw_zone = res.attrs.get("zone_id")
            zone_ref_addr = (
                raw_zone["__ref__"][:-3]
                if isinstance(raw_zone, dict)
                and "__ref__" in raw_zone
                and raw_zone["__ref__"].endswith(".id")
                else None
            )
            zid = _resolve_scalar(
                raw_zone, config, account_id, zone_ids_by_addr, bucket_names_by_addr
            )
            zid_str = str(zid).strip() if isinstance(zid, str) else ""
            zname = zone_name_by_id.get(zid_str) or (
                zone_names_by_addr.get(zone_ref_addr, "") if zone_ref_addr else ""
            )
            if not zid_str or not zname:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason="target zone is not present in live snapshot",
                )
                continue

            rtype = str(res.attrs.get("type", "")).upper()
            fqdn = _expand_dns_fqdn(str(res.attrs.get("name", "")), zname)
            want_content = _norm_dns_content(rtype, res.attrs.get("content", ""))
            if rtype == "CAA" and isinstance(res.attrs.get("data"), dict):
                d = res.attrs["data"]
                want_content = _norm_dns_content(
                    rtype,
                    f'{d.get("flags", 0)} {d.get("tag", "")} "{d.get("value", "")}"',
                )
            want_priority = res.attrs.get("priority")

            same_name_type = []
            for rec in dns_records:
                rzid = str(rec.get("zone_id", "")).strip()
                if not rzid and rec.get("zone_name"):
                    rzid = zone_id_by_name.get(_norm_host(str(rec["zone_name"])), "")
                if rzid != zid_str:
                    continue
                if str(rec.get("type", "")).upper() != rtype:
                    continue
                rfqdn = _expand_dns_fqdn(str(rec.get("name", "")), zname)
                if rfqdn == fqdn:
                    same_name_type.append(rec)

            exact = []
            for rec in same_name_type:
                got_content = _norm_dns_content(rtype, rec.get("content", ""))
                if got_content != want_content:
                    continue
                if rtype in ("MX", "SRV") and want_priority is not None:
                    if rec.get("priority") != want_priority:
                        continue
                exact.append(rec)

            if len(exact) == 1:
                rec = exact[0]
                rid = str(rec.get("id", "")).strip()
                if not rid:
                    record_entry(
                        res, "ambiguous", reason="live DNS record match is missing id"
                    )
                else:
                    lkey = _live_item_key("dns_records", rec, account_id)
                    record_entry(
                        res,
                        "matched-import",
                        import_id=f"{zid_str}/{rid}",
                        live_key=lkey,
                    )
            elif len(exact) > 1:
                cands = [f"{zid_str}/{m.get('id', '<missing-id>')}" for m in exact]
                for m in exact:
                    ambiguous_live_keys.add(
                        _live_item_key("dns_records", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple identical live {rtype} records for '{fqdn}'",
                    candidates=cands,
                )
            elif rtype in STRICT_SINGLETON_DNS_TYPES and len(same_name_type) >= 1:
                cands = [
                    f"{zid_str}/{m.get('id', '<missing-id>')} ({m.get('content', '')})"
                    for m in same_name_type
                ]
                for m in same_name_type:
                    ambiguous_live_keys.add(
                        _live_item_key("dns_records", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=(
                        f"live {rtype} record(s) exist for '{fqdn}' with different content "
                        f"(declared '{want_content}')"
                    ),
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live {rtype} record for '{fqdn}' matching declared content",
                )

        elif res.resource_type == "cloudflare_ruleset":
            kind = str(res.attrs.get("kind", "")).strip()
            phase = str(res.attrs.get("phase", "")).strip()
            name = str(res.attrs.get("name", "")).strip()
            if kind == "zone":
                zid = _resolve_scalar(
                    res.attrs.get("zone_id"),
                    config,
                    account_id,
                    zone_ids_by_addr,
                    bucket_names_by_addr,
                )
                zid_str = str(zid).strip() if isinstance(zid, str) else ""
                if not zid_str:
                    record_entry(
                        res,
                        "declared-missing-live",
                        reason="target zone is not present in live snapshot",
                    )
                    continue
                matches = [
                    rs
                    for rs in rulesets
                    if str(rs.get("zone_id", "")).strip() == zid_str
                    and str(rs.get("kind", "")).strip() == kind
                    and str(rs.get("phase", "")).strip() == phase
                ]
                prefix = f"zones/{zid_str}"
            else:
                acct = _resolve_scalar(
                    res.attrs.get("account_id"),
                    config,
                    account_id,
                    zone_ids_by_addr,
                    bucket_names_by_addr,
                )
                acct_str = str(acct).strip() if isinstance(acct, str) else ""
                matches = [
                    rs
                    for rs in rulesets
                    if (
                        not acct_str
                        or str(rs.get("account_id") or account_id or "").strip()
                        == acct_str
                    )
                    and str(rs.get("kind", "")).strip() == kind
                    and str(rs.get("phase", "")).strip() == phase
                ]
                prefix = f"accounts/{acct_str}"

            if len(matches) > 1 and name:
                by_name = [
                    rs for rs in matches if str(rs.get("name", "")).strip() == name
                ]
                if len(by_name) == 1:
                    matches = by_name

            if len(matches) == 1:
                rs = matches[0]
                rsid = str(rs.get("id", "")).strip()
                if not rsid:
                    record_entry(
                        res, "ambiguous", reason="live ruleset match is missing id"
                    )
                else:
                    lkey = _live_item_key("rulesets", rs, account_id)
                    record_entry(
                        res,
                        "matched-import",
                        import_id=f"{prefix}/{rsid}",
                        live_key=lkey,
                    )
            elif len(matches) > 1:
                cands = [f"{prefix}/{m.get('id', '<missing-id>')}" for m in matches]
                for m in matches:
                    ambiguous_live_keys.add(_live_item_key("rulesets", m, account_id))
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live {kind} rulesets for phase '{phase}'",
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live {kind} ruleset for phase '{phase}'",
                )

        elif res.resource_type == "cloudflare_zone_setting":
            zid = _resolve_scalar(
                res.attrs.get("zone_id"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            zid_str = str(zid).strip() if isinstance(zid, str) else ""
            sid = str(res.attrs.get("setting_id", "")).strip()
            if not zid_str:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason="target zone is not present in live snapshot",
                )
                continue
            matches = [
                zs
                for zs in zone_settings
                if str(zs.get("zone_id", "")).strip() == zid_str
                and str(zs.get("setting_id") or zs.get("id") or "").strip() == sid
            ]
            if len(matches) == 1:
                lkey = _live_item_key("zone_settings", matches[0], account_id)
                record_entry(
                    res,
                    "matched-import",
                    import_id=f"{zid_str}/{sid}",
                    live_key=lkey,
                )
            elif len(matches) > 1:
                cands = [f"{zid_str}/{sid}" for _ in matches]
                for m in matches:
                    ambiguous_live_keys.add(
                        _live_item_key("zone_settings", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live zone_setting entries for '{sid}'",
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live zone_setting '{sid}' in zone '{zid_str}'",
                )

        elif res.resource_type == "cloudflare_zone_dnssec":
            zid = _resolve_scalar(
                res.attrs.get("zone_id"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            zid_str = str(zid).strip() if isinstance(zid, str) else ""
            if not zid_str:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason="target zone is not present in live snapshot",
                )
                continue
            matches = [
                d for d in zone_dnssec if str(d.get("zone_id", "")).strip() == zid_str
            ]
            if len(matches) == 1:
                record_entry(
                    res,
                    "matched-import",
                    import_id=zid_str,
                    live_key=_live_item_key("zone_dnssec", matches[0], account_id),
                )
            elif len(matches) > 1:
                for m in matches:
                    ambiguous_live_keys.add(
                        _live_item_key("zone_dnssec", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live zone_dnssec entries for zone '{zid_str}'",
                    candidates=[zid_str for _ in matches],
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live zone_dnssec in zone '{zid_str}'",
                )

        elif res.resource_type == "cloudflare_r2_custom_domain":
            acct = _resolve_scalar(
                res.attrs.get("account_id"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            acct_str = str(acct).strip() if isinstance(acct, str) else ""
            bname = _resolve_scalar(
                res.attrs.get("bucket_name"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            bname_str = str(bname).strip() if isinstance(bname, str) else ""
            domain = _norm_host(str(res.attrs.get("domain", "")))
            matches = [
                d
                for d in r2_custom_domains
                if _norm_host(str(d.get("domain", ""))) == domain
                and str(d.get("bucket_name", "")).strip() == bname_str
                and (
                    not acct_str
                    or str(d.get("account_id") or account_id or "").strip() == acct_str
                )
            ]
            if len(matches) == 1:
                m = matches[0]
                m_acct = str(
                    m.get("account_id") or acct_str or account_id or ""
                ).strip()
                lkey = _live_item_key("r2_custom_domains", m, account_id)
                record_entry(
                    res,
                    "matched-import",
                    import_id=f"{m_acct}/{bname_str}/{domain}",
                    live_key=lkey,
                )
            elif len(matches) > 1:
                cands = [
                    f"{m.get('account_id') or account_id or ''}/{m.get('bucket_name', '')}/{domain}"
                    for m in matches
                ]
                for m in matches:
                    ambiguous_live_keys.add(
                        _live_item_key("r2_custom_domains", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live R2 custom domains for '{domain}'",
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live R2 custom domain '{domain}' on bucket '{bname_str}'",
                )

        elif res.resource_type == "cloudflare_workers_custom_domain":
            acct = _resolve_scalar(
                res.attrs.get("account_id"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            acct_str = str(acct).strip() if isinstance(acct, str) else ""
            zid = _resolve_scalar(
                res.attrs.get("zone_id"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            zid_str = str(zid).strip() if isinstance(zid, str) else ""
            raw_host = str(res.attrs.get("hostname", ""))
            # The parser leaves ${each.key} templates unexpanded inside
            # string values; the instance key is the substituted value.
            if "${each.key}" in raw_host and res.each_key:
                raw_host = raw_host.replace("${each.key}", res.each_key)
            hostname = _norm_host(raw_host)
            service = str(res.attrs.get("service", "")).strip()
            if not zid_str:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason="target zone is not present in live snapshot",
                )
                continue
            matches = [
                d
                for d in workers_custom_domains
                if _norm_host(str(d.get("hostname", ""))) == hostname
                and str(d.get("zone_id", "")).strip() == zid_str
            ]
            if len(matches) == 1:
                m = matches[0]
                mid = str(m.get("id", "")).strip()
                m_service = str(m.get("service", "")).strip()
                if not mid:
                    record_entry(
                        res,
                        "ambiguous",
                        reason="live Workers custom domain match is missing id",
                    )
                elif service and m_service and m_service != service:
                    record_entry(
                        res,
                        "ambiguous",
                        reason=(
                            f"live Workers custom domain '{hostname}' is "
                            f"attached to service '{m_service}', not '{service}'"
                        ),
                        candidates=[
                            f"{m.get('account_id') or acct_str or account_id or ''}/{mid}"
                        ],
                    )
                else:
                    m_acct = str(
                        m.get("account_id") or acct_str or account_id or ""
                    ).strip()
                    lkey = _live_item_key("workers_custom_domains", m, account_id)
                    record_entry(
                        res,
                        "matched-import",
                        import_id=f"{m_acct}/{mid}",
                        live_key=lkey,
                    )
            elif len(matches) > 1:
                cands = [
                    f"{m.get('account_id') or acct_str or account_id or ''}/{m.get('id', '<missing-id>')}"
                    for m in matches
                ]
                for m in matches:
                    ambiguous_live_keys.add(
                        _live_item_key("workers_custom_domains", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live Workers custom domains for '{hostname}'",
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live Workers custom domain '{hostname}'",
                )

        elif res.resource_type == "cloudflare_workers_route":
            zid = _resolve_scalar(
                res.attrs.get("zone_id"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            zid_str = str(zid).strip() if isinstance(zid, str) else ""
            pattern = str(res.attrs.get("pattern", "")).strip()
            script = str(res.attrs.get("script", "")).strip()
            if not zid_str:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason="target zone is not present in live snapshot",
                )
                continue
            matches = [
                r
                for r in workers_routes
                if str(r.get("zone_id", "")).strip() == zid_str
                and str(r.get("pattern", "")).strip() == pattern
            ]
            if len(matches) == 1:
                m = matches[0]
                mid = str(m.get("id", "")).strip()
                m_script = str(m.get("script", "")).strip()
                if not mid:
                    record_entry(
                        res,
                        "ambiguous",
                        reason="live Workers route match is missing id",
                    )
                elif script and m_script and m_script != script:
                    record_entry(
                        res,
                        "ambiguous",
                        reason=(
                            f"live Workers route '{pattern}' is attached to "
                            f"script '{m_script}', not '{script}'"
                        ),
                        candidates=[f"{zid_str}/{mid}"],
                    )
                    ambiguous_live_keys.add(
                        _live_item_key("workers_routes", m, account_id)
                    )
                else:
                    lkey = _live_item_key("workers_routes", m, account_id)
                    record_entry(
                        res,
                        "matched-import",
                        import_id=f"{zid_str}/{mid}",
                        live_key=lkey,
                    )
            elif len(matches) > 1:
                cands = [f"{zid_str}/{m.get('id', '<missing-id>')}" for m in matches]
                for m in matches:
                    ambiguous_live_keys.add(
                        _live_item_key("workers_routes", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live Workers routes for '{pattern}'",
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live Workers route '{pattern}'",
                )

        elif res.resource_type == "cloudflare_certificate_pack":
            zid = _resolve_scalar(
                res.attrs.get("zone_id"),
                config,
                account_id,
                zone_ids_by_addr,
                bucket_names_by_addr,
            )
            zid_str = str(zid).strip() if isinstance(zid, str) else ""
            hosts = sorted(_norm_host(str(h)) for h in (res.attrs.get("hosts") or []))
            if not zid_str:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason="target zone is not present in live snapshot",
                )
                continue
            matches = [
                cp
                for cp in cert_packs
                if str(cp.get("zone_id", "")).strip() == zid_str
                and sorted(_norm_host(str(h)) for h in (cp.get("hosts") or [])) == hosts
            ]
            if len(matches) == 1:
                cpid = str(matches[0].get("id", "")).strip()
                lkey = _live_item_key("certificate_packs", matches[0], account_id)
                record_entry(
                    res,
                    "matched-import",
                    import_id=f"{zid_str}/{cpid}",
                    live_key=lkey,
                )
            elif len(matches) > 1:
                cands = [f"{zid_str}/{m.get('id', '<missing-id>')}" for m in matches]
                for m in matches:
                    ambiguous_live_keys.add(
                        _live_item_key("certificate_packs", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live certificate packs for hosts {hosts}",
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live certificate pack for hosts {hosts}",
                )

        elif res.resource_type == "cloudflare_origin_ca_certificate":
            hosts = sorted(
                _norm_host(str(h)) for h in (res.attrs.get("hostnames") or [])
            )
            matches = [
                oc
                for oc in origin_certs
                if sorted(_norm_host(str(h)) for h in (oc.get("hostnames") or []))
                == hosts
            ]
            if len(matches) == 1:
                ocid = str(matches[0].get("id", "")).strip()
                lkey = _live_item_key("origin_ca_certificates", matches[0], account_id)
                record_entry(res, "matched-import", import_id=ocid, live_key=lkey)
            elif len(matches) > 1:
                cands = [str(m.get("id", "<missing-id>")) for m in matches]
                for m in matches:
                    ambiguous_live_keys.add(
                        _live_item_key("origin_ca_certificates", m, account_id)
                    )
                record_entry(
                    res,
                    "ambiguous",
                    reason=f"multiple live origin CA certificates for hostnames {hosts}",
                    candidates=cands,
                )
            else:
                record_entry(
                    res,
                    "declared-missing-live",
                    reason=f"no live origin CA certificate for hostnames {hosts}",
                )

        else:
            record_entry(
                res,
                "ambiguous",
                reason=f"unsupported resource type '{res.resource_type}' (cannot safely match)",
            )

    # Identify live-unmanaged resources (anything neither claimed nor ambiguous).
    unmanaged: list[dict[str, Any]] = []
    categories = [
        ("zones", "cloudflare_zone", zones),
        ("dns_records", "cloudflare_dns_record", dns_records),
        ("rulesets", "cloudflare_ruleset", rulesets),
        ("zone_settings", "cloudflare_zone_setting", zone_settings),
        ("zone_dnssec", "cloudflare_zone_dnssec", zone_dnssec),
        ("r2_buckets", "cloudflare_r2_bucket", r2_buckets),
        ("r2_custom_domains", "cloudflare_r2_custom_domain", r2_custom_domains),
        (
            "workers_custom_domains",
            "cloudflare_workers_custom_domain",
            workers_custom_domains,
        ),
        ("workers_routes", "cloudflare_workers_route", workers_routes),
        ("certificate_packs", "cloudflare_certificate_pack", cert_packs),
        ("origin_ca_certificates", "cloudflare_origin_ca_certificate", origin_certs),
    ]
    for cat, rtype, items in categories:
        for item in items:
            lkey = _live_item_key(cat, item, account_id)
            if lkey in claimed_live_keys or lkey in ambiguous_live_keys:
                continue
            summary: dict[str, Any] = {
                "type": rtype,
                "status": "live-unmanaged",
                "live_key": "/".join(lkey[1:]),
            }
            if cat == "zones":
                summary["name"] = item.get("name", "")
            elif cat == "dns_records":
                summary["zone_id"] = item.get("zone_id", "")
                summary["name"] = item.get("name", "")
                summary["record_type"] = item.get("type", "")
                summary["content"] = item.get("content", "")
            elif cat == "rulesets":
                summary["zone_id"] = item.get("zone_id", "")
                summary["kind"] = item.get("kind", "")
                summary["phase"] = item.get("phase", "")
                summary["name"] = item.get("name", "")
            elif cat == "zone_settings":
                summary["zone_id"] = item.get("zone_id", "")
                summary["setting_id"] = item.get("setting_id") or item.get("id") or ""
            elif cat == "r2_buckets":
                summary["name"] = item.get("name", "")
            elif cat == "r2_custom_domains":
                summary["bucket_name"] = item.get("bucket_name", "")
                summary["domain"] = item.get("domain", "")
            elif cat == "workers_custom_domains":
                summary["zone_id"] = item.get("zone_id", "")
                summary["hostname"] = item.get("hostname", "")
                summary["service"] = item.get("service", "")
            elif cat == "workers_routes":
                summary["zone_id"] = item.get("zone_id", "")
                summary["pattern"] = item.get("pattern", "")
                summary["script"] = item.get("script", "")
            unmanaged.append(summary)

    results.sort(key=lambda r: (r["type"], r["address"]))
    imports_to_emit.sort(key=lambda imp: (imp["type"], imp["to"]))
    unmanaged.sort(key=lambda u: (u["type"], u["live_key"]))

    counts = {
        "matched-import": sum(1 for r in results if r["status"] == "matched-import"),
        "declared-missing-live": sum(
            1 for r in results if r["status"] == "declared-missing-live"
        ),
        "live-unmanaged": len(unmanaged),
        "ambiguous": sum(1 for r in results if r["status"] == "ambiguous"),
        "emitted_import_blocks": len(imports_to_emit),
        "gated_dynamic_resources": len(config.gated_resources),
        "existing_import_blocks": sum(
            1
            for r in results
            if r["status"] == "matched-import" and not r.get("emit_import")
        ),
    }

    return {
        "schema_version": 1,
        "account_id": account_id,
        "counts": counts,
        "resources": results,
        "live_unmanaged": unmanaged,
        "imports": imports_to_emit,
        "gated_resources": sorted(config.gated_resources),
    }


def render_imports_tf(report: dict[str, Any]) -> str:
    """Render deterministic, non-destructive OpenTofu import blocks."""
    lines = [
        "# Generated by infra/cloudflare/import_inventory.py (non-destructive import only).",
        "# Existing import blocks already declared in other *.tf files are omitted to",
        "# avoid duplicate declarations. Never contains destroy/removed blocks.",
        "",
    ]
    imports = report.get("imports", [])
    if not imports:
        lines.append("# No new import blocks to emit.")
        lines.append("")
        return "\n".join(lines)

    for imp in imports:
        lines.append(f"# {imp['type']} (declared in {imp['source_file']})")
        lines.append("import {")
        lines.append(f"  to = {imp['to']}")
        lines.append(f'  id = "{_hcl_escape(imp["id"])}"')
        lines.append("}")
        lines.append("")
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# Strict CLI (#3352)
# ---------------------------------------------------------------------------


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="import_inventory.py",
        description=(
            "Parse infra/cloudflare/*.tf and reconcile against a live Cloudflare API "
            "JSON snapshot to emit non-destructive OpenTofu import blocks and a "
            "drift/coverage report."
        ),
        allow_abbrev=False,
    )
    parser.add_argument(
        "--tf-dir",
        default=str(Path(__file__).resolve().parent),
        help="Directory containing Cloudflare OpenTofu *.tf files.",
    )
    src = parser.add_mutually_exclusive_group(required=True)
    src.add_argument(
        "--live-json",
        help="Path to live Cloudflare API JSON snapshot.",
    )
    src.add_argument(
        "--empty-live",
        action="store_true",
        help="Run a dry check against an empty live snapshot (no imports emitted).",
    )
    parser.add_argument(
        "--imports-out",
        help="Optional output path for generated OpenTofu imports.tf.",
    )
    parser.add_argument(
        "--report-out",
        help="Optional output path for drift/coverage JSON report.",
    )
    parser.add_argument(
        "--account-id",
        help="Optional Cloudflare account ID override.",
    )
    parser.add_argument(
        "--fail-on-unmanaged",
        action="store_true",
        help="Exit 4 if any live-unmanaged resources are found.",
    )
    parser.add_argument(
        "--fail-on-missing",
        action="store_true",
        help="Exit 5 if any declared-missing-live resources are found.",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)

    # Reject empty string values for path/id options before touching disk.
    for opt_name in ("tf_dir", "live_json", "imports_out", "report_out", "account_id"):
        val = getattr(args, opt_name)
        if val is not None and not str(val).strip():
            parser.error(
                f"option --{opt_name.replace('_', '-')} requires a non-empty value"
            )

    tf_dir = Path(args.tf_dir)
    try:
        config = load_tf_dir(tf_dir)
        if args.empty_live:
            snapshot: dict[str, Any] = {}
        else:
            live_path = Path(args.live_json)
            if not live_path.is_file():
                raise ParseError(f"live snapshot file not found: {live_path}")
            snapshot = json.loads(live_path.read_text(encoding="utf-8"))
        report = reconcile(config, snapshot, account_id_override=args.account_id)
    except (OSError, json.JSONDecodeError, ParseError) as exc:
        print(f"import_inventory: error: {exc}", file=sys.stderr)
        return 1

    if args.imports_out:
        out_path = Path(args.imports_out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(render_imports_tf(report), encoding="utf-8")

    report_json = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.report_out:
        rep_path = Path(args.report_out)
        rep_path.parent.mkdir(parents=True, exist_ok=True)
        rep_path.write_text(report_json, encoding="utf-8")
    else:
        sys.stdout.write(report_json)

    counts = report["counts"]
    if counts["ambiguous"] > 0:
        print(
            f"import_inventory: REFUSING — {counts['ambiguous']} ambiguous match(es) detected",
            file=sys.stderr,
        )
        return 3
    if args.fail_on_unmanaged and counts["live-unmanaged"] > 0:
        print(
            f"import_inventory: {counts['live-unmanaged']} live-unmanaged resource(s) detected",
            file=sys.stderr,
        )
        return 4
    if args.fail_on_missing and counts["declared-missing-live"] > 0:
        print(
            f"import_inventory: {counts['declared-missing-live']} declared-missing-live resource(s) detected",
            file=sys.stderr,
        )
        return 5
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
