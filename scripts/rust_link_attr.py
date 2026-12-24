"""Rust #[link(...)] attribute validation (#27149).

Structured key-value form only: name / kind / modifiers /
import_name_type / wasm_import_module. Modifier and target-gated keys
are checked against the target they are meaningful on, so a spec that
silently no-ops on the wrong platform fails here instead.
"""

import re

_KINDS = {"dylib", "static", "framework", "raw-dylib"}
_MODIFIERS = {"whole-archive", "verbatim", "bundle"}
_IMPORT_NAME_TYPES = {"decorated", "noprefix", "undecorated"}
_KEYS = {"name", "kind", "modifiers", "import_name_type", "wasm_import_module"}
_PAIR = re.compile(r'([a-z_]+)\s*=\s*"([^"]*)"')


def parse_link_attr(text):
    """Parse '#[link(...)]' (or a bare 'link(...)') into a dict."""
    body = text.strip()
    for prefix in ("#[link(", "link("):
        if body.startswith(prefix):
            body = body[len(prefix) :]
            break
    else:
        raise ValueError(f"not a link attribute: {text!r}")
    for suffix in (")]", ")"):
        if body.endswith(suffix):
            body = body[: -len(suffix)]
            break
    pairs = _PAIR.findall(body)
    residue = _PAIR.sub("", body).replace(",", "").strip()
    if residue:
        raise ValueError(f"unparsable link attribute residue: {residue!r}")
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError(f"duplicate link key: {key}")
        out[key] = value
    return out


def validate_link_attr(text, *, target_os=None, target_family=None):
    """Return a list of validation errors (empty means valid)."""
    try:
        attrs = parse_link_attr(text)
    except ValueError as exc:
        return [str(exc)]
    errors = []
    for key in attrs:
        if key not in _KEYS:
            errors.append(f"unknown link key: {key}")
    name = attrs.get("name", "")
    if not name and "wasm_import_module" not in attrs:
        errors.append("link attribute requires a non-empty name")
    if name.startswith(("+", "-")):
        errors.append(
            "modifiers belong in modifiers=..., not prefixed onto name"
        )
    kind = attrs.get("kind")
    if kind is not None and kind not in _KINDS:
        errors.append(f"kind must be one of {sorted(_KINDS)}: {kind!r}")
    if kind == "framework" and target_os not in (None, "macos", "ios"):
        errors.append("kind=framework is Apple-target only")
    for mod in filter(None, (m.strip() for m in attrs.get("modifiers", "").split(","))):
        if len(mod) < 2 or mod[0] not in "+-" or mod[1:] not in _MODIFIERS:
            errors.append(f"bad link modifier: {mod!r}")
            continue
        if mod[1:] == "whole-archive" and kind != "static":
            errors.append("+whole-archive/-whole-archive requires kind=static")
        if mod[1:] == "verbatim" and "/" not in name and "\\" not in name:
            errors.append("+verbatim expects name to be a literal file path")
    intype = attrs.get("import_name_type")
    if intype is not None:
        if intype not in _IMPORT_NAME_TYPES:
            errors.append(
                f"import_name_type must be one of {sorted(_IMPORT_NAME_TYPES)}"
            )
        if target_os != "windows":
            errors.append("import_name_type is Windows-target only")
    if "wasm_import_module" in attrs and target_family != "wasm":
        errors.append("wasm_import_module is wasm-target only")
    return errors
