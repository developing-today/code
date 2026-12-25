#!/usr/bin/env python3
"""FFI repr(C)/transparent + packed-reference audit (#24664).

#24664 asks that every ``extern "C"`` boundary type be recursively
``#[repr(C)]`` or ``#[repr(transparent)]``, that raw C-enum
transmutes become checked ``TryFrom`` decoding, and that no
reference to a ``#[repr(packed)]`` field survives (unaligned
reference = UB). This audit scans Rust source text and reports:

- struct/enum/union definitions used in an ``extern "C"`` fn
  signature (parameter or return, through pointers/references)
  whose definition lacks ``#[repr(C)]`` / ``#[repr(transparent)]``
  (primitive and std FFI types are exempt);
- ``transmute`` calls whose target/source names a C-enum-like type
  or that appear inside an ``extern "C"`` block/fn, unless the line
  carries a ``// ffi-audit: justified`` marker — the checked
  ``TryFrom`` replacement is the expected fix;
- references to fields of ``#[repr(packed)]`` structs
  (``&value.field`` / ``&mut value.field`` where the field access is
  on a packed type), which must become ``addr_of!`` + ``read_unaligned``
  or a plain copy.

It is a source-text audit (no rustc), deliberately conservative:
unknown boundary types defined outside the scanned text are listed
as ``unresolved`` rather than silently passed, so the inventory on
the issue stays honest.
"""

import re
import sys

_PRIMITIVES = {
    "bool",
    "char",
    "f32",
    "f64",
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "isize",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "usize",
    "str",
    "c_char",
    "c_schar",
    "c_uchar",
    "c_short",
    "c_ushort",
    "c_int",
    "c_uint",
    "c_long",
    "c_ulong",
    "c_longlong",
    "c_ulonglong",
    "c_float",
    "c_double",
    "c_void",
    "VaList",
}
_DEF = re.compile(
    r"(?P<attrs>(?:#\[[^\]]*\]\s*)*)"
    r"(?:pub(?:\([^)]*\))?\s+)?(?P<kind>struct|enum|union)\s+"
    r"(?P<name>[A-Z][A-Za-z0-9_]*)"
)
_EXTERN_FN = re.compile(
    r"extern\s+\"C\"\s+(?:fn\s+\w+\s*\((?P<params>[^)]*)\)"
    r"(?:\s*->\s*(?P<ret>[^{;]+))?|{\s*(?P<block>.*?)})",
    re.DOTALL,
)
_TYPE_NAME = re.compile(r"\b([A-Z][A-Za-z0-9_]*)\b")
_TRANSMUTE = re.compile(r"\btransmute\s*(?:::)?\s*(?:<[^>]*>)?\s*\(")
_PACKED_REF = re.compile(r"&(?:mut\s+)?[A-Za-z_][\w.]*\.([a-z_][\w]*)")


def _reprs(attrs):
    found = set()
    for match in re.finditer(r"repr\(([^)]*)\)", attrs or ""):
        found.update(t.strip() for t in match.group(1).split(","))
    return found


def audit_source(source, name="<rust>"):
    """Audit one Rust source text; return findings dict."""
    definitions = {}
    packed = {}
    for match in _DEF.finditer(source):
        reprs = _reprs(match.group("attrs"))
        definitions[match.group("name")] = reprs
        if "packed" in reprs or any(r.startswith("packed(") for r in reprs):
            packed[match.group("name")] = match.group("kind")

    boundary = set()
    for match in _EXTERN_FN.finditer(source):
        text = " ".join(g for g in match.groups() if g)
        boundary.update(_TYPE_NAME.findall(text))

    errors, unresolved = [], []
    for type_name in sorted(boundary - _PRIMITIVES):
        reprs = definitions.get(type_name)
        if reprs is None:
            unresolved.append(type_name)
        elif not ({"C", "transparent"} & reprs):
            errors.append(
                f'{name}: extern "C" boundary type {type_name} lacks '
                "#[repr(C)]/#[repr(transparent)]"
            )

    packed_bindings = set()
    for type_name in packed:
        packed_bindings.update(
            re.findall(
                r"\b([a-z_]\w*)\s*:\s*&?(?:mut\s+)?" + re.escape(type_name) + r"\b",
                source,
            )
        )

    for lineno, line in enumerate(source.splitlines(), 1):
        if _TRANSMUTE.search(line) and "ffi-audit: justified" not in line:
            errors.append(
                f"{name}:{lineno}: transmute at FFI boundary; replace "
                "with checked TryFrom decoding or mark "
                "'// ffi-audit: justified <reason>'"
            )
        if packed and "addr_of" not in line:
            # Flag &binding.field where binding is declared with a
            # packed type (parameter, let, or field), or the packed
            # type name appears on the line itself.
            ref = re.search(r"&(?:mut\s+)?([A-Za-z_]\w*)\.([a-z_]\w*)", line)
            if ref and (
                ref.group(1) in packed_bindings or any(p in line for p in packed)
            ):
                errors.append(
                    f"{name}:{lineno}: reference to #[repr(packed)] "
                    "field; use addr_of! + read_unaligned or copy"
                )
    return {
        "errors": errors,
        "unresolved": unresolved,
        "boundary_types": sorted(boundary),
        "packed_types": sorted(packed),
    }


GOOD = """
#[repr(C)]
pub struct Point { pub x: i32, pub y: i32 }
#[repr(transparent)]
pub struct Handle(pub *mut core::ffi::c_void);
extern "C" { fn draw(p: *const Point, h: Handle) -> i32; }
"""
BAD = """
pub struct Point { pub x: i32 }
#[repr(packed)]
pub struct Wire { pub len: u32 }
extern "C" fn draw(p: *const Point) {}
fn f(w: &Wire) -> u32 { let r = &w.len; *r }
fn g(v: i32) { let _e = unsafe { core::mem::transmute::<i32, Point>(v) }; }
"""


def _self_check() -> None:
    good = audit_source(GOOD)
    assert good["errors"] == [], good
    bad = audit_source(BAD)
    assert any("Point" in e and "repr(C)" in e for e in bad["errors"]), bad
    assert any("transmute" in e for e in bad["errors"]), bad
    assert bad["packed_types"] == ["Wire"], bad
    assert any("packed" in e for e in bad["errors"]), bad
    justified = audit_source(
        "fn g(v: i32) { let _e = unsafe { transmute(v) }; "
        "// ffi-audit: justified same-layout newtype }\n"
    )
    assert justified["errors"] == [], justified
    print("ffi_repr_audit self-check ok")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        failed = False
        for path in sys.argv[1:]:
            with open(path, encoding="utf-8") as handle:
                result = audit_source(handle.read(), path)
            for error in result["errors"]:
                print(error)
                failed = True
            if result["unresolved"]:
                print(f"{path}: unresolved boundary types {result['unresolved']}")
        sys.exit(1 if failed else 0)
    _self_check()
